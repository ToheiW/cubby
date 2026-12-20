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
        materialId: String,
        threadId: String,
        messageId: String,
        sourceLessonId: String?
    ) async throws -> TemporaryPreviewMaterial {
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
        await refreshRecentMaterials()
        return material
    }

    /// Refreshes the cross-chat **Recent Materials** list (newest first).
    public func refreshRecentMaterials(limit: Int = 50) async {
        do {
            recentMaterials = try await chatDatabase.loadRecentPreviewMaterials(limit: limit)
        } catch {
            CubbyLog.gemini.error(
                "Failed loading recent generated materials: \(error.localizedDescription, privacy: .public)"
            )
        }
    }

    /// Deletes a local Temporary Preview material and its local PDF files across any chat
    /// without removing any already-saved Vault Asset.
    public func deletePreviewMaterial(materialId: String) async throws {
        do {
            let deleted = try await chatDatabase.deletePreviewMaterial(id: materialId)
            if let deleted {
                let relativePaths = deleted.versions.map(\.relativeFilePath)
                await previewStorage.deletePreviewFiles(relativePaths: relativePaths)
            }
            previewsByMaterialId.removeValue(forKey: materialId)
            recentMaterials.removeAll(where: { $0.materialId == materialId })
        } catch {
            CubbyLog.gemini.error(
                "Failed deleting preview material: \(error.localizedDescription, privacy: .public)"
            )
            throw error
        }
    }

    public func previewFileURL(forRelativePath relativePath: String) -> URL {
        previewStorage.fileURL(forRelativePath: relativePath)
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
        await refreshRecentMaterials()
    }

    public func showNextVersion(materialId: String) async {
        guard var material = previewsByMaterialId[materialId], material.canGoNext else {
            return
        }
        material.displayedVersionIndex += 1
        previewsByMaterialId[materialId] = material
        try? await chatDatabase.upsertPreviewMaterial(material)
        await refreshRecentMaterials()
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

    func appendPreviewVersion(
        materialId: String,
        refinementInstructions: String?,
        recovering: GeminiJob? = nil
    ) async {
        guard !resumePending, !isOffline, !isBusy, !isAwaitingConfirmation, !modelUnavailable else { return }
        guard previewsByMaterialId[materialId]?.displayedVersion != nil else {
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

        await turnEngine.runPreviewVersion(
            materialId: materialId,
            refinementInstructions: refinementInstructions,
            recovering: recovering,
            apiKey: apiKey
        )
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
        guard var material = await loadMaterialForMutation(id: materialId) else {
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
        if previewsByMaterialId[materialId] != nil || activeThreadId == material.threadId {
            previewsByMaterialId[materialId] = material
        }
        try? await chatDatabase.upsertPreviewMaterial(material)
        await refreshRecentMaterials()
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
            await refreshRecentMaterials()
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
        await refreshRecentMaterials()
        onVaultDidMutate?()
        return saved
    }

    public func listLessonsForPicker() async throws -> [MobileLessonSummary] {
        try await client.library().lessons
    }

    private func loadMaterialForMutation(id materialId: String) async -> TemporaryPreviewMaterial? {
        if let cached = previewsByMaterialId[materialId] {
            return cached
        }
        return try? await chatDatabase.loadPreviewMaterial(id: materialId)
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
        do {
            return try await client.linkAssetToLesson(
                assetId: assetId,
                lessonId: lessonId,
                inheritLessonThemes: true
            )
        } catch {
            throw GeminiPreviewError.saveFailed(error.localizedDescription)
        }
    }
}

private extension String {
    var nilIfEmpty: String? {
        isEmpty ? nil : self
    }
}
