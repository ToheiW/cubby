import Foundation

public struct AudioTrack: Equatable, Hashable, Identifiable, Sendable {
    public var id: String { assetId }
    public let assetId: String
    public let title: String
    public let fileURL: URL

    public init(assetId: String, title: String, fileURL: URL) {
        self.assetId = assetId
        self.title = title
        self.fileURL = fileURL
    }
}

public enum AudioPauseReason: Equatable, Hashable, Sendable {
    case user
    case interruption
    case routeChange
    case ended
}

public enum AudioPlaybackState: Equatable, Hashable, Sendable {
    case idle
    case playing(track: AudioTrack, currentTime: TimeInterval, duration: TimeInterval)
    case paused(
        track: AudioTrack,
        currentTime: TimeInterval,
        duration: TimeInterval,
        reason: AudioPauseReason
    )
    case failed(track: AudioTrack?, message: String)
}

/// Thin `@MainActor` OS port wrapping `AVAudioPlayer` + `.playback` audio session (`ADR-0016`).
///
/// Ticket 10's live iOS adapter configures `AVAudioSession.Category.playback` (playing through the
/// speaker even with the hardware Silent Switch on) and observes interruptions and route changes.
@MainActor
public protocol AudioPlaybackPort: AnyObject, Sendable {
    var state: AudioPlaybackState { get }
    var stateUpdates: AsyncStream<AudioPlaybackState> { get }

    func play(track: AudioTrack) throws
    func pause()
    func resume() throws
    func seek(to seconds: TimeInterval)
    func stop()
}
