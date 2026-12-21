import CubbyClient
import SwiftUI

/// Interactive Temporary Preview card (`ADR-0018`) for one generated material inside a
/// Planning Chat.
///
/// Tap the document header to open Quick Look Preview directly; keep at most two visible primary
/// actions (`Attach to Lesson` + `Print`) plus an overflow menu (`Refine`, `Regenerate`,
/// `Save to Vault`, `Share`) and show the version switcher only once multiple versions exist.
public struct TemporaryPreviewCardView: View {
    @Bindable var store: GeminiStore
    let material: TemporaryPreviewMaterial
    let onPreviewLocalPdf: ((_ filePath: String, _ title: String, _ filename: String?) -> Void)?
    let onPrintLocalPdf: ((_ filePath: String, _ title: String) -> Void)?

    @State private var isRefineSheetPresented = false
    @State private var refineInstructions = ""
    @State private var isLessonPickerPresented = false
    @State private var isReplacePickerPresented = false
    @State private var directReplaceTarget: DirectReplaceSheetTarget?
    @State private var isLoadingReplacePreflight = false
    @State private var suggestedTargetAsset: MobileAssetSummary?
    @State private var isMutatingVault = false
    @State private var statusFeedback: String?
    @State private var actionError: String?

    public init(
        store: GeminiStore,
        material: TemporaryPreviewMaterial,
        onPreviewLocalPdf: ((_ filePath: String, _ title: String, _ filename: String?) -> Void)? = nil,
        onPrintLocalPdf: ((_ filePath: String, _ title: String) -> Void)? = nil
    ) {
        self.store = store
        self.material = material
        self.onPreviewLocalPdf = onPreviewLocalPdf
        self.onPrintLocalPdf = onPrintLocalPdf
    }

