import CubbyClient
import Foundation
import os

extension GeminiStore {
    // MARK: - Temporary Previews & Version History (`ADR-0018`)

    func installLoadedPreviews(_ loaded: [TemporaryPreviewMaterial]) {
        var map: [String: TemporaryPreviewMaterial] = [:]
        for var material in loaded {
            material.versions = material.versions.map { version in
                var updated = version
                updated.localFilePath = previewStorage.fileURL(forRelativePath: version.relativeFilePath).path
                return updated
            }
            map[material.id] = material
        }
        previewsByMaterialId = map
    }

    func storeGeneratedPreview(
        _ draft: GeneratedPreviewDraft,
        threadId: String,
        messageId: String,
        sourceLessonId: String?
    ) async throws -> TemporaryPreviewMaterial {
        let materialId = UUID().uuidString
        let written = try await previewStorage.writePreviewPDF(
            data: draft.pdfData,
            threadId: threadId,
            materialId: materialId,
            versionNumber: 1,
            filename: draft.filename
        )
        let version = TemporaryPreviewVersion(
            materialId: materialId,
            versionNumber: 1,
            refinedFromVersionNumber: nil,
            title: draft.title,
            filename: draft.filename,
            relativeFilePath: written.relativePath,
            localFilePath: written.fileURL.path,
            byteCount: draft.pdfData.count,
            instructions: draft.instructions,
            generationMode: draft.generationMode,
            suggestedTags: draft.suggestedTags,
            notesMarkdown: draft.notesMarkdown,
            savedAssetId: draft.savedAssetId,
            attachedLessonIds: draft.attachedLessonId.map { [$0] } ?? []
        )
        let material = TemporaryPreviewMaterial(
            id: materialId,
            threadId: threadId,
            messageId: messageId,
            sourceLessonId: sourceLessonId ?? draft.attachedLessonId,
            versions: [version],
            displayedVersionIndex: 0
        )
        try await chatDatabase.upsertPreviewMaterial(material)
        previewsByMaterialId[material.id] = material
        return material
    }

    public func previewMaterial(id: String) -> TemporaryPreviewMaterial? {
        previewsByMaterialId[id]
    }

    public func previewFileURL(for version: TemporaryPreviewVersion) -> URL {
        previewStorage.fileURL(forRelativePath: version.relativeFilePath)
    }

    public func previewPDFData(for version: TemporaryPreviewVersion) async throws -> Data {
        try await previewStorage.readPreviewPDF(relativePath: version.relativeFilePath)
    }

    public func showPreviousVersion(materialId: String) async {
        guard var material = previewsByMaterialId[materialId], material.canGoPrevious else {
            return
        }
        material.displayedVersionIndex -= 1
        previewsByMaterialId[materialId] = material
        try? await chatDatabase.upsertPreviewMaterial(material)
    }

    public func showNextVersion(materialId: String) async {
        guard var material = previewsByMaterialId[materialId], material.canGoNext else {
            return
        }
        material.displayedVersionIndex += 1
        previewsByMaterialId[materialId] = material
        try? await chatDatabase.upsertPreviewMaterial(material)
    }

    /// Repeats the displayed version's instructions and appends a new chronological version
    /// (`Version Y+1 of Y+1`) without creating a Vault Asset.
    public func regeneratePreview(materialId: String) async {
        await appendPreviewVersion(
            materialId: materialId,
            refinementInstructions: nil
        )
    }

    /// Builds on the displayed version (e.g. V1 even after V3 exists) and appends a new
    /// chronological version (`V4`, labelled `"Refined from V1"`) while keeping V2 and V3 intact.
    public func refinePreview(materialId: String, instructions: String) async {
        let trimmed = instructions.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        await appendPreviewVersion(
            materialId: materialId,
            refinementInstructions: trimmed
        )
    }

