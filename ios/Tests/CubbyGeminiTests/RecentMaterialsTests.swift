import CubbyClient
import Foundation
import Testing
@testable import CubbyGemini

@Suite("Recent Generated Materials")
struct RecentMaterialsTests {
    @Test("Queries materials across multiple chats newest first and preserves order when older material is updated")
    @MainActor
    func queriesAcrossChatsNewestFirst() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-recent-order")
        defer { workspace.cleanup() }
        try await workspace.chatDatabase.initialize()

        let previewStorage = TemporaryPreviewStorage(chatDatabaseURL: workspace.chatDatabase.databaseURL)
        let pdfData = makeTestA4PDF(marker: "recent-order")

        let threadA = try await workspace.chatDatabase.createThread(id: "thread-a", title: "Phonics Warm-up")
        let threadB = try await workspace.chatDatabase.createThread(id: "thread-b", title: "Numeracy Stations")

        let olderDate = Date(timeIntervalSince1970: 1_700_000_000)
        let middleDate = Date(timeIntervalSince1970: 1_700_003_600)
        let newestDate = Date(timeIntervalSince1970: 1_700_007_200)

        let writtenOld = try await previewStorage.writePreviewPDF(
            data: pdfData,
            threadId: threadA.id,
            materialId: "mat-old",
            versionNumber: 1,
            filename: "old.pdf"
        )
        let writtenMid = try await previewStorage.writePreviewPDF(
            data: pdfData,
            threadId: threadB.id,
            materialId: "mat-mid",
            versionNumber: 1,
            filename: "mid.pdf"
        )
        let writtenNew = try await previewStorage.writePreviewPDF(
            data: pdfData,
            threadId: threadA.id,
            materialId: "mat-new",
            versionNumber: 2,
            filename: "new-v2.pdf"
        )

        var oldMaterial = TemporaryPreviewMaterial(
            id: "mat-old",
            threadId: threadA.id,
            messageId: "msg-1",
            versions: [
                TemporaryPreviewVersion(
                    id: "v-old-1",
                    materialId: "mat-old",
                    versionNumber: 1,
                    title: "Old Sound Cards",
                    filename: "old.pdf",
                    relativeFilePath: writtenOld.relativePath,
                    localFilePath: writtenOld.fileURL.path,
                    byteCount: pdfData.count,
                    instructions: "Create sound cards",
                    generationMode: .directPDF,
                    createdAt: olderDate
                )
            ]
        )
        let midMaterial = TemporaryPreviewMaterial(
            id: "mat-mid",
            threadId: threadB.id,
            messageId: "msg-2",
            versions: [
                TemporaryPreviewVersion(
                    id: "v-mid-1",
                    materialId: "mat-mid",
                    versionNumber: 1,
                    title: "Counting Mat",
                    filename: "mid.pdf",
                    relativeFilePath: writtenMid.relativePath,
                    localFilePath: writtenMid.fileURL.path,
                    byteCount: pdfData.count,
                    instructions: "Create counting mat",
                    generationMode: .htmlRender,
                    savedAssetId: "asset-existing-1",
                    createdAt: middleDate
                )
            ]
        )
        let newMaterial = TemporaryPreviewMaterial(
            id: "mat-new",
            threadId: threadA.id,
            messageId: "msg-3",
            versions: [
                TemporaryPreviewVersion(
                    id: "v-new-1",
                    materialId: "mat-new",
                    versionNumber: 1,
                    title: "Letter Hunt V1",
                    filename: "new-v1.pdf",
                    relativeFilePath: writtenNew.relativePath,
                    localFilePath: writtenNew.fileURL.path,
                    byteCount: pdfData.count,
                    instructions: "Create letter hunt",
                    generationMode: .directPDF,
                    createdAt: middleDate
                ),
                TemporaryPreviewVersion(
                    id: "v-new-2",
                    materialId: "mat-new",
                    versionNumber: 2,
                    refinedFromVersionNumber: 1,
                    title: "Letter Hunt V2",
                    filename: "new-v2.pdf",
                    relativeFilePath: writtenNew.relativePath,
                    localFilePath: writtenNew.fileURL.path,
                    byteCount: pdfData.count,
                    instructions: "Bigger fonts",
                    generationMode: .directPDF,
                    createdAt: newestDate
                ),
            ],
            displayedVersionIndex: 1
        )

