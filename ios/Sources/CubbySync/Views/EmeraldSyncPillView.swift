import CubbyClient
import SwiftUI

#if canImport(UIKit)
import UIKit
#elseif canImport(AppKit)
import AppKit
#endif

public enum CubbySyncTheme: Sendable {
    /// Adaptive Mist Steel accent tint (`#4B728A` light / `#85AFC8` dark).
    /// Marked `nonisolated` so the dynamic `UIColor`/`NSColor` provider closure does not inherit
    /// `@MainActor` isolation and trap when SwiftUI's `AsyncRenderer` resolves colors off-main.
    public nonisolated static var emerald: Color {
        #if canImport(UIKit)
        Color(uiColor: UIColor { traits in
            if traits.userInterfaceStyle == .dark {
                return UIColor(red: 0.522, green: 0.686, blue: 0.784, alpha: 1.0)
            }
            return UIColor(red: 0.294, green: 0.447, blue: 0.541, alpha: 1.0)
        })
        #elseif canImport(AppKit)
        Color(nsColor: NSColor(name: nil) { appearance in
            let isDark = appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
            if isDark {
                return NSColor(srgbRed: 0.522, green: 0.686, blue: 0.784, alpha: 1.0)
            }
            return NSColor(srgbRed: 0.294, green: 0.447, blue: 0.541, alpha: 1.0)
        })
        #else
        Color(red: 0.294, green: 0.447, blue: 0.541)
        #endif
    }
}

