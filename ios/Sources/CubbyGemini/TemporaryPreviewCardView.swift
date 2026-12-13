import CubbyClient
import SwiftUI

private enum PreviewCardTheme {
    static let emerald = Color(red: 0.063, green: 0.725, blue: 0.506)
}

/// Interactive Temporary Preview card (`ADR-0018`) for one generated material inside a
/// Planning Chat. Supports chronological version navigation (`"Version X of Y"`),
/// `"Refined from Vn"` source badges, offline Quick Look preview, direct printing,
/// native sharing, Regenerate, Refine, Save to Vault, and Attach to Lesson.
public struct TemporaryPreviewCardView: View {
    @Bindable var store: GeminiStore
    let material: TemporaryPreviewMaterial
    let onPreviewLocalPdf: ((_ filePath: String, _ title: String, _ filename: String?) -> Void)?
    let onPrintLocalPdf: ((_ filePath: String, _ title: String) -> Void)?

    @State private var isRefineSheetPresented = false
    @State private var refineInstructions = ""
    @State private var isLessonPickerPresented = false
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

            VStack(alignment: .leading, spacing: 10) {
                // Header: icon, title, saved/attached pills
                HStack(alignment: .top, spacing: 10) {
                    Image(systemName: "doc.richtext.fill")
                        .font(.title2)
                        .foregroundStyle(PreviewCardTheme.emerald)
                        .frame(width: 28, height: 28)
                        .accessibilityHidden(true)

                    VStack(alignment: .leading, spacing: 3) {
                        Text(version.title)
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(.primary)
                            .multilineTextAlignment(.leading)

                        HStack(spacing: 6) {
                            Text("A4 PDF")
                                .font(.caption2.weight(.semibold))
                                .foregroundStyle(.secondary)

                            if let sourceLabel = version.sourceLabel, !sourceLabel.isEmpty {
                                Text("· \(sourceLabel)")
                                    .font(.caption2.weight(.medium))
                                    .foregroundStyle(PreviewCardTheme.emerald)
                                    .accessibilityIdentifier("cubby.gemini.preview.sourceLabel")
                            }

                            if isSaved {
                                Label("Saved", systemImage: "checkmark.circle.fill")
                                    .font(.caption2.weight(.semibold))
                                    .foregroundStyle(PreviewCardTheme.emerald)
                            } else {
                                Text("· Temporary preview")
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                            }
                        }
                    }

                    Spacer(minLength: 4)
                }

                // Version navigator ("Version X of Y")
                HStack(spacing: 8) {
                    Button {
                        actionError = nil
                        statusFeedback = nil
                        Task { await store.showPreviousVersion(materialId: material.id) }
                    } label: {
                        Image(systemName: "chevron.left")
                            .font(.caption.weight(.semibold))
                            .frame(minWidth: 36, minHeight: 36)
                            .background(secondarySurfaceColor, in: Circle())
                    }
                    .buttonStyle(.plain)
                    .disabled(!material.canGoPrevious)
                    .accessibilityLabel("Previous version")
                    .accessibilityIdentifier("cubby.gemini.preview.previous")

                    Text(material.positionLabel)
                        .font(.caption.weight(.semibold))
                        .monospacedDigit()
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity)
                        .accessibilityIdentifier("cubby.gemini.preview.position")

                    Button {
                        actionError = nil
                        statusFeedback = nil
                        Task { await store.showNextVersion(materialId: material.id) }
                    } label: {
                        Image(systemName: "chevron.right")
                            .font(.caption.weight(.semibold))
                            .frame(minWidth: 36, minHeight: 36)
                            .background(secondarySurfaceColor, in: Circle())
                    }
                    .buttonStyle(.plain)
                    .disabled(!material.canGoNext)
                    .accessibilityLabel("Next version")
                    .accessibilityIdentifier("cubby.gemini.preview.next")
                }