        // Insert out of chronological order.
        try await workspace.chatDatabase.upsertPreviewMaterial(newMaterial)
        try await workspace.chatDatabase.upsertPreviewMaterial(midMaterial)
        try await workspace.chatDatabase.upsertPreviewMaterial(oldMaterial)

        let recent = try await workspace.chatDatabase.loadRecentPreviewMaterials()
        #expect(recent.map(\.materialId) == ["mat-new", "mat-mid", "mat-old"])

        // Verify metadata for multi-version unsaved material.
        let first = recent[0]
        #expect(first.title == "Letter Hunt V2")
        #expect(first.threadTitle == "Phonics Warm-up")
        #expect(first.versionNumber == 2)
        #expect(first.versionCount == 2)
        #expect(first.savedAssetId == nil)
        #expect(!first.isSavedToVault)
        #expect(first.isFileAvailable)
        #expect(first.pageCount == 1)

        // Verify metadata for saved material.
        let second = recent[1]
        #expect(second.title == "Counting Mat")
        #expect(second.threadTitle == "Numeracy Stations")
        #expect(second.savedAssetId == "asset-existing-1")
        #expect(second.isSavedToVault)
        #expect(second.generationMode == .htmlRender)
        #expect(second.isFileAvailable)
        #expect(second.pageCount == 1)

        // Updating an older material (e.g. saving it to Vault) must not bump it above newer creations.
        oldMaterial.versions[0].savedAssetId = "asset-old-saved"
        try await workspace.chatDatabase.upsertPreviewMaterial(oldMaterial)

