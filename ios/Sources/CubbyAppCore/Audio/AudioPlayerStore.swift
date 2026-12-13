import CubbyClient
import Foundation
import Observation
import os

/// `@Observable` `@MainActor` store wrapping `AudioPlaybackPort` for 1-tap classroom audio
/// playback and the persistent compact mini-player bar (`ADR-0016`, Ticket 10).
@Observable
public final class AudioPlayerStore {
    public private(set) var state: AudioPlaybackState

    private let adapter: any AudioPlaybackPort
    private var updatesTask: Task<Void, Never>?

    public init(adapter: any AudioPlaybackPort = AVAudioPlaybackAdapter()) {
        self.adapter = adapter
        self.state = adapter.state
        startObservingAdapter()
    }

    public func stopObserving() {
        updatesTask?.cancel()
        updatesTask = nil
    }

    // MARK: - Computed UI State

    public var activeTrack: AudioTrack? {
        switch state {
        case .idle:
            return nil
        case .playing(let track, _, _):
            return track
        case .paused(let track, _, _, _):
            return track
        case .failed(let track, _):
            return track
        }
    }

    public var isPlaying: Bool {
        if case .playing = state {
            return true
        }
        return false
    }

    public var isVisible: Bool {
        switch state {
        case .idle:
            return false
        case .playing, .paused, .failed:
            return true
        }
    }

    public var currentTime: TimeInterval {
        switch state {
        case .playing(_, let current, _), .paused(_, let current, _, _):
            return current
        case .idle, .failed:
            return 0
        }
    }

    public var duration: TimeInterval {
        switch state {
        case .playing(_, _, let duration), .paused(_, _, let duration, _):
            return duration
        case .idle, .failed:
            return 0
        }
    }

    public var progressFraction: Double {
        guard duration > 0 else { return 0 }
        return min(max(currentTime / duration, 0), 1)
    }

    public var pauseStatusMessage: String? {
        switch state {
        case .paused(_, _, _, .interruption):
            return "Paused — Audio interrupted"
        case .paused(_, _, _, .routeChange):
            return "Paused — Output disconnected"
        case .paused(_, _, _, .ended):
            return "Finished"
        case .failed(_, let message):
            return message
        case .idle, .playing, .paused(_, _, _, .user):
            return nil
        }
    }

    public func isPlaying(assetId: String) -> Bool {
        if case .playing(let track, _, _) = state {
            return track.assetId == assetId
        }
        return false
    }

    public func isActive(assetId: String) -> Bool {
        activeTrack?.assetId == assetId
    }

    // MARK: - Actions

    /// Validates that `localFilePath` resides strictly inside the private `Application Support`
    /// Vault before starting playback (rejecting path traversal or escaping symlinks).
    public func play(
        assetId: String,
        title: String,
        localFilePath: String?,
        vaultURL: URL
    ) {
        if case .playing(let currentTrack, _, _) = state, currentTrack.assetId == assetId {
            pause()
            return
        }
        if case .paused(let currentTrack, _, _, let reason) = state,
           currentTrack.assetId == assetId,
           reason != .ended
        {
            resume()
            return
        }

        guard let localFilePath, !localFilePath.isEmpty else {
            state = .failed(
                track: nil,
                message: "Audio file for '\(title)' is missing from this iPhone."
            )
            return
        }

        var constructedTrack: AudioTrack?
        do {
            let safeURL = try QuickLookPreviewService.validateAndResolveFileURL(
                localFilePath: localFilePath,
                vaultURL: vaultURL
            )
            let track = AudioTrack(assetId: assetId, title: title, fileURL: safeURL)
            constructedTrack = track
            try adapter.play(track: track)
            state = adapter.state
        } catch {
            CubbyLog.audio.error(
                "AudioPlayerStore rejected or failed playback assetId=\(assetId, privacy: .public): \(error.localizedDescription, privacy: .public)"
            )
            state = .failed(track: constructedTrack, message: error.localizedDescription)
        }
    }

    public func playAsset(_ asset: MobileAssetSummary, vaultURL: URL) {
        play(
            assetId: asset.id,
            title: asset.title,
            localFilePath: asset.localFilePath,
            vaultURL: vaultURL
        )
    }

    public func togglePlayPause() {
        switch state {
        case .playing:
            pause()
        case .paused(let track, _, _, let reason):
            if reason == .ended {
                do {
                    try adapter.play(track: track)
                    state = adapter.state
                } catch {
                    state = .failed(track: track, message: error.localizedDescription)
                }
            } else {
                resume()
            }
        case .failed(let track, _):
            guard let track else { return }
            do {
                try adapter.play(track: track)
                state = adapter.state
            } catch {
                state = .failed(track: track, message: error.localizedDescription)
            }
        case .idle:
            break
        }
    }

    public func pause() {
        adapter.pause()
        state = adapter.state
    }

    public func resume() {
        do {
            try adapter.resume()
            state = adapter.state
        } catch {
            state = .failed(track: activeTrack, message: error.localizedDescription)
        }
    }

    public func seek(to seconds: TimeInterval) {
        adapter.seek(to: seconds)
        state = adapter.state
    }

    public func stop() {
        adapter.stop()
        state = adapter.state
    }

    public static func formatTime(_ seconds: TimeInterval) -> String {
        guard seconds.isFinite && seconds >= 0 else { return "0:00" }
        let total = Int(seconds.rounded(.down))
        let minutes = total / 60
        let remainder = total % 60
        return String(format: "%d:%02d", minutes, remainder)
    }

    private func startObservingAdapter() {
        let stream = adapter.stateUpdates
        updatesTask = Task { [weak self] in
            for await nextState in stream {
                guard let self, !Task.isCancelled else { break }
                self.state = nextState
            }
        }
    }
}
