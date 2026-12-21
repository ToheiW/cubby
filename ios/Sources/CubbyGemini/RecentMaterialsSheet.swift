import CoreTransferable
import CubbyClient
import Dispatch
import SwiftUI
import UniformTypeIdentifiers

/// `Transferable` wrapper that exports a generated preview PDF under its clean teacher-facing
/// filename (without the internal `<materialId>-vN-` storage prefix) into a temporary directory.
nonisolated struct ShareableGeneratedPDF: Transferable, Sendable {
    let sourceURL: URL
    let suggestedFilename: String

    private static let stagingQueue = DispatchQueue(
        label: "com.cubby.lessonvault.gemini-share-staging",
        qos: .userInitiated
    )

    static var stagingRootURL: URL {
        FileManager.default.temporaryDirectory
            .appendingPathComponent("CubbyGeminiShareStaging", isDirectory: true)
    }

    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(exportedContentType: .pdf) { item in
            let destURL = try Self.stageCleanCopy(
                sourceURL: item.sourceURL,
                suggestedFilename: item.suggestedFilename
            )
            return SentTransferredFile(destURL, allowAccessingOriginalFile: false)
        }
        .suggestedFileName { item in
            Self.cleanFilename(item.suggestedFilename)
        }
    }

    static func cleanFilename(_ raw: String) -> String {
        var sanitized = raw
            .replacingOccurrences(of: "/", with: "_")
            .replacingOccurrences(of: "\\", with: "_")
            .replacingOccurrences(of: ":", with: "_")
            .replacingOccurrences(of: "\0", with: "")
        sanitized = String(sanitized.unicodeScalars.filter { !CharacterSet.controlCharacters.contains($0) })
            .trimmingCharacters(in: .whitespacesAndNewlines)
        while sanitized.hasPrefix(".") {
            sanitized.removeFirst()
        }
        if sanitized.isEmpty {
            return "Material.pdf"
        }
        let url = URL(fileURLWithPath: sanitized)
        if url.pathExtension.lowercased() != "pdf" {
            return "\(sanitized).pdf"
        }
        return sanitized
    }

    static func stageCleanCopy(
        sourceURL: URL,
        suggestedFilename: String,
        stagingRootURL: URL = ShareableGeneratedPDF.stagingRootURL
    ) throws -> URL {
        let fileManager = FileManager.default
        let batchDir = stagingRootURL.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try fileManager.createDirectory(at: batchDir, withIntermediateDirectories: true)
        let filename = cleanFilename(suggestedFilename)
        let destURL = batchDir.appendingPathComponent(filename, isDirectory: false)
        try fileManager.copyItem(at: sourceURL, to: destURL)
        return destURL
    }

    static func scheduleStaleStagingCleanup(
        in stagingRootURL: URL = ShareableGeneratedPDF.stagingRootURL
    ) {
        stagingQueue.async {
            let fileManager = FileManager.default
            guard fileManager.fileExists(atPath: stagingRootURL.path) else { return }
            if let entries = try? fileManager.contentsOfDirectory(
                at: stagingRootURL,
                includingPropertiesForKeys: nil
            ) {
                for entry in entries {
                    try? fileManager.removeItem(at: entry)
                }
            }
        }
    }
}

/// Deferred action invoked after `RecentMaterialsSheet` finishes dismissing so Quick Look,
/// Print, or thread navigation never collides with an active sheet presentation on iOS.
enum RecentMaterialDismissAction {
    case preview(filePath: String, title: String, filename: String)
    case printPdf(filePath: String, title: String)
    case openChat(threadId: String)
}

/// Cross-chat chronological list of Gemini-generated materials (`ADR-0018`) for quick preview,
/// print/reprint, share, save to Vault, or jumping back to the originating Planning Chat.
struct RecentMaterialsSheet: View {
    @Bindable var store: GeminiStore
    let canPreview: Bool
    let canPrint: Bool
    let onDismissWithAction: (RecentMaterialDismissAction?) -> Void

