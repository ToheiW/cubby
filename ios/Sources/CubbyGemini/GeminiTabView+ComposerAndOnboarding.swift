import CubbyClient
import SwiftUI

#if canImport(PhotosUI)
import PhotosUI
#endif
#if canImport(UIKit)
import UIKit
#elseif canImport(AppKit)
import AppKit
#endif

extension GeminiTabView {
    // MARK: - API Key Setup (Guided Onboarding + Paste + Verification)

    var apiKeySetupView: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                Image(systemName: "sparkles")
                    .font(.largeTitle)
                    .foregroundStyle(CubbyGeminiTheme.accent)
                    .accessibilityHidden(true)

                VStack(alignment: .leading, spacing: 8) {
                    Text("Connect Gemini")
                        .font(.title2.weight(.bold))
                        .foregroundStyle(.primary)

                    Text(
                        "Draft printable A4 worksheets, adapt Lessons, and check your Timetable from your iPhone. All other tabs keep working offline."
                    )
                    .font(.body)
                    .foregroundStyle(.secondary)
                }

                VStack(alignment: .leading, spacing: 0) {
                    HStack {
                        Text("1. Create a free key in Google AI Studio")
                            .font(.subheadline)
                            .foregroundStyle(.primary)
                        Spacer(minLength: 8)
                        if let studioURL = URL(string: "https://aistudio.google.com/apikey") {
                            Link(destination: studioURL) {
                                Label("Open", systemImage: "arrow.up.right.square")
                                    .font(.subheadline.weight(.semibold))
                                    .frame(minHeight: 44)
                            }
                        }
                    }
                    .padding(.horizontal, 14)

                    Divider()
                        .padding(.leading, 14)

                    Text("2. Copy it, then tap Paste below")
                        .font(.subheadline)
                        .foregroundStyle(.primary)
                        .padding(.horizontal, 14)
                        .padding(.vertical, 12)
                }
                .background(
                    CubbyGeminiTheme.secondaryBackground,
                    in: RoundedRectangle(cornerRadius: 12, style: .continuous)
                )

