import CubbyClient
import Foundation
import os

#if canImport(AVFoundation)
import AVFoundation
#endif

public nonisolated enum AudioPlaybackAdapterError: Error, Equatable, Sendable, LocalizedError {
    case fileMissing(String)
    case playbackUnavailable(String)
    case initializationFailed(String)

    public var errorDescription: String? {
        switch self {
        case .fileMissing(let name):
            return "Audio file '\(name)' could not be found in your local Vault."
        case .playbackUnavailable(let detail):
            return "Audio playback is unavailable: \(detail)"
        case .initializationFailed(let detail):
            return "Could not start audio playback: \(detail)"
        }
    }
}

/// `@MainActor` classroom audio playback adapter implementing `AudioPlaybackPort` (`ADR-0016`).
///
/// Configures `AVAudioSession.Category.playback` on iOS so scheduled classroom songs play cleanly
/// through the iPhone speaker even when the hardware Silent Switch is enabled, and automatically
/// pauses playback on audio interruptions (incoming phone calls) or route changes (Bluetooth
/// speaker or headphones disconnecting).
public final class AVAudioPlaybackAdapter: NSObject, AudioPlaybackPort {
    public private(set) var state: AudioPlaybackState = .idle {
        didSet {
            guard state != oldValue else { return }
            broadcastState(state)
        }
    }