    private func appendPreviewVersion(
        materialId: String,
        refinementInstructions: String?
    ) async {
        guard !isOffline, !isBusy, !isAwaitingConfirmation, !modelUnavailable else { return }
        guard let initialMaterial = previewsByMaterialId[materialId],
            let baseVersion = initialMaterial.displayedVersion
        else {
            return
        }

        refreshAPIKeyStatus()
        guard let apiKey = (try? keychain.readGeminiAPIKey())?
            .trimmingCharacters(in: .whitespacesAndNewlines),
            !apiKey.isEmpty
        else {
            hasConfiguredAPIKey = false
            return
        }

        let requestId = UUID().uuidString
        activeRequestId = requestId
        let generation = advanceTurnGeneration()

        let task = Task { @MainActor in
            defer {
                if self.isCurrentTurn(generation) {
                    self.activeTask = nil
                }
            }

            let nextNumber = (initialMaterial.versions.map(\.versionNumber).max() ?? initialMaterial.versions.count) + 1
            let refinedFrom = refinementInstructions != nil ? baseVersion.versionNumber : nil

            let effectiveInstructions: String
            let effectiveMode: PreviewGenerationMode
            if let refinementInstructions {
                if baseVersion.generationMode == .htmlRender {
                    effectiveInstructions = """
                        Refine the previous HTML A4 document (Version \(baseVersion.versionNumber)) as a clean A4 PDF.
                        Original HTML source:
                        \(baseVersion.instructions)

                        Requested changes:
                        \(refinementInstructions)
                        """
                    effectiveMode = .directPDF
                } else {
                    effectiveInstructions = """
                        \(baseVersion.instructions)

                        Refinement based on Version \(baseVersion.versionNumber):
                        \(refinementInstructions)
                        """
                    effectiveMode = .directPDF
                }
            } else {
                effectiveInstructions = baseVersion.instructions
                effectiveMode = baseVersion.generationMode
            }

            let label = refinementInstructions == nil
                ? "Regenerating \(baseVersion.title)"
                : "Refining \(baseVersion.title)"
            self.turnState = .executingTool(
                ToolActivitySummary(
                    toolName: effectiveMode == .directPDF
                        ? GeminiMCPHost.generatePDFToolName
                        : GeminiMCPHost.renderHTMLToPDFAssetToolName,
                    displayLabel: label,
                    durationMilliseconds: 0,
                    succeeded: true
                )
            )

            do {
                try Task.checkCancellation()
                let pdfData: Data
                switch effectiveMode {
                case .directPDF:
                    let guidance = self.turnGuidance.isEmpty ? self.guidanceForCurrentThread() : self.turnGuidance
                    let brief = "\(baseVersion.title)\n\(effectiveInstructions)\n\n\(guidance)"
                    pdfData = try await self.transport.generatePDF(
                        apiKey: apiKey,
                        model: self.modelName,
                        brief: brief
                    )
                    try await GeminiPDF.validate(pdfData)
                case .htmlRender:
                    pdfData = try await self.pdfRenderer.renderHTMLToA4PDF(
                        html: effectiveInstructions,
                        baseURL: nil
                    )
                }

                try Task.checkCancellation()
                guard self.isCurrentTurn(generation) else { return }

                let written = try await self.previewStorage.writePreviewPDF(
                    data: pdfData,
                    threadId: initialMaterial.threadId,
                    materialId: initialMaterial.id,
                    versionNumber: nextNumber,
                    filename: baseVersion.filename
                )
                guard self.isCurrentTurn(generation) else { return }

                let newVersion = TemporaryPreviewVersion(
                    materialId: initialMaterial.id,
                    versionNumber: nextNumber,
                    refinedFromVersionNumber: refinedFrom,
                    title: baseVersion.title,
                    filename: baseVersion.filename,
                    relativeFilePath: written.relativePath,
                    localFilePath: written.fileURL.path,
                    byteCount: pdfData.count,
                    instructions: effectiveInstructions,
                    generationMode: effectiveMode,
                    suggestedTags: baseVersion.suggestedTags,
                    notesMarkdown: baseVersion.notesMarkdown,
                    savedAssetId: nil,
                    attachedLessonIds: []
                )

                var updatedMaterial = self.previewsByMaterialId[materialId] ?? initialMaterial
                updatedMaterial.versions.append(newVersion)
                updatedMaterial.displayedVersionIndex = updatedMaterial.versions.count - 1
                try await self.chatDatabase.upsertPreviewMaterial(updatedMaterial)
                guard self.isCurrentTurn(generation) else { return }

                self.previewsByMaterialId[updatedMaterial.id] = updatedMaterial
                self.activeTurnCreatedPreviewTitle = newVersion.title
                self.activeTurnCreatedPreviewMaterialId = updatedMaterial.id
                self.turnState = .idle
                self.emitCompletionBannerIfHidden(
                    threadId: updatedMaterial.threadId,
                    requestId: requestId
                )
                self.activeRequestId = nil
            } catch is CancellationError {
                if self.isCurrentTurn(generation) {
                    self.turnState = .idle
                    self.activeRequestId = nil
                }
            } catch GeminiTransportError.cancelled {
                if self.isCurrentTurn(generation) {
                    self.turnState = .idle
                    self.activeRequestId = nil
                }
            } catch PdfRendererError.cancelled {
                if self.isCurrentTurn(generation) {
                    self.turnState = .idle
                    self.activeRequestId = nil
                }
            } catch {
                guard self.isCurrentTurn(generation) else { return }
                CubbyLog.gemini.error(
                    "Failed generating new preview version: \(error.localizedDescription, privacy: .public)"
                )
                self.turnState = .failed(
                    GeminiFailure(
                        message: "Could not create a new version: \(error.localizedDescription)",
                        isOffline: false,
                        isRetryable: false,
                        isUnauthorized: false
                    )
                )
                self.activeRequestId = nil
            }
        }

        activeTask = task
        await task.value
    }