        let refreshed = try await workspace.chatDatabase.loadRecentPreviewMaterials()
        #expect(refreshed.map(\.materialId) == ["mat-new", "mat-mid", "mat-old"])
        #expect(refreshed[2].isSavedToVault)
        #expect(refreshed[2].savedAssetId == "asset-old-saved")
    }

    @Test("Handles missing or deleted local preview files gracefully")
    @MainActor
    func handlesMissingLocalFilesGracefully() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-recent-missing")
        defer { workspace.cleanup() }
        try await workspace.chatDatabase.initialize()

        let thread = try await workspace.chatDatabase.createThread(id: "thread-missing", title: "Art Corner")
        let missingMaterial = TemporaryPreviewMaterial(
            id: "mat-missing",
            threadId: thread.id,
            messageId: "msg-missing",
            versions: [
                TemporaryPreviewVersion(
                    id: "v-missing-1",
                    materialId: "mat-missing",
                    versionNumber: 1,
                    title: "Pruned Collage Sheet",
                    filename: "pruned.pdf",
                    relativeFilePath: "thread-missing/mat-missing-v1-pruned.pdf",
                    localFilePath: "/nonexistent/pruned.pdf",
                    byteCount: 1024,
                    instructions: "Create collage sheet",
                    generationMode: .directPDF,
                    createdAt: Date()
                )
            ]
        )
        try await workspace.chatDatabase.upsertPreviewMaterial(missingMaterial)

        let recent = try await workspace.chatDatabase.loadRecentPreviewMaterials()
        #expect(recent.count == 1)
        #expect(recent[0].materialId == "mat-missing")
        #expect(recent[0].threadTitle == "Art Corner")
        #expect(!recent[0].isFileAvailable)
        #expect(recent[0].pageCount == nil)
    }

    @Test("GeminiStore refreshes recent materials on persist, cross-chat save to Vault, and delete")
    @MainActor
    func storeRefreshesOnPersistSaveAndDelete() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-recent-store")
        defer { workspace.cleanup() }
        try await workspace.chatDatabase.initialize()

        let transport = ScriptedGeminiTransport(turns: [])
        let keychain = InMemoryGeminiKeychainStore(initialAPIKey: "test-key")
        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: keychain,
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase
        )

        let thread = try await workspace.chatDatabase.createThread(id: "thread-other", title: "Circle Time")
        let pdfData = makeTestA4PDF(marker: "circle-time-cards")
        let draft = GeneratedPreviewDraft(
            title: "Circle Time Prompts",
            filename: "circle-time-prompts.pdf",
            pdfData: pdfData,
            notesMarkdown: "Use on Monday",
            suggestedTags: [],
            instructions: "Generate prompt cards",
            generationMode: .directPDF
        )

        let persisted = try await store.storeGeneratedPreview(
            draft,
            materialId: "mat-circle",
            threadId: thread.id,
            messageId: "msg-circle",
            sourceLessonId: nil
        )
        #expect(store.recentMaterials.count == 1)
        #expect(store.recentMaterials[0].materialId == persisted.id)
        #expect(store.recentMaterials[0].threadTitle == "Circle Time")
        #expect(!store.recentMaterials[0].isSavedToVault)
        #expect(store.recentMaterials[0].isFileAvailable)

        // Switch away to a brand-new empty chat so the material is NOT in previewsByMaterialId.
        store.startNewThread()
        #expect(store.previewMaterial(id: persisted.id) == nil)

        // Save to Vault from Recent Materials across chats.
        let savedAsset = try await store.savePreviewToVault(materialId: persisted.id)
        #expect(!savedAsset.id.isEmpty)
        #expect(store.recentMaterials.count == 1)
        #expect(store.recentMaterials[0].isSavedToVault)
        #expect(store.recentMaterials[0].savedAssetId == savedAsset.id)

        let previewFileURL = store.previewFileURL(forRelativePath: store.recentMaterials[0].relativeFilePath)
        #expect(FileManager.default.fileExists(atPath: previewFileURL.path))

        // Delete preview material -> removes local preview record & file while keeping Vault Asset intact.
        try await store.deletePreviewMaterial(materialId: persisted.id)
        #expect(store.recentMaterials.isEmpty)
        #expect(!FileManager.default.fileExists(atPath: previewFileURL.path))

        let assetDetail = try await workspace.client.assetDetail(assetId: savedAsset.id)
        #expect(assetDetail.asset.id == savedAsset.id)
        #expect(assetDetail.asset.title == "Circle Time Prompts")
    }

    @Test("Slices to limit newest-first before filesystem & PDF inspection")
    @MainActor
    func slicesToLimitNewestFirst() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-recent-limit")
        defer { workspace.cleanup() }
        try await workspace.chatDatabase.initialize()

        let previewStorage = TemporaryPreviewStorage(chatDatabaseURL: workspace.chatDatabase.databaseURL)
        let pdfData = makeTestA4PDF(marker: "limit-slice")
        let thread = try await workspace.chatDatabase.createThread(id: "thread-limit", title: "Weekly Worksheets")

        for idx in 1 ... 4 {
            let materialId = "mat-\(idx)"
            let written = try await previewStorage.writePreviewPDF(
                data: pdfData,
                threadId: thread.id,
                materialId: materialId,
                versionNumber: 1,
                filename: "sheet-\(idx).pdf"
            )
            let material = TemporaryPreviewMaterial(
                id: materialId,
                threadId: thread.id,
                messageId: "msg-\(idx)",
                versions: [
                    TemporaryPreviewVersion(
                        id: "v-\(idx)",
                        materialId: materialId,
                        versionNumber: 1,
                        title: "Sheet \(idx)",
                        filename: "sheet-\(idx).pdf",
                        relativeFilePath: written.relativePath,
                        localFilePath: written.fileURL.path,
                        byteCount: pdfData.count,
                        instructions: "Make sheet \(idx)",
                        generationMode: .directPDF,
                        createdAt: Date(timeIntervalSince1970: 1_700_000_000 + Double(idx * 600))
                    )
                ]
            )
            try await workspace.chatDatabase.upsertPreviewMaterial(material)
        }

        let topTwo = try await workspace.chatDatabase.loadRecentPreviewMaterials(limit: 2)
        #expect(topTwo.map(\.materialId) == ["mat-4", "mat-3"])
        #expect(topTwo.allSatisfy { $0.isFileAvailable && $0.pageCount == 1 })

        let zero = try await workspace.chatDatabase.loadRecentPreviewMaterials(limit: 0)
        #expect(zero.isEmpty)
    }

    @Test("Switching preview versions and regenerating refreshes store.recentMaterials immediately")
    @MainActor
    func versionSwitchAndRegenerateRefreshRecentMaterials() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-recent-version-switch")
        defer { workspace.cleanup() }
        try await workspace.chatDatabase.initialize()

        let transport = ScriptedGeminiTransport(turns: [])
        let keychain = InMemoryGeminiKeychainStore(initialAPIKey: "test-key")
        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: keychain,
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase
        )

        let thread = try await workspace.chatDatabase.createThread(id: "thread-v", title: "Phonics")
        await store.selectThread(thread.id)

        let v1Draft = GeneratedPreviewDraft(
            title: "Sound Chart",
            filename: "sound-chart.pdf",
            pdfData: makeTestA4PDF(marker: "v1"),
            notesMarkdown: "",
            suggestedTags: [],
            instructions: "<html><body><h1>V1</h1></body></html>",
            generationMode: .htmlRender
        )
        let mat = try await store.storeGeneratedPreview(
            v1Draft,
            materialId: "mat-v",
            threadId: thread.id,
            messageId: "msg-v",
            sourceLessonId: nil
        )
        #expect(store.recentMaterials.count == 1)
        #expect(store.recentMaterials[0].versionNumber == 1)
        #expect(store.recentMaterials[0].versionCount == 1)

        // Regenerate via PlanningChatTurnEngine.runPreviewVersion -> creates V2 and refreshes recentMaterials.
        await store.regeneratePreview(materialId: mat.id)
        #expect(store.recentMaterials.count == 1)
        #expect(store.recentMaterials[0].versionNumber == 2)
        #expect(store.recentMaterials[0].versionCount == 2)

        // Switch back to V1 -> refreshes recentMaterials to reflect displayed V1.
        await store.showPreviousVersion(materialId: mat.id)
        #expect(store.recentMaterials.count == 1)
        #expect(store.recentMaterials[0].versionNumber == 1)
        #expect(store.recentMaterials[0].versionCount == 2)

        // Switch forward to V2 -> refreshes recentMaterials to reflect displayed V2.
        await store.showNextVersion(materialId: mat.id)
        #expect(store.recentMaterials.count == 1)
        #expect(store.recentMaterials[0].versionNumber == 2)
        #expect(store.recentMaterials[0].versionCount == 2)
    }

    @Test("Loads cached recent materials even when no Gemini API key is configured and stages clean share filename")
    @MainActor
    func loadsCachedMaterialsWithoutAPIKeyAndStagesCleanFilename() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-recent-no-key")
        defer { workspace.cleanup() }
        try await workspace.chatDatabase.initialize()

        let previewStorage = TemporaryPreviewStorage(chatDatabaseURL: workspace.chatDatabase.databaseURL)
        let pdfData = makeTestA4PDF(marker: "offline-cached")
        let thread = try await workspace.chatDatabase.createThread(id: "thread-offline", title: "Shapes")
        let written = try await previewStorage.writePreviewPDF(
            data: pdfData,
            threadId: thread.id,
            materialId: "mat-offline",
            versionNumber: 1,
            filename: "Ch. 2 Shapes.pdf"
        )
        let material = TemporaryPreviewMaterial(
            id: "mat-offline",
            threadId: thread.id,
            messageId: "msg-offline",
            versions: [
                TemporaryPreviewVersion(
                    id: "v-offline-1",
                    materialId: "mat-offline",
                    versionNumber: 1,
                    title: "Ch. 2 Shapes",
                    filename: "Ch. 2 Shapes.pdf",
                    relativeFilePath: written.relativePath,
                    localFilePath: written.fileURL.path,
                    byteCount: pdfData.count,
                    instructions: "Shape cards",
                    generationMode: .directPDF
                )
            ]
        )
        try await workspace.chatDatabase.upsertPreviewMaterial(material)

        // Empty keychain (no API key configured).
        let store = GeminiStore(
            client: workspace.client,
            transport: ScriptedGeminiTransport(turns: []),
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: nil),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase
        )
        await store.load()
        #expect(!store.hasConfiguredAPIKey)
        #expect(store.recentMaterials.count == 1)
        #expect(store.recentMaterials[0].materialId == "mat-offline")

        // Verify ShareableGeneratedPDF stages a clean filename without `<materialId>-v1-`.
        let stagingRoot = workspace.chatDatabase.databaseURL
            .deletingLastPathComponent()
            .appendingPathComponent("TestShareStaging", isDirectory: true)
        let stagedURL = try ShareableGeneratedPDF.stageCleanCopy(
            sourceURL: written.fileURL,
            suggestedFilename: store.recentMaterials[0].filename,
            stagingRootURL: stagingRoot
        )
        #expect(stagedURL.lastPathComponent == "Ch. 2 Shapes.pdf")
        #expect(!stagedURL.lastPathComponent.contains("mat-offline-v1"))
        #expect(try Data(contentsOf: stagedURL) == pdfData)
        #expect(ShareableGeneratedPDF.cleanFilename("Unit 3.4") == "Unit 3.4.pdf")
    }
}