    @State private var searchText = ""
    @State private var isLoading = false
    @State private var savingMaterialIds: Set<String> = []
    @State private var inspectingMaterialIds: Set<String> = []
    @State private var suggestedAssetsByMaterialId: [String: MobileAssetSummary] = [:]
    @State private var replacePickerTarget: RecentGeneratedMaterial?
    @State private var directReplaceTarget: DirectReplaceSheetTarget?
    @State private var feedbackByMaterialId: [String: String] = [:]
    @State private var errorByMaterialId: [String: String] = [:]
    @State private var pendingDeleteMaterial: RecentGeneratedMaterial?

    private var filteredMaterials: [RecentGeneratedMaterial] {
        let query = searchText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else { return store.recentMaterials }
        return store.recentMaterials.filter { item in
            item.title.localizedCaseInsensitiveContains(query)
                || item.threadTitle.localizedCaseInsensitiveContains(query)
                || item.filename.localizedCaseInsensitiveContains(query)
        }
    }

    var body: some View {
        NavigationStack {
            Group {
                if isLoading && store.recentMaterials.isEmpty {
                    ProgressView("Loading recent materials…")
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else if filteredMaterials.isEmpty {
                    emptyStateView
                } else {
                    ScrollView {
                        LazyVStack(spacing: 12) {
                            ForEach(filteredMaterials) { item in
                                recentMaterialCard(item)
                            }
                        }
                        .padding(.horizontal, 16)
                        .padding(.vertical, 12)
                    }
                    .refreshable {
                        await store.refreshRecentMaterials()
                    }
                }
            }
            .background(CubbyGeminiTheme.primaryBackground)
            .navigationTitle("Recent Materials")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .searchable(text: $searchText, prompt: "Search materials or chats")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Done") {
                        onDismissWithAction(nil)
                    }
                    .accessibilityIdentifier("cubby.gemini.recentMaterials.done")
                }
            }
            .task {
                ShareableGeneratedPDF.scheduleStaleStagingCleanup()
                isLoading = true
                await store.refreshRecentMaterials()
                await refreshSuggestedTargets()
                isLoading = false
            }
            .task(id: store.recentMaterials.map { "\($0.materialId):\($0.suggestedTargetAssetId ?? ""):\($0.savedAssetId ?? "")" }) {
                await refreshSuggestedTargets()
            }
            .sheet(item: $replacePickerTarget) { item in
                ReplaceTargetAssetPickerSheet(
                    store: store,
                    materialId: item.materialId,
                    contextLessonId: item.sourceLessonId,
                    suggestedTargetAssetId: item.suggestedTargetAssetId,
                    onReplaced: { result in
                        feedbackByMaterialId[item.materialId] = result.unchanged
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
                        feedbackByMaterialId[target.materialId] = result.unchanged
                            ? "\"\(result.asset.title)\" is already up to date"
                            : "Updated \"\(result.asset.title)\""
                    }
                )
            }
            .confirmationDialog(
                pendingDeleteMaterial?.isSavedToVault == true
                    ? "Delete Local Preview?"
                    : "Delete Temporary Preview?",
                isPresented: Binding(
                    get: { pendingDeleteMaterial != nil },
                    set: { if !$0 { pendingDeleteMaterial = nil } }
                ),
                titleVisibility: .visible,
                presenting: pendingDeleteMaterial
            ) { item in
                Button(
                    item.isSavedToVault ? "Delete Local Preview" : "Delete Preview",
                    role: .destructive
                ) {
                    pendingDeleteMaterial = nil
                    deletePreviewMaterial(item)
                }
                Button("Cancel", role: .cancel) {
                    pendingDeleteMaterial = nil
                }
            } message: { item in
                if item.isSavedToVault {
                    Text(
                        "This removes \"\(item.title)\" from your chat and Recent Materials on this iPhone. Your saved Vault Asset stays intact."
                    )
                } else {
                    Text(
                        "\"\(item.title)\" has not been saved to your Vault yet. Deleting it will permanently remove the local preview PDF from this iPhone."
                    )
                }
            }
        }
        .tint(CubbyGeminiTheme.accent)
    }

    private var emptyStateView: some View {
        let isSearching = !searchText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        return ContentUnavailableView(
            isSearching ? "No Matching Materials" : "No Generated Materials Yet",
            systemImage: "doc.on.doc",
            description: Text(
                isSearching
                    ? "Try a different title or chat name."
                    : "PDF worksheets and handouts created in your Planning Chats will appear here for quick preview, reprinting, and sharing."
            )
        )
        .accessibilityIdentifier("cubby.gemini.recentMaterials.empty")
    }

    private func recentMaterialCard(_ item: RecentGeneratedMaterial) -> some View {
        let fileURL = store.previewFileURL(forRelativePath: item.relativeFilePath)
        let isSaving = savingMaterialIds.contains(item.materialId)

        return VStack(alignment: .leading, spacing: 12) {
            // Tappable header -> Preview in Quick Look when file is available
            Button {
                CubbyGeminiTheme.triggerLightImpactHaptic()
                onDismissWithAction(
                    .preview(
                        filePath: item.localFilePath,
                        title: item.title,
                        filename: item.filename
                    )
                )
            } label: {
                HStack(alignment: .top, spacing: 12) {
                    miniA4Thumbnail(isAvailable: item.isFileAvailable)
                        .accessibilityHidden(true)

                    VStack(alignment: .leading, spacing: 4) {
                        Text(item.title)
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(item.isFileAvailable ? .primary : .secondary)
                            .multilineTextAlignment(.leading)

                        HStack(spacing: 5) {
                            Image(systemName: "bubble.left")
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                            Text(item.threadTitle)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                            Text("·")
                                .font(.caption)
                                .foregroundStyle(.tertiary)
                            Text(item.createdAt, style: .relative)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }

                        metadataRow(for: item)
                    }

                    Spacer(minLength: 4)

                    if canPreview && item.isFileAvailable {
                        Image(systemName: "chevron.right")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(.tertiary)
                            .padding(.top, 4)
                    }
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(!canPreview || !item.isFileAvailable)
            .accessibilityLabel("Preview \(item.title)")
            .accessibilityIdentifier("cubby.gemini.recentMaterials.preview.\(item.materialId)")

            if !item.isFileAvailable {
                Label("Preview file unavailable on this iPhone", systemImage: "exclamationmark.triangle")
                    .font(.caption)
                    .foregroundStyle(.orange)
                    .accessibilityIdentifier("cubby.gemini.recentMaterials.unavailable.\(item.materialId)")
            }

            // Action bar (all controls >= 44pt)
            HStack(spacing: 8) {
                if item.isFileAvailable {
                    if canPrint {
                        Button {
                            CubbyGeminiTheme.triggerLightImpactHaptic()
                            onDismissWithAction(
                                .printPdf(filePath: item.localFilePath, title: item.title)
                            )
                        } label: {
                            Label(
                                item.isSavedToVault ? "Reprint" : "Print",
                                systemImage: "printer"
                            )
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(CubbyGeminiTheme.bubbleForeground)
                            .frame(maxWidth: .infinity, minHeight: 44)
                            .padding(.horizontal, 12)
                            .background(
                                CubbyGeminiTheme.bubbleBackground,
                                in: RoundedRectangle(cornerRadius: 12, style: .continuous)
                            )
                        }
                        .buttonStyle(.plain)
                        .accessibilityIdentifier("cubby.gemini.recentMaterials.print.\(item.materialId)")
                    }

                    ShareLink(
                        item: ShareableGeneratedPDF(
                            sourceURL: fileURL,
                            suggestedFilename: item.filename
                        ),
                        preview: SharePreview(item.title)
                    ) {
                        Label("Share", systemImage: "square.and.arrow.up")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(.primary)
                            .frame(maxWidth: canPrint ? nil : .infinity, minHeight: 44)
                            .padding(.horizontal, 14)
                            .background(
                                CubbyGeminiTheme.tertiaryBackground,
                                in: RoundedRectangle(cornerRadius: 12, style: .continuous)
                            )
                    }
                    .accessibilityIdentifier("cubby.gemini.recentMaterials.share.\(item.materialId)")
                } else {
                    Button {
                        CubbyGeminiTheme.triggerLightImpactHaptic()
                        onDismissWithAction(.openChat(threadId: item.threadId))
                    } label: {
                        Label("Open Chat", systemImage: "bubble.left.and.bubble.right")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(.primary)
                            .frame(maxWidth: .infinity, minHeight: 44)
                            .padding(.horizontal, 12)
                            .background(
                                CubbyGeminiTheme.tertiaryBackground,
                                in: RoundedRectangle(cornerRadius: 12, style: .continuous)
                            )
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("cubby.gemini.recentMaterials.openChat.\(item.materialId)")
                }

                overflowMenu(for: item, isSaving: isSaving)
            }

            if item.isFileAvailable,
               !item.isSavedToVault,
               let suggested = suggestedAssetsByMaterialId[item.materialId]
            {
                let isInspecting = inspectingMaterialIds.contains(item.materialId)
                SuggestedAssetReplaceChip(
                    assetTitle: suggested.title,
                    isLoading: isInspecting,
                    isDisabled: isSaving || isInspecting,
                    accessibilityIdentifier: "cubby.gemini.recentMaterials.quickReplace.\(item.materialId)"
                ) {
                    openDirectReplacement(for: item, targetAsset: suggested)
                }
            }

            if isSaving {
                HStack(spacing: 6) {
                    ProgressView()
                        .controlSize(.small)
                    Text("Saving to Vault…")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }

            if let feedback = feedbackByMaterialId[item.materialId] {
                Label(feedback, systemImage: "checkmark.circle.fill")
                    .font(.caption)
                    .foregroundStyle(CubbyGeminiTheme.accent)
            }

            if let errorMessage = errorByMaterialId[item.materialId] {
                Label(errorMessage, systemImage: "exclamationmark.triangle.fill")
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
        .accessibilityIdentifier("cubby.gemini.recentMaterials.row.\(item.materialId)")
    }

    private func metadataRow(for item: RecentGeneratedMaterial) -> some View {
        HStack(spacing: 6) {
            Text(fileMetadataLabel(for: item))
                .font(.caption)
                .foregroundStyle(.secondary)
                .lineLimit(1)

            if item.isSavedToVault {
                Label("Saved", systemImage: "checkmark.circle.fill")
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(CubbyGeminiTheme.accent)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(CubbyGeminiTheme.accent.opacity(0.12), in: Capsule())
                    .accessibilityIdentifier("cubby.gemini.recentMaterials.savedBadge.\(item.materialId)")
            } else {
                Text("Temporary")
                    .font(.caption2.weight(.medium))
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(CubbyGeminiTheme.tertiaryBackground, in: Capsule())
                    .accessibilityIdentifier("cubby.gemini.recentMaterials.tempBadge.\(item.materialId)")
            }
        }
    }

    private func fileMetadataLabel(for item: RecentGeneratedMaterial) -> String {
        var parts: [String] = ["A4 PDF"]
        if let pageCount = item.pageCount {
            parts.append(pageCount == 1 ? "1 page" : "\(pageCount) pages")
        }
        if item.versionCount > 1 {
            parts.append("V\(item.versionNumber) of \(item.versionCount)")
        }
        return parts.joined(separator: " · ")
    }

    private func overflowMenu(for item: RecentGeneratedMaterial, isSaving: Bool) -> some View {
        Menu {
            if !item.isSavedToVault && item.isFileAvailable {
                Button {
                    saveMaterialToVault(item)
                } label: {
                    Label("Save to Vault", systemImage: "square.and.arrow.down")
                }
                .disabled(isSaving)
                .accessibilityIdentifier("cubby.gemini.recentMaterials.save.\(item.materialId)")
            }

            if item.isFileAvailable {
                Button {
                    errorByMaterialId[item.materialId] = nil
                    feedbackByMaterialId[item.materialId] = nil
                    replacePickerTarget = item
                } label: {
                    Label("Update existing Asset…", systemImage: "arrow.triangle.2.circlepath")
                }
                .disabled(isSaving)
                .accessibilityIdentifier("cubby.gemini.recentMaterials.updateExisting.\(item.materialId)")
            }

            Button {
                onDismissWithAction(.openChat(threadId: item.threadId))
            } label: {
                Label("Open Chat", systemImage: "bubble.left.and.bubble.right")
            }
            .accessibilityIdentifier("cubby.gemini.recentMaterials.menuOpenChat.\(item.materialId)")

            Divider()

            Button(role: .destructive) {
                pendingDeleteMaterial = item
            } label: {
                Label(
                    item.isSavedToVault ? "Delete Local Preview" : "Delete Preview",
                    systemImage: "trash"
                )
            }
            .accessibilityIdentifier("cubby.gemini.recentMaterials.delete.\(item.materialId)")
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
        .accessibilityLabel("More actions for \(item.title)")
        .accessibilityIdentifier("cubby.gemini.recentMaterials.more.\(item.materialId)")
    }

    private func miniA4Thumbnail(isAvailable: Bool) -> some View {
        VStack(alignment: .leading, spacing: 3) {
            RoundedRectangle(cornerRadius: 1.5)
                .fill(isAvailable ? CubbyGeminiTheme.accent : Color.secondary.opacity(0.4))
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
        .opacity(isAvailable ? 1.0 : 0.6)
        .background(Color.white, in: RoundedRectangle(cornerRadius: 6, style: .continuous))
        .overlay(
            RoundedRectangle(cornerRadius: 6, style: .continuous)
                .stroke(Color.secondary.opacity(0.22), lineWidth: 1)
        )
    }

    private func saveMaterialToVault(_ item: RecentGeneratedMaterial) {
        savingMaterialIds.insert(item.materialId)
        errorByMaterialId[item.materialId] = nil
        feedbackByMaterialId[item.materialId] = nil
        Task {
            defer { savingMaterialIds.remove(item.materialId) }
            do {
                let asset = try await store.savePreviewToVault(materialId: item.materialId)
                CubbyGeminiTheme.triggerSuccessHaptic()
                feedbackByMaterialId[item.materialId] = "Saved \"\(asset.title)\" to Vault"
            } catch {
                errorByMaterialId[item.materialId] = error.localizedDescription
            }
        }
    }

    private func deletePreviewMaterial(_ item: RecentGeneratedMaterial) {
        errorByMaterialId[item.materialId] = nil
        feedbackByMaterialId[item.materialId] = nil
        Task {
            do {
                try await store.deletePreviewMaterial(materialId: item.materialId)
                CubbyGeminiTheme.triggerLightImpactHaptic()
            } catch {
                errorByMaterialId[item.materialId] = error.localizedDescription
            }
        }
    }

    private func refreshSuggestedTargets() async {
        var resolved: [String: MobileAssetSummary] = [:]
        for item in store.recentMaterials where item.isFileAvailable && !item.isSavedToVault {
            if let targetId = item.suggestedTargetAssetId,
               let asset = await store.resolveSuggestedTargetAsset(
                   for: item.materialId,
                   explicitSuggestedId: targetId
               )
            {
                resolved[item.materialId] = asset
            }
        }
        suggestedAssetsByMaterialId = resolved
    }

    private func openDirectReplacement(
        for item: RecentGeneratedMaterial,
        targetAsset: MobileAssetSummary
    ) {
        guard !inspectingMaterialIds.contains(item.materialId) else { return }
        inspectingMaterialIds.insert(item.materialId)
        errorByMaterialId[item.materialId] = nil
        feedbackByMaterialId[item.materialId] = nil
        Task {
            defer { inspectingMaterialIds.remove(item.materialId) }
            do {
                let preflight = try await store.inspectPreviewReplacement(
                    materialId: item.materialId,
                    targetAssetId: targetAsset.id
                )
                directReplaceTarget = DirectReplaceSheetTarget(
                    materialId: item.materialId,
                    contextLessonId: item.sourceLessonId,
                    preflight: preflight
                )
            } catch {
                errorByMaterialId[item.materialId] = error.localizedDescription
            }
        }
    }
}