    private func guidanceForCurrentThread() -> String {
        let shared = guidance(for: nil)
        let profile = guidance(for: audience)
        return "\(shared)\n\n\(profile)"
    }

    // MARK: - Explicit Save to Vault & Attach to Lesson

    /// Saves the currently displayed preview version as a new Vault Asset.
    ///
    /// - Reuses an already-saved Asset if this exact version was previously saved (no duplicate).
    /// - Resolves suggested Tags against existing Vault Tags unless `allowNewTags == true`.
    /// - On failure, leaves the preview intact for retry.
    @discardableResult
    public func savePreviewToVault(
        materialId: String,
        allowNewTags: Bool = false
    ) async throws -> MobileAssetSummary {
        guard var material = previewsByMaterialId[materialId] else {
            throw GeminiPreviewError.materialNotFound
        }
        guard let index = displayedVersionIndex(in: material) else {
            throw GeminiPreviewError.versionNotFound
        }
        let version = material.versions[index]

        if let existingAssetId = version.savedAssetId {
            let detail = try await client.assetDetail(assetId: existingAssetId)
            return detail.asset
        }

        let pdfData = try await previewStorage.readPreviewPDF(relativePath: version.relativeFilePath)
        let resolvedTags = await GeminiMCPHost.resolveTagNames(
            version.suggestedTags,
            client: client,
            allowNewTags: allowNewTags
        )

        let input = SaveGeneratedPdfAssetInput(
            filename: version.filename,
            pdfBytes: pdfData,
            title: version.title,
            notesMarkdown: version.notesMarkdown,
            themeIds: [],
            tagNames: resolvedTags,
            lessonId: nil,
            groupId: nil,
            allowNewTags: allowNewTags
        )

        let saved: MobileAssetSummary
        do {
            saved = try await client.saveGeneratedPdfAsset(input)
        } catch {
            // Preserve preview intact for retry on failure.
            throw GeminiPreviewError.saveFailed(error.localizedDescription)
        }

        material.versions[index].savedAssetId = saved.id
        previewsByMaterialId[materialId] = material
        try? await chatDatabase.upsertPreviewMaterial(material)
        onVaultDidMutate?()
        return saved
    }