/// Persistent top-bar **Sync** pill (`ADR-0015`, `ADR-0016`, Ticket 08).
///
/// Lights up **Emerald** with a live dot and subtle pending unsynced edit count badge when the
/// paired MacBook is nearby; tapping triggers 1-tap bidirectional sync with inline determinate
/// progress (`X / Y files`) and completion confirmation.
public struct EmeraldSyncPillView: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    public let store: SyncStore
    public let onOpenPairing: () -> Void
    public let onOpenSettings: () -> Void

    public init(
        store: SyncStore,
        onOpenPairing: @escaping () -> Void,
        onOpenSettings: @escaping () -> Void
    ) {
        self.store = store
        self.onOpenPairing = onOpenPairing
        self.onOpenSettings = onOpenSettings
    }

    public var body: some View {
        Button(action: handleTap) {
            HStack(spacing: 6) {
                statusLeadingIndicator
                Text(pillLabel)
                    .font(.subheadline.weight(.medium))
                    .lineLimit(1)
                    .foregroundStyle(pillForegroundColor)

                if shouldShowPendingBadge {
                    Text("\(store.pendingUnsyncedEditCount)")
                        .font(.caption2.weight(.semibold))
                        .monospacedDigit()
                        .foregroundStyle(store.isPairedMacNearby ? Color.white : Color.primary)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(
                            Capsule(style: .continuous)
                                .fill(
                                    store.isPairedMacNearby
                                        ? CubbySyncTheme.emerald
                                        : Color.secondary.opacity(0.2)
                                )
                        )
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 7)
            .frame(minHeight: 44)
            .background {
                Capsule(style: .continuous)
                    .fill(pillBackgroundColor)
                    .strokeBorder(pillBorderColor, lineWidth: 1)
                    .padding(.vertical, 4)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .animation(reduceMotion ? nil : .easeInOut(duration: 0.2), value: store.state)
        .animation(reduceMotion ? nil : .easeInOut(duration: 0.2), value: store.isPairedMacNearby)
        .accessibilityLabel(accessibilityLabelText)
        .accessibilityHint(accessibilityHintText)
    }

    @ViewBuilder
    private var statusLeadingIndicator: some View {
        switch store.state {
        case .connecting, .syncing:
            ProgressView()
                .controlSize(.mini)
                .tint(CubbySyncTheme.emerald)
        case .failed:
            Image(systemName: "exclamationmark.triangle.fill")
                .font(.caption.weight(.semibold))
                .foregroundStyle(.orange)
        case .idle, .browsing:
            if store.lastCompletion != nil {
                Image(systemName: "checkmark.circle.fill")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(CubbySyncTheme.emerald)
            } else if store.isPairedMacNearby {
                Circle()
                    .fill(CubbySyncTheme.emerald)
                    .frame(width: 8, height: 8)
            } else if store.oversizedInboxBanner != nil {
                Image(systemName: "externaldrive.badge.exclamationmark")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.orange)
            } else if !store.isPaired {
                Image(systemName: "qrcode")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
            } else {
                Image(systemName: "arrow.triangle.2.circlepath")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
            }
        }
    }

    private var pillLabel: String {
        switch store.state {
        case .connecting:
            return "Connecting..."
        case .syncing(let progress):
            return progress.filesLabel
        case .failed(let failure):
            switch failure.kind {
            case .discoveryTimeout, .permissionDenied:
                return "Reconnect"
            case .cancelled:
                return "Sync Paused"
            default:
                return "Sync Retry"
            }
        case .idle, .browsing:
            if !store.isPaired {
                return "Pair Mac"
            }
            if let completion = store.lastCompletion {
                return completion.summaryText
            }
            if store.isPairedMacNearby {
                return "Sync"
            }
            return "Sync"
        }
    }

    private var shouldShowPendingBadge: Bool {
        store.isPaired && !store.state.isActiveTransfer && store.pendingUnsyncedEditCount > 0
    }

    private var pillForegroundColor: Color {
        switch store.state {
        case .connecting, .syncing:
            return CubbySyncTheme.emerald
        case .failed:
            return .primary
        case .idle, .browsing:
            return (store.isPairedMacNearby || store.lastCompletion != nil) ? CubbySyncTheme.emerald : .primary
        }
    }

    private var pillBackgroundColor: Color {
        if store.state.isActiveTransfer || store.isPairedMacNearby || store.lastCompletion != nil {
            return CubbySyncTheme.emerald.opacity(0.14)
        }
        return Color.secondary.opacity(0.12)
    }

    private var pillBorderColor: Color {
        if store.state.isActiveTransfer || store.isPairedMacNearby || store.lastCompletion != nil {
            return CubbySyncTheme.emerald.opacity(0.35)
        }
        return Color.secondary.opacity(0.2)
    }

    private var accessibilityLabelText: String {
        if !store.isPaired {
            return "Pair with MacBook Cubby"
        }
        if store.isPairedMacNearby {
            return "MacBook nearby. \(pillLabel). \(store.pendingUnsyncedEditCount) pending edits."
        }
        return "Sync status: \(pillLabel)."
    }

    private var accessibilityHintText: String {
        if !store.isPaired {
            return "Opens QR code pairing."
        }
        if store.state.isActiveTransfer {
            return "Sync is currently in progress."
        }
        return "Double tap to sync with your paired MacBook."
    }

    private func handleTap() {
        if !store.isPaired {
            onOpenPairing()
            return
        }
        if case .failed(let failure) = store.state,
           failure.kind == .discoveryTimeout || failure.kind == .permissionDenied
            || failure.kind == .vaultMismatch
        {
            onOpenSettings()
            return
        }
        if store.state.isActiveTransfer {
            return
        }
        Task {
            await store.syncNow()
        }
    }
}

/// Soft non-blocking banner surfacing untriaged **Inbox** size warnings (> 250 MB).
public struct OversizedInboxWarningBannerView: View {
    public let banner: OversizedInboxBanner
    public let onDismiss: () -> Void

    public init(banner: OversizedInboxBanner, onDismiss: @escaping () -> Void) {
        self.banner = banner
        self.onDismiss = onDismiss
    }

    public var body: some View {
        HStack(alignment: .top, spacing: 12) {
            Image(systemName: "externaldrive.badge.exclamationmark")
                .foregroundStyle(.orange)
                .font(.title3)
                .accessibilityHidden(true)

            VStack(alignment: .leading, spacing: 4) {
                Text("Large Inbox (\(banner.formattedTotalSize))")
                    .font(.subheadline.weight(.semibold))
                Text("Untriaged Inbox files exceed 250 MB. File or remove large clips in Library -> Inbox to keep Wi-Fi sync fast.")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }

            Spacer(minLength: 8)

            Button(action: onDismiss) {
                Image(systemName: "xmark")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .frame(minWidth: 44, minHeight: 44)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Dismiss Inbox size warning")
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .background(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(Color.orange.opacity(0.12))
        )
    }
}
