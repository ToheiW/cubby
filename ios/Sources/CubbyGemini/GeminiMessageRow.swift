import CubbyClient
import SwiftUI

// MARK: - Message Row, Collapsible Tool-Activity Pill & Inline Cubby Result Cards

struct GeminiMessageRow: View {
    @Bindable var store: GeminiStore
    let message: GeminiChatMessage
    let isLatestAssistant: Bool
    let isCopied: Bool
    let reduceMotion: Bool
    let onSelectCard: (GeminiResultCard) -> Void
    let onCopyText: (String) -> Void
    let onPrintAsset: ((String) -> Void)?
    let onPrintLocalPdf: ((_ filePath: String, _ title: String) -> Void)?
    let onPreviewLocalPdf: ((_ filePath: String, _ title: String, _ filename: String?) -> Void)?
    let onCreatePdf: ((String) -> Void)?

    @State private var isToolActivityExpanded = false

    var body: some View {
        VStack(alignment: message.role == .user ? .trailing : .leading, spacing: 10) {
            if message.role == .user {
                userBubble
            } else {
                assistantContent
            }
        }
        .frame(maxWidth: .infinity, alignment: message.role == .user ? .trailing : .leading)
    }

    private var userBubble: some View {
        VStack(alignment: .trailing, spacing: 6) {
            if let sentContext = message.sentContext {
                HStack(spacing: 4) {
                    Image(systemName: "book.closed.fill")
                        .font(.caption2)
                        .foregroundStyle(CubbyGeminiTheme.accent)
                    Text(sentContextLabel(sentContext))
                        .font(.caption2.weight(.medium))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 4)
                .background(CubbyGeminiTheme.secondaryBackground, in: Capsule())
                .accessibilityIdentifier("cubby.gemini.sentContextBadge")
            }

            if let sentPulse = message.sentClassPulse {
                HStack(spacing: 4) {
                    Image(systemName: "waveform.path.ecg")
                        .font(.caption2)
                        .foregroundStyle(CubbyGeminiTheme.accent)
                    Text(
                        sentPulse.activeThemeName.map { "Class Pulse · \($0)" } ?? "Class Pulse"
                    )
                    .font(.caption2.weight(.medium))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 4)
                .background(CubbyGeminiTheme.secondaryBackground, in: Capsule())
                .accessibilityIdentifier("cubby.gemini.sentClassPulseBadge")
            }

            if !message.attachments.isEmpty {
                HStack(spacing: 6) {
                    ForEach(message.attachments) { attachment in
                        Label(attachment.displayName, systemImage: "photo")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }
            }
            if !message.text.isEmpty {
                Text(message.text)
                    .font(.body)
                    .foregroundStyle(CubbyGeminiTheme.bubbleForeground)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                    .background(
                        CubbyGeminiTheme.bubbleBackground,
                        in: RoundedRectangle(cornerRadius: 18, style: .continuous)
                    )
                    .frame(maxWidth: 300, alignment: .trailing)
            }
        }
    }

    private var assistantContent: some View {
        VStack(alignment: .leading, spacing: 10) {
            if !message.toolActivities.isEmpty {
                toolActivityDisclosure
            }

            if !message.text.isEmpty {
                GeminiMarkdownView(source: message.text)
                    .equatable()
                    .font(.body)
                    .foregroundStyle(.primary)
                    .textSelection(.enabled)
                    .contextMenu {
                        Button {
                            onCopyText(message.text)
                        } label: {
                            Label("Copy", systemImage: "doc.on.doc")
                        }
                        if message.previewMaterialIds.isEmpty,
                           let onCreatePdf,
                           !store.isBusy,
                           !store.isOffline
                        {
                            Button {
                                onCreatePdf(message.id)
                            } label: {
                                Label("Create PDF", systemImage: "doc.richtext")
                            }
                        }
                    }

                if isLatestAssistant && !store.isBusy {
                    HStack(spacing: 4) {
                        Button {
                            onCopyText(message.text)
                        } label: {
                            Label(isCopied ? "Copied" : "Copy", systemImage: isCopied ? "checkmark" : "doc.on.doc")
                                .font(.caption.weight(.medium))
                                .foregroundStyle(.secondary)
                                .padding(.horizontal, 10)
                                .frame(minHeight: 44)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)

                        if message.previewMaterialIds.isEmpty, let onCreatePdf {
                            Button {
                                onCreatePdf(message.id)
                            } label: {
                                Label("Create PDF", systemImage: "doc.richtext")
                                    .font(.caption.weight(.medium))
                                    .foregroundStyle(store.isOffline ? Color.secondary : CubbyGeminiTheme.accent)
                                    .padding(.horizontal, 10)
                                    .frame(minHeight: 44)
                                    .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .disabled(store.isOffline)
                            .accessibilityIdentifier("cubby.gemini.createPdf.\(message.id)")
                        }
                    }
                }
            }

            if !message.previewMaterialIds.isEmpty {
                VStack(alignment: .leading, spacing: 10) {
                    ForEach(message.previewMaterialIds, id: \.self) { materialId in
                        if let material = store.previewMaterial(id: materialId) {
                            TemporaryPreviewCardView(
                                store: store,
                                material: material,
                                onPreviewLocalPdf: onPreviewLocalPdf,
                                onPrintLocalPdf: onPrintLocalPdf
                            )
                        }
                    }
                }
            }

            if !message.resultCards.isEmpty {
                VStack(alignment: .leading, spacing: 8) {
                    ForEach(message.resultCards) { card in
                        HStack(spacing: 4) {
                            Button {
                                onSelectCard(card)
                            } label: {
                                HStack(spacing: 12) {
                                    Image(systemName: card.systemImage)
                                        .font(.title3)
                                        .foregroundStyle(CubbyGeminiTheme.accent)
                                        .frame(width: 28)

                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(card.title)
                                            .font(.subheadline.weight(.semibold))
                                            .foregroundStyle(.primary)
                                            .multilineTextAlignment(.leading)
                                        Text(card.subtitle)
                                            .font(.caption)
                                            .foregroundStyle(.secondary)
                                            .multilineTextAlignment(.leading)
                                    }

                                    Spacer()

                                    Image(systemName: "chevron.right")
                                        .font(.caption.weight(.semibold))
                                        .foregroundStyle(.tertiary)
                                }
                                .padding(.leading, 14)
                                .padding(.trailing, isPrintablePDFCard(card) && onPrintAsset != nil ? 6 : 14)
                                .padding(.vertical, 10)
                                .frame(minHeight: 44)
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)

                            if case .openAssetQuickLook(let assetId) = card.destination,
                               card.systemImage == "doc.richtext",
                               let onPrintAsset
                            {
                                Button {
                                    CubbyGeminiTheme.triggerLightImpactHaptic()
                                    onPrintAsset(assetId)
                                } label: {
                                    Image(systemName: "printer")
                                        .font(.body)
                                        .foregroundStyle(CubbyGeminiTheme.accent)
                                        .frame(minWidth: 44, minHeight: 44)
                                        .contentShape(Rectangle())
                                }
                                .buttonStyle(.plain)
                                .accessibilityLabel("Print \(card.title)")
                                .accessibilityIdentifier("cubby.gemini.printCard.\(assetId)")
                            }
                        }
                        .background(
                            CubbyGeminiTheme.secondaryBackground,
                            in: RoundedRectangle(cornerRadius: 12, style: .continuous)
                        )
                    }
                }
            }
        }
    }

    private var toolActivityDisclosure: some View {
        VStack(alignment: .leading, spacing: 4) {
            Button {
                CubbyGeminiTheme.triggerSelectionHaptic()
                if reduceMotion {
                    isToolActivityExpanded.toggle()
                } else {
                    withAnimation(.easeInOut(duration: 0.18)) {
                        isToolActivityExpanded.toggle()
                    }
                }
            } label: {
                HStack(spacing: 6) {
                    Text(toolSummaryPillTitle)
                        .font(.caption.weight(.medium))
                        .foregroundStyle(.secondary)
                    Image(systemName: isToolActivityExpanded ? "chevron.up" : "chevron.down")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(.tertiary)
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
                .background(CubbyGeminiTheme.secondaryBackground, in: Capsule())
                .frame(minHeight: 44, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(toolSummaryPillTitle)

            if isToolActivityExpanded {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(message.toolActivities) { activity in
                        HStack(alignment: .firstTextBaseline, spacing: 6) {
                            Text(activity.pillText)
                                .font(.caption)
                                .foregroundStyle(activity.succeeded ? Color.secondary : Color.red)
                        }
                    }
                }
                .padding(.leading, 8)
            }
        }
    }

    private var toolSummaryPillTitle: String {
        if message.toolActivities.count == 1, let only = message.toolActivities.first {
            return only.pillText
        }
        let allSucceeded = message.toolActivities.allSatisfy(\.succeeded)
        let prefix = allSucceeded ? "✓" : "!"
        return "\(prefix) Checked \(message.toolActivities.count) items in Vault"
    }

    private func sentContextLabel(_ snapshot: PlanningContextSnapshot) -> String {
        if let slot = snapshot.slot {
            return "\(snapshot.lessonTitle) · \(slot.dayName) \(slot.displayTime)"
        }
        return snapshot.lessonTitle
    }

    private func isPrintablePDFCard(_ card: GeminiResultCard) -> Bool {
        if case .openAssetQuickLook = card.destination, card.systemImage == "doc.richtext" {
            return true
        }
        return false
    }
}