    public var body: some View {
        if let version = material.displayedVersion {
            let fileURL = store.previewFileURL(for: version)
            let isSaved = version.savedAssetId != nil
            let isAttachedToSource = material.sourceLessonId.map {
                version.attachedLessonIds.contains($0)
            } ?? false

            VStack(alignment: .leading, spacing: 12) {
                // Tappable document preview header (1 tap -> Quick Look Preview)
                Button {
                    CubbyGeminiTheme.triggerLightImpactHaptic()
                    onPreviewLocalPdf?(version.localFilePath, version.title, version.filename)
                } label: {
                    HStack(spacing: 12) {
                        miniA4Thumbnail
                            .accessibilityHidden(true)

                        VStack(alignment: .leading, spacing: 3) {
                            Text(version.title)
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(.primary)
                                .multilineTextAlignment(.leading)

                            HStack(spacing: 5) {
                                Text(onPreviewLocalPdf != nil ? "A4 PDF · Tap to preview" : "A4 PDF")
                                    .font(.caption)
                                    .foregroundStyle(.secondary)

                                if let sourceLabel = version.sourceLabel, !sourceLabel.isEmpty {
                                    Text("· \(sourceLabel)")
                                        .font(.caption.weight(.medium))
                                        .foregroundStyle(CubbyGeminiTheme.accent)
                                        .accessibilityIdentifier("cubby.gemini.preview.sourceLabel")
                                }

                                if isSaved {
                                    Label("Saved", systemImage: "checkmark.circle.fill")
                                        .font(.caption.weight(.semibold))
                                        .foregroundStyle(CubbyGeminiTheme.accent)
                                }
                            }
                        }

                        Spacer(minLength: 4)

                        if onPreviewLocalPdf != nil {
                            Image(systemName: "chevron.right")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(.tertiary)
                        }
                    }
                    .padding(12)
                    .frame(minHeight: 60, alignment: .leading)
                    .background(
                        CubbyGeminiTheme.primaryBackground,
                        in: RoundedRectangle(cornerRadius: 12, style: .continuous)
                    )
                    .overlay(
                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                            .stroke(Color.secondary.opacity(0.16), lineWidth: 1)
                    )
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .disabled(onPreviewLocalPdf == nil)
                .accessibilityLabel("Preview \(version.title)")
                .accessibilityIdentifier("cubby.gemini.preview.open")

                // Version navigator — shown only once 2+ versions exist
                if material.versions.count > 1 {
                    HStack(spacing: 8) {
                        Button {
                            CubbyGeminiTheme.triggerSelectionHaptic()
                            actionError = nil
                            statusFeedback = nil
                            Task { await store.showPreviousVersion(materialId: material.id) }
                        } label: {
                            Image(systemName: "chevron.left")
                                .font(.caption.weight(.semibold))
                                .frame(width: 30, height: 30)
                                .background(CubbyGeminiTheme.tertiaryBackground, in: Circle())
                                .frame(minWidth: 44, minHeight: 44)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .disabled(!material.canGoPrevious)
                        .accessibilityLabel("Previous version")
                        .accessibilityIdentifier("cubby.gemini.preview.previous")

                        Text(material.positionLabel)
                            .font(.footnote.weight(.semibold))
                            .monospacedDigit()
                            .foregroundStyle(.secondary)
                            .frame(maxWidth: .infinity)
                            .accessibilityIdentifier("cubby.gemini.preview.position")

                        Button {
                            CubbyGeminiTheme.triggerSelectionHaptic()
                            actionError = nil
                            statusFeedback = nil
                            Task { await store.showNextVersion(materialId: material.id) }
                        } label: {
                            Image(systemName: "chevron.right")
                                .font(.caption.weight(.semibold))
                                .frame(width: 30, height: 30)
                                .background(CubbyGeminiTheme.tertiaryBackground, in: Circle())
                                .frame(minWidth: 44, minHeight: 44)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .disabled(!material.canGoNext)
                        .accessibilityLabel("Next version")
                        .accessibilityIdentifier("cubby.gemini.preview.next")
                    }
                }

                // Focused primary row: Attach to Lesson + Print + Overflow Menu (all >= 44 pt)
                HStack(spacing: 8) {
                    Button {
                        CubbyGeminiTheme.triggerLightImpactHaptic()
                        if material.sourceLessonId != nil && !isAttachedToSource {
                            attachDisplayedVersion(lessonId: nil)
                        } else {
                            isLessonPickerPresented = true
                        }
                    } label: {
                        Label(
                            isAttachedToSource ? "Attach Another" : "Attach to Lesson",
                            systemImage: isAttachedToSource ? "link.badge.plus" : "book.closed"
                        )
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(CubbyGeminiTheme.bubbleForeground)
                        .lineLimit(1)
                        .minimumScaleFactor(0.85)
                        .frame(maxWidth: .infinity, minHeight: 44)
                        .padding(.horizontal, 12)
                        .background(
                            CubbyGeminiTheme.bubbleBackground,
                            in: RoundedRectangle(cornerRadius: 12, style: .continuous)
                        )
                    }
                    .buttonStyle(.plain)
                    .disabled(isMutatingVault)
                    .accessibilityIdentifier("cubby.gemini.preview.attach")

                    if let onPrintLocalPdf {
                        Button {
                            CubbyGeminiTheme.triggerLightImpactHaptic()
                            onPrintLocalPdf(version.localFilePath, version.title)
                        } label: {
                            Label("Print", systemImage: "printer")
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(.primary)
                                .frame(minHeight: 44)
                                .padding(.horizontal, 14)
                                .background(
                                    CubbyGeminiTheme.tertiaryBackground,
                                    in: RoundedRectangle(cornerRadius: 12, style: .continuous)
                                )
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("cubby.gemini.preview.print")
                    }

                    Menu {
                        Button {
                            actionError = nil
                            statusFeedback = nil
                            refineInstructions = ""
                            isRefineSheetPresented = true
                        } label: {
                            Label("Refine this version…", systemImage: "wand.and.stars")
                        }
                        .disabled(store.isBusy || store.isOffline)
                        .accessibilityIdentifier("cubby.gemini.preview.refine")

                        Button {
                            actionError = nil
                            statusFeedback = nil
                            Task { await store.regeneratePreview(materialId: material.id) }
                        } label: {
                            Label("Regenerate A4 PDF", systemImage: "arrow.clockwise")
                        }
                        .disabled(store.isBusy || store.isOffline)
                        .accessibilityIdentifier("cubby.gemini.preview.regenerate")

                        Divider()

                        Button {
                            saveDisplayedVersion()
                        } label: {
                            Label(
                                isSaved ? "Saved to Vault" : "Save to Vault",
                                systemImage: isSaved ? "checkmark.circle.fill" : "square.and.arrow.down"
                            )
                        }
                        .disabled(isMutatingVault || isSaved)
                        .accessibilityIdentifier("cubby.gemini.preview.save")

                        Button {
                            actionError = nil
                            statusFeedback = nil
                            isReplacePickerPresented = true
                        } label: {
                            Label("Update existing Asset…", systemImage: "arrow.triangle.2.circlepath")
                        }
                        .disabled(isMutatingVault)
                        .accessibilityIdentifier("cubby.gemini.preview.updateExisting")

                        ShareLink(
                            item: fileURL,
                            preview: SharePreview(version.title)
                        ) {
                            Label("Share PDF…", systemImage: "square.and.arrow.up")
                        }
                        .accessibilityIdentifier("cubby.gemini.preview.share")
                    } label: {
                        Image(systemName: "ellipsis")
                            .font(.body.weight(.semibold))
                            .foregroundStyle(.primary)
                            .frame(minWidth: 44, minHeight: 44)
                            .background(
                                CubbyGeminiTheme.tertiaryBackground,
                                in: RoundedRectangle(cornerRadius: 12, style: .continuous)
                            )
                    }
                    .accessibilityLabel("More PDF actions")
                    .accessibilityIdentifier("cubby.gemini.preview.more")
                }

                if let suggested = suggestedTargetAsset, !isSaved {
                    SuggestedAssetReplaceChip(
                        assetTitle: suggested.title,
                        isLoading: isLoadingReplacePreflight,
                        isDisabled: isMutatingVault || isLoadingReplacePreflight,
                        accessibilityIdentifier: "cubby.gemini.preview.quickReplace"
                    ) {
                        openDirectReplacement(targetAsset: suggested)
                    }
                }

                if isMutatingVault {
                    HStack(spacing: 6) {
                        ProgressView()
                            .controlSize(.small)
                        Text("Saving to Vault…")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }

                if let statusFeedback {
                    Label(statusFeedback, systemImage: "checkmark.circle.fill")
                        .font(.caption)
                        .foregroundStyle(CubbyGeminiTheme.accent)
                }

                if let actionError {
                    Label(actionError, systemImage: "exclamationmark.triangle.fill")
                        .font(.caption)
                        .foregroundStyle(.red)
                }
            }
            .padding(14)
            .background(
                CubbyGeminiTheme.secondaryBackground,
                in: RoundedRectangle(cornerRadius: 16, style: .continuous)
            )
            .overlay(
                RoundedRectangle(cornerRadius: 16, style: .continuous)
                    .stroke(Color.secondary.opacity(0.16), lineWidth: 1)
            )
            .accessibilityElement(children: .contain)
            .accessibilityIdentifier("cubby.gemini.previewCard.\(material.id)")
            .sheet(isPresented: $isRefineSheetPresented) {
                refinePromptSheet(version: version)
            }
            .sheet(isPresented: $isLessonPickerPresented) {
                GeminiLessonPickerSheet(store: store) { selectedLesson in
                    attachDisplayedVersion(lessonId: selectedLesson.id, lessonTitle: selectedLesson.title)
                }
            }
            .sheet(isPresented: $isReplacePickerPresented) {
                ReplaceTargetAssetPickerSheet(
                    store: store,
                    materialId: material.id,
                    contextLessonId: material.sourceLessonId ?? store.planningContext?.lessonId,
                    suggestedTargetAssetId: material.effectiveSuggestedTargetAssetId,
                    onReplaced: { result in
                        statusFeedback = result.unchanged
                            ? "\"\(result.asset.title)\" is already up to date"
                            : "Updated \"\(result.asset.title)\""
                    }
                )
            }
            .sheet(item: $directReplaceTarget) { target in
                ReplaceAssetFileConfirmSheet(
                    preflight: target.preflight,
                    contextLessonId: target.contextLessonId,
                    onConfirm: { resetPrepProgress in
                        try await store.replaceExistingAssetWithPreview(
                            materialId: target.materialId,
                            targetAssetId: target.preflight.assetId,
                            resetPrepProgress: resetPrepProgress
                        )
                    },
                    onCompleted: { result in
                        statusFeedback = result.unchanged
                            ? "\"\(result.asset.title)\" is already up to date"
                            : "Updated \"\(result.asset.title)\""
                    }
                )
            }
            .task(id: "\(material.id):\(material.displayedVersionIndex):\(material.effectiveSuggestedTargetAssetId ?? "")") {
                suggestedTargetAsset = await store.resolveSuggestedTargetAsset(
                    for: material.id,
                    explicitSuggestedId: material.effectiveSuggestedTargetAssetId
                )
            }
        }
    }

    private var miniA4Thumbnail: some View {
        VStack(alignment: .leading, spacing: 3) {
            RoundedRectangle(cornerRadius: 1.5)
                .fill(CubbyGeminiTheme.accent)
                .frame(width: 24, height: 3.5)
            RoundedRectangle(cornerRadius: 1)
                .fill(Color.secondary.opacity(0.35))
                .frame(height: 2)
            HStack(spacing: 3) {
                RoundedRectangle(cornerRadius: 2)
                    .stroke(Color.secondary.opacity(0.35), lineWidth: 0.8)
                RoundedRectangle(cornerRadius: 2)
                    .stroke(Color.secondary.opacity(0.35), lineWidth: 0.8)
            }
            HStack(spacing: 3) {
                RoundedRectangle(cornerRadius: 2)
                    .stroke(Color.secondary.opacity(0.35), lineWidth: 0.8)
                RoundedRectangle(cornerRadius: 2)
                    .stroke(Color.secondary.opacity(0.35), lineWidth: 0.8)
            }
        }
        .padding(5)
        .frame(width: 40, height: 52)
        .background(Color.white, in: RoundedRectangle(cornerRadius: 6, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 6, style: .continuous)
                .stroke(Color.secondary.opacity(0.22), lineWidth: 1)
        )
    }

    // MARK: - Refine Sheet

    private func refinePromptSheet(version: TemporaryPreviewVersion) -> some View {
        NavigationStack {
            Form {
                Section {
                    Text(
                        "Refining Version \(version.versionNumber) (\(version.title)). Your new version will be added without replacing earlier attempts."
                    )
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                }
                Section("What should Cubby change?") {
                    TextEditor(text: $refineInstructions)
                        .frame(minHeight: 140)
                        .accessibilityIdentifier("cubby.gemini.refine.instructions")
                }
            }
            .navigationTitle("Refine V\(version.versionNumber)")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") {
                        isRefineSheetPresented = false
                    }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Refine") {
                        let prompt = refineInstructions.trimmingCharacters(in: .whitespacesAndNewlines)
                        guard !prompt.isEmpty else { return }
                        isRefineSheetPresented = false
                        Task {
                            await store.refinePreview(materialId: material.id, instructions: prompt)
                        }
                    }
                    .disabled(refineInstructions.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    .accessibilityIdentifier("cubby.gemini.refine.submit")
                }
            }
        }
        .presentationDetents([.medium])
    }

    // MARK: - Actions

    private func saveDisplayedVersion() {
        isMutatingVault = true
        actionError = nil
        statusFeedback = nil
        Task {
            defer { isMutatingVault = false }
            do {
                let asset = try await store.savePreviewToVault(materialId: material.id)
                CubbyGeminiTheme.triggerSuccessHaptic()
                statusFeedback = "Saved \"\(asset.title)\" to Vault"
            } catch {
                actionError = error.localizedDescription
            }
        }
    }

    private func attachDisplayedVersion(lessonId: String?, lessonTitle: String? = nil) {
        isMutatingVault = true
        actionError = nil
        statusFeedback = nil
        Task {
            defer { isMutatingVault = false }
            do {
                _ = try await store.attachPreviewToLesson(materialId: material.id, lessonId: lessonId)
                CubbyGeminiTheme.triggerSuccessHaptic()
                if let lessonTitle {
                    statusFeedback = "Attached to \"\(lessonTitle)\""
                } else {
                    statusFeedback = "Attached to Lesson"
                }
            } catch GeminiPreviewError.lessonDestinationRequired {
                isLessonPickerPresented = true
            } catch {
                actionError = error.localizedDescription
            }
        }
    }

    private func openDirectReplacement(targetAsset: MobileAssetSummary) {
        guard !isLoadingReplacePreflight else { return }
        isLoadingReplacePreflight = true
        actionError = nil
        statusFeedback = nil
        Task {
            defer { isLoadingReplacePreflight = false }
            do {
                let preflight = try await store.inspectPreviewReplacement(
                    materialId: material.id,
                    targetAssetId: targetAsset.id
                )
                directReplaceTarget = DirectReplaceSheetTarget(
                    materialId: material.id,
                    contextLessonId: material.sourceLessonId ?? store.planningContext?.lessonId,
                    preflight: preflight
                )
            } catch {
                actionError = error.localizedDescription
            }
        }
    }
}
