import SwiftUI

/// Discreet global banner shown when a Gemini result finishes or pauses for confirmation while
/// the Gemini sheet/tab is not currently viewing that conversation.
///
/// Dismissing a confirmation banner leaves the tool call paused — never interpreted as consent.
public struct GeminiGlobalBannerView: View {
    let banner: GeminiGlobalBanner
    let onAction: () -> Void
    let onDismiss: () -> Void

    public init(
        banner: GeminiGlobalBanner,
        onAction: @escaping () -> Void,
        onDismiss: @escaping () -> Void
    ) {
        self.banner = banner
        self.onAction = onAction
        self.onDismiss = onDismiss
    }

    private var isConfirmation: Bool {
        if case .confirmationNeeded = banner.kind { return true }
        return false
    }

    private var accentColor: Color {
        isConfirmation ? CubbyGeminiTheme.confirmationActionBackground : CubbyGeminiTheme.accent
    }

    private var actionBackground: Color {
        isConfirmation ? CubbyGeminiTheme.confirmationActionBackground : CubbyGeminiTheme.bubbleBackground
    }

    private var actionForeground: Color {
        isConfirmation ? CubbyGeminiTheme.confirmationActionForeground : CubbyGeminiTheme.bubbleForeground
    }

    private var symbolName: String {
        isConfirmation ? "exclamationmark.triangle.fill" : "sparkles"
    }

    public var body: some View {
        HStack(spacing: 10) {
            Image(systemName: symbolName)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(accentColor)
                .accessibilityHidden(true)

            Text(banner.message)
                .font(.subheadline.weight(.medium))
                .foregroundStyle(.primary)
                .lineLimit(2)
                .frame(maxWidth: .infinity, alignment: .leading)

            Button {
                CubbyGeminiTheme.triggerLightImpactHaptic()
                onAction()
            } label: {
                Text(banner.actionLabel)
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(actionForeground)
                    .padding(.horizontal, 14)
                    .frame(minHeight: 44)
                    .background(actionBackground, in: Capsule())
                    .contentShape(Capsule())
            }
            .buttonStyle(.plain)
            .accessibilityIdentifier("cubby.gemini.banner.action")

            Button {
                CubbyGeminiTheme.triggerLightImpactHaptic()
                onDismiss()
            } label: {
                Image(systemName: "xmark")
                    .font(.footnote.weight(.bold))
                    .foregroundStyle(.secondary)
                    .frame(minWidth: 44, minHeight: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Dismiss banner")
            .accessibilityIdentifier("cubby.gemini.banner.dismiss")
        }
        .padding(.leading, 14)
        .padding(.trailing, 6)
        .padding(.vertical, 6)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .stroke(accentColor.opacity(0.32), lineWidth: 1)
        )
        .shadow(color: .black.opacity(0.10), radius: 10, y: 4)
        .padding(.horizontal, 16)
        .padding(.top, 8)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier(
            isConfirmation ? "cubby.gemini.banner.confirmation" : "cubby.gemini.banner.completion"
        )
    }
}

/// Presents the 3-choice conflict dialog whenever the teacher attempts to start or switch to
/// another Planning Chat while a request or paused confirmation is already active:
/// - **Return to Active Request**
/// - **Cancel & Start Fresh** (destructive)
/// - **Dismiss** (changes nothing)
public struct GeminiActiveRequestConflictModifier: ViewModifier {
    @Bindable var store: GeminiStore
    let handlesConflict: (ActiveRequestConflict) -> Bool
    let onReturnToActive: () -> Void
    let onContinueAfterCancel: (GeminiSessionRequest) -> Void

    public init(
        store: GeminiStore,
        handlesConflict: @escaping (ActiveRequestConflict) -> Bool,
        onReturnToActive: @escaping () -> Void,
        onContinueAfterCancel: @escaping (GeminiSessionRequest) -> Void
    ) {
        self.store = store
        self.handlesConflict = handlesConflict
        self.onReturnToActive = onReturnToActive
        self.onContinueAfterCancel = onContinueAfterCancel
    }

    private var activeMatchingConflict: ActiveRequestConflict? {
        guard let conflict = store.activeRequestConflict, handlesConflict(conflict) else {
            return nil
        }
        return conflict
    }

    public func body(content: Content) -> some View {
        content
            .confirmationDialog(
                activeMatchingConflict?.isAwaitingConfirmation == true
                    ? "Confirmation Pending"
                    : "Gemini Request in Progress",
                isPresented: Binding(
                    get: { activeMatchingConflict != nil },
                    set: { isPresented in
                        if !isPresented {
                            store.dismissConflict()
                        }
                    }
                ),
                titleVisibility: .visible,
                presenting: activeMatchingConflict
            ) { conflict in
                Button("Return to Active Request") {
                    store.resolveConflictReturnToActive()
                    onReturnToActive()
                }
                .accessibilityIdentifier("cubby.gemini.conflict.return")

                Button("Cancel & Start Fresh", role: .destructive) {
                    let destination = conflict.pendingDestination
                    Task {
                        await store.resolveConflictCancelAndContinue()
                        onContinueAfterCancel(destination)
                    }
                }
                .accessibilityIdentifier("cubby.gemini.conflict.cancelAndFresh")

                Button("Dismiss", role: .cancel) {
                    store.dismissConflict()
                }
                .accessibilityIdentifier("cubby.gemini.conflict.dismiss")
            } message: { conflict in
                if conflict.isAwaitingConfirmation {
                    Text(
                        "\"\(conflict.activeThreadTitle)\" is waiting for your confirmation before proceeding."
                    )
                } else {
                    Text(
                        "\"\(conflict.activeThreadTitle)\" is still generating a response."
                    )
                }
            }
    }
}

public extension View {
    func geminiActiveRequestConflict(
        store: GeminiStore,
        handlesConflict: @escaping (ActiveRequestConflict) -> Bool,
        onReturnToActive: @escaping () -> Void,
        onContinueAfterCancel: @escaping (GeminiSessionRequest) -> Void
    ) -> some View {
        modifier(
            GeminiActiveRequestConflictModifier(
                store: store,
                handlesConflict: handlesConflict,
                onReturnToActive: onReturnToActive,
                onContinueAfterCancel: onContinueAfterCancel
            )
        )
    }
}