    /// Attaches the currently displayed preview version to `lessonId` (or the chat's source Lesson).
    ///
    /// - Throws `GeminiPreviewError.lessonDestinationRequired` BEFORE writing if neither `lessonId`
    ///   nor `material.sourceLessonId` is present (caller should present a Lesson picker).
    /// - Reuses the already-saved Asset for the same version without creating a duplicate,
    ///   inheriting the Lesson's Themes while preserving existing metadata.
    /// - Saving/attaching a different version creates a separate new Asset.
    @discardableResult
    public func attachPreviewToLesson(
        materialId: String,
        lessonId: String? = nil,
        allowNewTags: Bool = false
    ) async throws -> MobileAssetSummary {
        guard var material = previewsByMaterialId[materialId] else {
            throw GeminiPreviewError.materialNotFound
        }
        guard let index = displayedVersionIndex(in: material) else {
            throw GeminiPreviewError.versionNotFound
        }

        let targetLessonId = lessonId?.trimmingCharacters(in: .whitespacesAndNewlines).nilIfEmpty
            ?? material.sourceLessonId?.trimmingCharacters(in: .whitespacesAndNewlines).nilIfEmpty
        guard let targetLessonId else {
            throw GeminiPreviewError.lessonDestinationRequired
        }

        let version = material.versions[index]

        if let existingAssetId = version.savedAssetId {
            // Reuse already-saved Asset without creating a duplicate, inheriting Lesson Themes
            // and preserving existing title/notes/Tags/print defaults.
            let linked = try await linkExistingAssetToLesson(
                assetId: existingAssetId,
                lessonId: targetLessonId
            )
            if !material.versions[index].attachedLessonIds.contains(targetLessonId) {
                material.versions[index].attachedLessonIds.append(targetLessonId)
            }
            previewsByMaterialId[materialId] = material
            try? await chatDatabase.upsertPreviewMaterial(material)
            onVaultDidMutate?()
            return linked
        }

        let pdfData = try await previewStorage.readPreviewPDF(relativePath: version.relativeFilePath)
        let resolvedTags = await GeminiMCPHost.resolveTagNames(
            version.suggestedTags,
            client: client,
            allowNewTags: allowNewTags
        )

        var inheritedThemeIds: [String] = []
        if let lessonDetail = try? await client.lessonDetail(lessonId: targetLessonId) {
            inheritedThemeIds = lessonDetail.themes.map(\.id)
        }

        let input = SaveGeneratedPdfAssetInput(
            filename: version.filename,
            pdfBytes: pdfData,
            title: version.title,
            notesMarkdown: version.notesMarkdown,
            themeIds: inheritedThemeIds,
            tagNames: resolvedTags,
            lessonId: targetLessonId,
            groupId: nil,
            allowNewTags: allowNewTags
        )

        let saved: MobileAssetSummary
        do {
            saved = try await client.saveGeneratedPdfAsset(input)
        } catch {
            throw GeminiPreviewError.saveFailed(error.localizedDescription)
        }

        material.versions[index].savedAssetId = saved.id
        if !material.versions[index].attachedLessonIds.contains(targetLessonId) {
            material.versions[index].attachedLessonIds.append(targetLessonId)
        }
        previewsByMaterialId[materialId] = material
        try? await chatDatabase.upsertPreviewMaterial(material)
        onVaultDidMutate?()
        return saved
    }

    public func listLessonsForPicker() async throws -> [MobileLessonSummary] {
        try await client.library().lessons
    }

    private func displayedVersionIndex(in material: TemporaryPreviewMaterial) -> Int? {
        if material.versions.indices.contains(material.displayedVersionIndex) {
            return material.displayedVersionIndex
        }
        return material.versions.indices.last
    }

    /// Links an already-saved Asset to `lessonId` without duplicating it, unioning the Lesson's
    /// Themes onto ungrouped Assets while preserving existing metadata.
    private func linkExistingAssetToLesson(
        assetId: String,
        lessonId: String
    ) async throws -> MobileAssetSummary {
        let lessonDetail = try await client.lessonDetail(lessonId: lessonId)
        let assetDetail = try await client.assetDetail(assetId: assetId)

        let linkArgs: [String: Any] = [
            "lesson_id": lessonId,
            "link_asset_ids": [assetId],
        ]
        let linkData = try JSONSerialization.data(withJSONObject: linkArgs, options: [.sortedKeys])
        let linkRaw = try await client.mcpCallToolJSON(
            name: "update_lesson",
            argumentsJSON: String(decoding: linkData, as: UTF8.self)
        )
        if let data = linkRaw.data(using: .utf8),
            let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
            (root["isError"] as? Bool) == true
        {
            throw GeminiPreviewError.saveFailed("Failed to attach saved Asset to Lesson.")
        }

        if assetDetail.asset.groupId == nil && !lessonDetail.themes.isEmpty {
            var themeIds = assetDetail.asset.themeIds
            var didAddTheme = false
            for theme in lessonDetail.themes where !themeIds.contains(theme.id) {
                themeIds.append(theme.id)
                didAddTheme = true
            }
            if didAddTheme {
                let themeArgs: [String: Any] = [
                    "asset_id": assetId,
                    "theme_ids": themeIds,
                ]
                let themeData = try JSONSerialization.data(withJSONObject: themeArgs, options: [.sortedKeys])
                _ = try await client.mcpCallToolJSON(
                    name: "update_asset",
                    argumentsJSON: String(decoding: themeData, as: UTF8.self)
                )
            }
        }

        return try await client.assetDetail(assetId: assetId).asset
    }
}

private extension String {
    var nilIfEmpty: String? {
        isEmpty ? nil : self
    }
}