                VStack(alignment: .leading, spacing: 10) {
                    HStack(spacing: 8) {
                        SecureField("Paste Gemini API key", text: $apiKeyDraft)
                            .textFieldStyle(.roundedBorder)
                            .frame(minHeight: 44)
                            .focused($focusedField, equals: .apiKeySetup)
                            .submitLabel(.done)
                            .onSubmit {
                                if apiKeyDraft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                                    dismissKeyboard()
                                } else {
                                    saveAndVerifyDraftAPIKey()
                                }
                            }
                            .accessibilityLabel("Gemini API key")

                        Button {
                            pasteFromClipboard()
                        } label: {
                            Label("Paste", systemImage: "doc.on.clipboard")
                                .font(.subheadline.weight(.semibold))
                                .padding(.horizontal, 12)
                                .frame(minHeight: 44)
                                .background(
                                    CubbyGeminiTheme.secondaryBackground,
                                    in: RoundedRectangle(cornerRadius: 10, style: .continuous)
                                )
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Paste API key from clipboard")
                    }

                    if let apiKeyError {
                        Text(apiKeyError)
                            .font(.footnote)
                            .foregroundStyle(.red)
                    }

                    Button {
                        saveAndVerifyDraftAPIKey()
                    } label: {
                        HStack(spacing: 8) {
                            if isVerifyingKey {
                                ProgressView()
                                    .tint(CubbyGeminiTheme.bubbleForeground)
                            }
                            Text(isVerifyingKey ? "Verifying Key…" : "Save & Verify Key")
                                .font(.headline)
                        }
                        .foregroundStyle(CubbyGeminiTheme.bubbleForeground)
                        .frame(maxWidth: .infinity, minHeight: 44)
                        .background(
                            CubbyGeminiTheme.bubbleBackground,
                            in: RoundedRectangle(cornerRadius: 12, style: .continuous)
                        )
                    }
                    .buttonStyle(.plain)
                    .opacity(apiKeyDraft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || isVerifyingKey ? 0.45 : 1)
                    .disabled(apiKeyDraft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || isVerifyingKey)

                    Label(
                        "Saved privately on this iPhone only — never synced into your MacBook Vault.",
                        systemImage: "lock.shield"
                    )
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                }
            }
            .padding(24)
            .frame(maxWidth: 560, alignment: .leading)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .scrollDismissesKeyboard(.immediately)
        .scrollBounceBehavior(.always, axes: .vertical)
        .onTapGesture {
            dismissKeyboard()
        }
    }

    // MARK: - Composer Bar

    var shouldShowPlanningContextCard: Bool {
        let hasClassPulsePill = store.activeThreadId == nil && store.availableClassPulse != nil
        if case .lesson = store.currentScope {
            return (store.planningContext != nil && !store.isContextRemoved)
                || store.isContextRemoved
                || hasClassPulsePill
                || store.contextUpdateNotice != nil
                || store.unavailableSourceNotice != nil
        }
        return hasClassPulsePill
            || store.contextUpdateNotice != nil
            || store.unavailableSourceNotice != nil
    }

    var composerBar: some View {
        VStack(alignment: .leading, spacing: 8) {
            if shouldShowPlanningContextCard {
                PlanningContextCardView(store: store)
                    .padding(.horizontal, 12)
                    .padding(.top, 8)
            }

            if !store.pendingAttachments.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 12) {
                        ForEach(store.pendingAttachments) { attachment in
                            attachmentThumbnailTile(attachment)
                        }
                    }
                    .padding(.horizontal, 16)
                    .padding(.top, 10)
                    .padding(.bottom, 2)
                }
                .fixedSize(horizontal: false, vertical: true)
            }

            composerModeBar
                .padding(.horizontal, 12)
                .padding(.top, shouldShowPlanningContextCard || !store.pendingAttachments.isEmpty ? 0 : 8)
                .fixedSize(horizontal: false, vertical: true)

            HStack(alignment: .bottom, spacing: 8) {
                #if canImport(PhotosUI)
                PhotosPicker(
                    selection: $selectedPhotoItem,
                    matching: .images,
                    photoLibrary: .shared()
                ) {
                    Image(systemName: "photo.badge.plus")
                        .font(.title3)
                        .frame(minWidth: 44, minHeight: 44)
                }
                .disabled(store.isBusy || isAwaitingConfirmation)
                .accessibilityLabel("Attach photo")
                #endif

                TextField("Message Cubby…", text: $store.draftText, axis: .vertical)
                    .lineLimit(1 ... 5)
                    .textFieldStyle(.plain)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                    .frame(minHeight: 44)
                    .background(
                        CubbyGeminiTheme.secondaryBackground,
                        in: RoundedRectangle(cornerRadius: 16, style: .continuous)
                    )
                    .focused($focusedField, equals: .composer)
                    .disabled(isAwaitingConfirmation)
                    .accessibilityIdentifier("cubby.gemini.composer")

                if store.isBusy {
                    Button {
                        CubbyGeminiTheme.triggerLightImpactHaptic()
                        store.cancelCurrentTurn()
                    } label: {
                        Image(systemName: "stop.circle.fill")
                            .font(.title2)
                            .foregroundStyle(.secondary)
                            .frame(minWidth: 44, minHeight: 44)
                    }
                    .accessibilityLabel("Stop response")
                } else {
                    Button {
                        CubbyGeminiTheme.triggerLightImpactHaptic()
                        dismissKeyboard()
                        Task { await store.sendDraft() }
                    } label: {
                        Image(systemName: "arrow.up.circle.fill")
                            .font(.title2)
                            .frame(minWidth: 44, minHeight: 44)
                    }
                    .disabled(!store.canSendDraft)
                    .accessibilityLabel("Send message")
                    .accessibilityIdentifier("cubby.gemini.send")
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
        }
        .background(CubbyGeminiTheme.primaryBackground)
    }

    var composerModeBar: some View {
        HStack(spacing: 8) {
            Menu {
                Picker("Thinking Level", selection: Binding(
                    get: { store.thinkingLevel },
                    set: { level in
                        CubbyGeminiTheme.triggerSelectionHaptic()
                        dismissKeyboard()
                        Task { await store.selectThinkingLevel(level) }
                    }
                )) {
                    ForEach(GeminiThinkingLevel.allCases, id: \.self) { level in
                        Text(level.label).tag(level)
                    }
                }
            } label: {
                HStack(spacing: 5) {
                    Image(systemName: "brain")
                        .font(.caption.weight(.semibold))
                    Text("Think: \(store.thinkingLevel.title)")
                        .font(.caption.weight(.semibold))
                        .lineLimit(1)
                    Image(systemName: "chevron.down")
                        .font(.caption2.weight(.bold))
                        .foregroundStyle(.secondary)
                }
                .foregroundStyle(.primary)
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(CubbyGeminiTheme.secondaryBackground, in: Capsule())
            }
            .disabled(!store.canChangeModel)
            .accessibilityLabel("Thinking level \(store.thinkingLevel.title)")
            .accessibilityIdentifier("cubby.gemini.thinking")

            Menu {
                Picker("Audience", selection: Binding(
                    get: { store.audience },
                    set: { selection in
                        CubbyGeminiTheme.triggerSelectionHaptic()
                        dismissKeyboard()
                        Task { await store.selectAudience(selection) }
                    }
                )) {
                    ForEach(GeminiAudience.allCases, id: \.self) { profile in
                        Text(profile.label).tag(profile)
                    }
                }
            } label: {
                HStack(spacing: 5) {
                    Image(systemName: "person.2")
                        .font(.caption.weight(.semibold))
                    Text(store.audience.title)
                        .font(.caption.weight(.semibold))
                        .lineLimit(1)
                    Image(systemName: "chevron.down")
                        .font(.caption2.weight(.bold))
                        .foregroundStyle(.secondary)
                }
                .foregroundStyle(.primary)
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(CubbyGeminiTheme.secondaryBackground, in: Capsule())
            }
            .disabled(!store.canChangeModel)
            .accessibilityLabel("Audience \(store.audience.label)")
            .accessibilityIdentifier("cubby.gemini.audience")

            Spacer(minLength: 0)

            if focusedField != nil {
                Button {
                    CubbyGeminiTheme.triggerLightImpactHaptic()
                    dismissKeyboard()
                } label: {
                    Image(systemName: "keyboard.chevron.compact.down")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                        .background(CubbyGeminiTheme.secondaryBackground, in: Capsule())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Dismiss keyboard")
                .accessibilityIdentifier("cubby.gemini.dismissKeyboard")
            }
        }
    }

    func attachmentThumbnailTile(_ attachment: ComposerImageAttachment) -> some View {
        ZStack(alignment: .topTrailing) {
            attachmentImagePreview(data: attachment.data)
                .frame(width: 60, height: 60)
                .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .stroke(Color.secondary.opacity(0.22), lineWidth: 1)
                )

            Button {
                CubbyGeminiTheme.triggerLightImpactHaptic()
                store.removeAttachment(id: attachment.id)
            } label: {
                Image(systemName: "xmark.circle.fill")
                    .font(.body)
                    .symbolRenderingMode(.palette)
                    .foregroundStyle(CubbyGeminiTheme.primaryBackground, Color.primary)
                    .frame(minWidth: 44, minHeight: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .offset(x: 14, y: -14)
            .accessibilityLabel("Remove \(attachment.displayName)")
        }
    }

    @ViewBuilder
    func attachmentImagePreview(data: Data) -> some View {
        #if canImport(UIKit)
        if let image = UIImage(data: data) {
            Image(uiImage: image)
                .resizable()
                .scaledToFill()
        } else {
            attachmentFallbackIcon
        }
        #elseif canImport(AppKit)
        if let image = NSImage(data: data) {
            Image(nsImage: image)
                .resizable()
                .scaledToFill()
        } else {
            attachmentFallbackIcon
        }
        #else
        attachmentFallbackIcon
        #endif
    }

    var attachmentFallbackIcon: some View {
        ZStack {
            CubbyGeminiTheme.secondaryBackground
            Image(systemName: "photo")
                .foregroundStyle(CubbyGeminiTheme.accent)
        }
    }
}
