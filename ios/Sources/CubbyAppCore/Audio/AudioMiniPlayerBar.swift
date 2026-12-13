import CubbyClient
import SwiftUI

/// Compact classroom audio mini-player bar docked cleanly above the bottom tab bar whenever an
/// audio **Asset** is playing, paused (including call interruption or Bluetooth disconnect), or
/// reporting a playback error (`ADR-0016`, Ticket 10).
public struct AudioMiniPlayerBar: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    public let store: AudioPlayerStore

    public init(store: AudioPlayerStore) {
        self.store = store
    }

    public var body: some View {
        if store.isVisible {
            VStack(spacing: 0) {
                ProgressView(value: store.progressFraction)
                    .progressViewStyle(.linear)
                    .tint(CubbyTheme.emerald)
                    .accessibilityHidden(true)

                HStack(spacing: 12) {
                    Image(systemName: store.isPlaying ? "waveform" : "music.note")
                        .font(.body.weight(.semibold))
                        .foregroundStyle(CubbyTheme.emerald)
                        .frame(width: 24)
                        .accessibilityHidden(true)

                    VStack(alignment: .leading, spacing: 2) {
                        Text(store.activeTrack?.title ?? "Audio Playback")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(.primary)
                            .lineLimit(1)

                        if let status = store.pauseStatusMessage {
                            Text(status)
                                .font(.caption)
                                .foregroundStyle(statusForegroundColor)
                                .lineLimit(1)
                        } else {
                            Text(
                                "\(AudioPlayerStore.formatTime(store.currentTime)) / \(AudioPlayerStore.formatTime(store.duration))"
                            )
                            .font(.caption)
                            .monospacedDigit()
                            .foregroundStyle(.secondary)
                        }
                    }

                    Spacer(minLength: 8)

                    Button {
                        CubbyTheme.triggerLightImpactHaptic()
                        store.togglePlayPause()
                    } label: {
                        Image(systemName: store.isPlaying ? "pause.fill" : "play.fill")
                            .font(.title3)
                            .foregroundStyle(CubbyTheme.emerald)
                            .frame(minWidth: 44, minHeight: 44)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(store.isPlaying ? "Pause audio" : "Play audio")

                    Button {
                        store.stop()
                    } label: {
                        Image(systemName: "xmark")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(.secondary)
                            .frame(minWidth: 44, minHeight: 44)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Dismiss audio player")
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 6)
            }
            .background(CubbyTheme.secondaryBackground)
            .overlay(alignment: .top) {
                Divider()
            }
            .transition(reduceMotion ? .opacity : .move(edge: .bottom).combined(with: .opacity))
        }
    }

    private var statusForegroundColor: Color {
        if case .failed = store.state {
            return .red
        }
        return .secondary
    }
}

extension View {
    func audioMiniPlayer(_ store: AudioPlayerStore) -> some View {
        safeAreaInset(edge: .bottom, spacing: 0) {
            AudioMiniPlayerBar(store: store)
        }
    }
}