                // Primary offline-capable actions: Preview, Print, Share
                HStack(spacing: 8) {
                    if let onPreviewLocalPdf {
                        Button {
                            onPreviewLocalPdf(version.localFilePath, version.title, version.filename)
                        } label: {
                            Label("Preview", systemImage: "eye")
                                .font(.caption.weight(.semibold))
                                .frame(maxWidth: .infinity, minHeight: 40)
                        }
                        .buttonStyle(.bordered)
                        .accessibilityIdentifier("cubby.gemini.preview.open")
                    }

                    if let onPrintLocalPdf {
                        Button {
                            onPrintLocalPdf(version.localFilePath, version.title)
                        } label: {
                            Label("Print", systemImage: "printer")
                                .font(.caption.weight(.semibold))
                                .frame(maxWidth: .infinity, minHeight: 40)
                        }
                        .buttonStyle(.bordered)
                        .accessibilityIdentifier("cubby.gemini.preview.print")
                    }

                    ShareLink(
                        item: fileURL,
                        preview: SharePreview(version.title)
                    ) {
                        Label("Share", systemImage: "square.and.arrow.up")
                            .font(.caption.weight(.semibold))
                            .frame(maxWidth: .infinity, minHeight: 40)
                    }
                    .buttonStyle(.bordered)
                    .accessibilityIdentifier("cubby.gemini.preview.share")
                }

                // Iteration actions: Regenerate, Refine
                HStack(spacing: 8) {
                    Button {
                        actionError = nil
                        statusFeedback = nil
                        Task { await store.regeneratePreview(materialId: material.id) }
                    } label: {
                        Label("Regenerate", systemImage: "arrow.clockwise")
                            .font(.caption.weight(.semibold))
                            .frame(maxWidth: .infinity, minHeight: 40)
                    }
                    .buttonStyle(.bordered)
                    .disabled(store.isBusy || store.isOffline)
                    .accessibilityIdentifier("cubby.gemini.preview.regenerate")

                    Button {
                        actionError = nil
                        statusFeedback = nil
                        refineInstructions = ""
                        isRefineSheetPresented = true
                    } label: {
                        Label("Refine", systemImage: "wand.and.stars")
                            .font(.caption.weight(.semibold))
                            .frame(maxWidth: .infinity, minHeight: 40)
                    }
                    .buttonStyle(.bordered)
                    .disabled(store.isBusy || store.isOffline)
                    .accessibilityIdentifier("cubby.gemini.preview.refine")
                }

                // Vault write actions: Save to Vault, Attach to Lesson
                HStack(spacing: 8) {
                    Button {
                        saveDisplayedVersion()
                    } label: {
                        Label(
                            isSaved ? "Saved to Vault" : "Save to Vault",
                            systemImage: isSaved ? "checkmark.circle.fill" : "square.and.arrow.down"
                        )
                        .font(.caption.weight(.semibold))
                        .frame(maxWidth: .infinity, minHeight: 40)
                    }
                    .buttonStyle(.bordered)
                    .disabled(isMutatingVault || isSaved)
                    .accessibilityIdentifier("cubby.gemini.preview.save")

                    Button {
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
                        .font(.caption.weight(.semibold))
                        .frame(maxWidth: .infinity, minHeight: 40)
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(PreviewCardTheme.emerald)
                    .disabled(isMutatingVault)
                    .accessibilityIdentifier("cubby.gemini.preview.attach")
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
                        .foregroundStyle(PreviewCardTheme.emerald)
                }

                if let actionError {
                    Label(actionError, systemImage: "exclamationmark.triangle.fill")
                        .font(.caption)
                        .foregroundStyle(.red)
                }
            }
            .padding(14)
            .background(cardSurfaceColor, in: RoundedRectangle(cornerRadius: 14, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: 14, style: .continuous)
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
        }
    }

    // MARK: - Refine Sheet

    private func refinePromptSheet(version: TemporaryPreviewVersion) -> some View {
        NavigationStack {
            Form {
                Section {
                    Text("Refining Version \(version.versionNumber) (\(version.title)). Your new version will be added without replacing earlier attempts.")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                }
                Section("What should Gemini change?") {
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

    private var cardSurfaceColor: Color {
        #if canImport(UIKit)
        Color(uiColor: .secondarySystemBackground)
        #else
        Color(nsColor: .controlBackgroundColor)
        #endif
    }

    private var secondarySurfaceColor: Color {
        #if canImport(UIKit)
        Color(uiColor: .tertiarySystemBackground)
        #else
        Color(nsColor: .textBackgroundColor)
        #endif
    }
}