    public var stateUpdates: AsyncStream<AudioPlaybackState> {
        let id = UUID()
        let (stream, continuation) = AsyncStream.makeStream(of: AudioPlaybackState.self)
        continuations[id] = continuation
        continuation.yield(state)
        continuation.onTermination = { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.continuations.removeValue(forKey: id)
            }
        }
        return stream
    }

    private var continuations: [UUID: AsyncStream<AudioPlaybackState>.Continuation] = [:]
    private var activeTrack: AudioTrack?
    private var progressTask: Task<Void, Never>?
    private var isObservingAudioSession = false

    #if canImport(AVFoundation)
    private var player: AVAudioPlayer?
    #endif

    public override init() {
        super.init()
    }

    deinit {
        #if os(iOS)
        NotificationCenter.default.removeObserver(self)
        #endif
    }

    public func play(track: AudioTrack) throws {
        guard FileManager.default.fileExists(atPath: track.fileURL.path) else {
            let error = AudioPlaybackAdapterError.fileMissing(track.fileURL.lastPathComponent)
            state = .failed(track: track, message: error.localizedDescription)
            throw error
        }

        #if canImport(AVFoundation)
        stopPlayerAndTimer(clearSession: false)

        do {
            try configurePlaybackAudioSessionIfNeeded()
            let newPlayer = try AVAudioPlayer(contentsOf: track.fileURL)
            newPlayer.delegate = self
            guard newPlayer.prepareToPlay() else {
                throw AudioPlaybackAdapterError.initializationFailed("Unable to prepare audio stream.")
            }
            guard newPlayer.play() else {
                throw AudioPlaybackAdapterError.initializationFailed("Unable to begin audio playback.")
            }
            self.player = newPlayer
            self.activeTrack = track
            installAudioSessionObserversIfNeeded()
            state = .playing(
                track: track,
                currentTime: newPlayer.currentTime,
                duration: max(0, newPlayer.duration)
            )
            startProgressPolling()
            CubbyLog.audio.info(
                "Started classroom audio playback assetId=\(track.assetId, privacy: .public) duration=\(newPlayer.duration, privacy: .public)"
            )
        } catch {
            CubbyLog.audio.error(
                "Failed starting audio playback: \(error.localizedDescription, privacy: .public)"
            )
            state = .failed(track: track, message: error.localizedDescription)
            throw error
        }
        #else
        let error = AudioPlaybackAdapterError.playbackUnavailable("AVFoundation is unavailable on this platform.")
        state = .failed(track: track, message: error.localizedDescription)
        throw error
        #endif
    }

    public func pause() {
        pause(reason: .user)
    }

    public func resume() throws {
        guard let track = activeTrack else { return }
        #if canImport(AVFoundation)
        guard let player else {
            try play(track: track)
            return
        }
        do {
            try configurePlaybackAudioSessionIfNeeded()
            guard player.play() else {
                throw AudioPlaybackAdapterError.initializationFailed("Unable to resume audio playback.")
            }
            state = .playing(
                track: track,
                currentTime: player.currentTime,
                duration: max(0, player.duration)
            )
            startProgressPolling()
            CubbyLog.audio.info("Resumed classroom audio playback assetId=\(track.assetId, privacy: .public)")
        } catch {
            state = .failed(track: track, message: error.localizedDescription)
            throw error
        }
        #else
        throw AudioPlaybackAdapterError.playbackUnavailable("AVFoundation is unavailable on this platform.")
        #endif
    }

    public func seek(to seconds: TimeInterval) {
        guard let track = activeTrack else { return }
        #if canImport(AVFoundation)
        guard let player else { return }
        let clamped = min(max(0, seconds), max(0, player.duration))
        player.currentTime = clamped
        switch state {
        case .playing:
            state = .playing(track: track, currentTime: clamped, duration: max(0, player.duration))
        case .paused(_, _, _, let reason):
            state = .paused(
                track: track,
                currentTime: clamped,
                duration: max(0, player.duration),
                reason: reason
            )
        case .idle, .failed:
            break
        }
        #else
        _ = (track, seconds)
        #endif
    }

    public func stop() {
        stopPlayerAndTimer(clearSession: true)
        activeTrack = nil
        state = .idle
        CubbyLog.audio.info("Stopped classroom audio playback")
    }

    // MARK: - Interruption & Route Change Handling

    /// Pauses playback cleanly for an audio interruption (e.g. incoming phone call).
    /// Only transitions when actively playing so `.idle`, `.paused(.ended/.user)`, and `.failed`
    /// states are never overwritten.
    public func handleInterruptionBegan() {
        guard case .playing = state else { return }
        CubbyLog.audio.notice("Audio session interrupted; pausing classroom playback")
        pause(reason: .interruption)
    }

    /// Handles interruption end without surprise loud auto-resume during class.
    public func handleInterruptionEnded(shouldResume: Bool) {
        CubbyLog.audio.info(
            "Audio session interruption ended shouldResume=\(shouldResume, privacy: .public); keeping paused for classroom safety"
        )
    }

    /// Pauses playback immediately when an external output route disconnects (e.g. Bluetooth speaker).
    /// Only transitions when actively playing so `.idle`, `.paused(.ended/.user)`, and `.failed`
    /// states are never overwritten.
    public func handleRouteChangeOldDeviceUnavailable() {
        guard case .playing = state else { return }
        CubbyLog.audio.notice("Audio output route disconnected; pausing classroom playback")
        pause(reason: .routeChange)
    }

    private func pause(reason: AudioPauseReason) {
        guard let track = activeTrack else { return }
        #if canImport(AVFoundation)
        progressTask?.cancel()
        progressTask = nil
        if let player {
            if player.isPlaying {
                player.pause()
            }
            state = .paused(
                track: track,
                currentTime: player.currentTime,
                duration: max(0, player.duration),
                reason: reason
            )
        }
        #else
        _ = (track, reason)
        #endif
    }

    private func handlePlaybackFinished(playerID: ObjectIdentifier, successfully flag: Bool) {
        #if canImport(AVFoundation)
        guard let activePlayer = player, ObjectIdentifier(activePlayer) == playerID else {
            return
        }
        progressTask?.cancel()
        progressTask = nil
        guard let track = activeTrack else {
            state = .idle
            return
        }
        let duration = max(0, activePlayer.duration)
        if flag {
            state = .paused(track: track, currentTime: duration, duration: duration, reason: .ended)
        } else {
            state = .failed(track: track, message: "Audio playback stopped unexpectedly.")
        }
        #else
        _ = (playerID, flag)
        #endif
    }

    private func startProgressPolling() {
        progressTask?.cancel()
        progressTask = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(250))
                guard let self, !Task.isCancelled else { break }
                self.publishCurrentPlaybackProgress()
            }
        }
    }

    private func publishCurrentPlaybackProgress() {
        #if canImport(AVFoundation)
        guard let track = activeTrack, let player, player.isPlaying else { return }
        state = .playing(
            track: track,
            currentTime: player.currentTime,
            duration: max(0, player.duration)
        )
        #endif
    }

    private func stopPlayerAndTimer(clearSession: Bool) {
        progressTask?.cancel()
        progressTask = nil
        #if canImport(AVFoundation)
        player?.delegate = nil
        player?.stop()
        player = nil
        #endif
        if clearSession {
            removeAudioSessionObservers()
            #if os(iOS) && canImport(AVFoundation)
            try? AVAudioSession.sharedInstance().setActive(
                false,
                options: [.notifyOthersOnDeactivation]
            )
            #endif
        }
    }

    private func configurePlaybackAudioSessionIfNeeded() throws {
        #if os(iOS) && canImport(AVFoundation)
        let session = AVAudioSession.sharedInstance()
        try session.setCategory(.playback, mode: .default, options: [])
        try session.setActive(true)
        #endif
    }

    private func installAudioSessionObserversIfNeeded() {
        #if os(iOS) && canImport(AVFoundation)
        guard !isObservingAudioSession else { return }
        isObservingAudioSession = true
        let center = NotificationCenter.default
        center.addObserver(
            self,
            selector: #selector(handleAudioSessionInterruptionNotification(_:)),
            name: AVAudioSession.interruptionNotification,
            object: AVAudioSession.sharedInstance()
        )
        center.addObserver(
            self,
            selector: #selector(handleAudioSessionRouteChangeNotification(_:)),
            name: AVAudioSession.routeChangeNotification,
            object: AVAudioSession.sharedInstance()
        )
        #endif
    }

    private func removeAudioSessionObservers() {
        #if os(iOS) && canImport(AVFoundation)
        guard isObservingAudioSession else { return }
        isObservingAudioSession = false
        NotificationCenter.default.removeObserver(
            self,
            name: AVAudioSession.interruptionNotification,
            object: AVAudioSession.sharedInstance()
        )
        NotificationCenter.default.removeObserver(
            self,
            name: AVAudioSession.routeChangeNotification,
            object: AVAudioSession.sharedInstance()
        )
        #endif
    }

    #if os(iOS) && canImport(AVFoundation)
    @objc private nonisolated func handleAudioSessionInterruptionNotification(
        _ notification: Notification
    ) {
        guard let userInfo = notification.userInfo,
              let typeRaw = userInfo[AVAudioSessionInterruptionTypeKey] as? UInt
        else {
            return
        }
        let optionsRaw = (userInfo[AVAudioSessionInterruptionOptionKey] as? UInt) ?? 0
        Task { @MainActor [weak self] in
            guard let self else { return }
            switch AVAudioSession.InterruptionType(rawValue: typeRaw) {
            case .began:
                self.handleInterruptionBegan()
            case .ended:
                let options = AVAudioSession.InterruptionOptions(rawValue: optionsRaw)
                self.handleInterruptionEnded(shouldResume: options.contains(.shouldResume))
            default:
                break
            }
        }
    }

    @objc private nonisolated func handleAudioSessionRouteChangeNotification(
        _ notification: Notification
    ) {
        guard let userInfo = notification.userInfo,
              let reasonRaw = userInfo[AVAudioSessionRouteChangeReasonKey] as? UInt
        else {
            return
        }
        Task { @MainActor [weak self] in
            guard let self else { return }
            if AVAudioSession.RouteChangeReason(rawValue: reasonRaw) == .oldDeviceUnavailable {
                self.handleRouteChangeOldDeviceUnavailable()
            }
        }
    }
    #endif

    private func broadcastState(_ newState: AudioPlaybackState) {
        for continuation in continuations.values {
            continuation.yield(newState)
        }
    }
}

#if canImport(AVFoundation)
extension AVAudioPlaybackAdapter: AVAudioPlayerDelegate {
    public nonisolated func audioPlayerDidFinishPlaying(_ player: AVAudioPlayer, successfully flag: Bool) {
        let finishedPlayerID = ObjectIdentifier(player)
        Task { @MainActor [weak self] in
            self?.handlePlaybackFinished(playerID: finishedPlayerID, successfully: flag)
        }
    }
}
#endif
