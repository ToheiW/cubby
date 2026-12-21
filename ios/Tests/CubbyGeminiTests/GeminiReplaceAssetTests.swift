import CoreGraphics
import CubbyClient
@testable import CubbyGemini
import Foundation
import SQLite3
import Testing

@Suite("Gemini Replace Existing Asset Preview Flow")
struct GeminiReplaceAssetTests {
    private static func makeA4PDF(fillRed: CGFloat) throws -> Data {
        let data = NSMutableData()
        var box = CGRect(x: 0, y: 0, width: 595.28, height: 841.89)
        let consumer = try #require(CGDataConsumer(data: data))
        let context = try #require(CGContext(consumer: consumer, mediaBox: &box, nil))
        context.beginPDFPage(nil)
        context.setFillColor(CGColor(red: fillRed, green: 0.9, blue: 0.85, alpha: 1))
        context.fill(box)
        context.endPDFPage()
        context.closePDF()
        return data as Data
    }

    @Test func `catalog exposes replace_asset_id on PDF and save_generated_file_asset tools`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-replace-catalog")
        defer { workspace.cleanup() }

        let catalog = try await GeminiMCPHost.loadCatalog(client: workspace.client)
        for toolName in ["generate_pdf_asset", "render_html_to_pdf_asset", "save_generated_file_asset"] {
            let descriptor = try #require(catalog.descriptor(for: toolName))
            #expect(descriptor.parametersJSON.contains("replace_asset_id"))
        }

        let instructions = GeminiMCPHost.augmentedSystemInstruction(from: workspace.client)
        #expect(instructions.contains("replace_asset_id"))
    }

    @Test func `replace_asset_id stays preview-first even on explicit save phrasing, persists across reload, and replaces target Asset`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-replace-gemini")
        defer { workspace.cleanup() }

        let originalPdf = try Self.makeA4PDF(fillRed: 0.2)
        let revisedPdf = try Self.makeA4PDF(fillRed: 0.8)

        _ = try await workspace.client.mcpCallToolJSON(
            name: "create_lesson",
            argumentsJSON: #"{"title":"Weather Words","aims_markdown":"Practice rain and sun words."}"#
        )
        let lesson = try #require(try await workspace.client.library().lessons.first(where: { $0.title == "Weather Words" }))

        let targetAsset = try await workspace.client.saveGeneratedPdfAsset(
            SaveGeneratedPdfAssetInput(
                filename: "weather-cards-v1.pdf",
                pdfBytes: originalPdf,
                title: "Weather Flashcards",
                notesMarkdown: "Original notes.",
                themeIds: [],
                tagNames: [],
                lessonId: lesson.id,
                groupId: nil
            )
        )
        _ = try await workspace.client.setAssetAlreadyMade(assetId: targetAsset.id, alreadyMade: true)

        // Add a text-only Asset and another standalone file Asset to verify picker ordering/filtering.
        _ = try await workspace.client.mcpCallToolJSON(
            name: "create_text_asset",
            argumentsJSON: #"{"title":"Weather Song Notes","notes_markdown":"Clap along."}"#
        )
        let unrelatedAsset = try await workspace.client.saveGeneratedPdfAsset(
            SaveGeneratedPdfAssetInput(
                filename: "calendar-poster.pdf",
                pdfBytes: originalPdf,
                title: "Calendar Poster",
                notesMarkdown: "",
                themeIds: [],
                tagNames: [],
                lessonId: nil,
                groupId: nil
            )
        )

        let transport = ScriptedGeminiTransport(turns: [
            .events([
                .functionCall(
                    GeminiFunctionCall(
                        id: "replace-call-1",
                        name: "generate_pdf_asset",
                        argumentsJSON: """
                            {
                              "title": "Weather Flashcards (Updated)",
                              "filename": "weather-cards-v2.pdf",
                              "brief": "Remake the weather flashcards with larger text.",
                              "replace_asset_id": "\(targetAsset.id)",
                              "save_to_vault": true
                            }
                            """
                    )
                ),
                .completed(finishReason: "STOP"),
            ]),
            .events([
                .textDelta("I've created a Temporary Preview — review it and tap Replace to update Weather Flashcards."),
                .completed(finishReason: "STOP"),
            ]),
        ])
        transport.pdfResponse = revisedPdf

        var mutationCount = 0
        var replacedCallbackPaths: (String?, String?)?
        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "test-key"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase,
            onVaultDidMutate: {
                mutationCount += 1
            }
        )
        store.onAssetFileReplaced = { prev, next in
            replacedCallbackPaths = (prev, next)
        }
        await store.load()

        // Explicit save phrasing MUST STILL stay preview-first when replace_asset_id is passed!
        store.draftText = "Remake Weather Flashcards and save directly to the vault"
        await store.sendDraft()

        // Existing Asset must NOT have been overwritten during the tool call!
        let detailBeforeReplace = try await workspace.client.assetDetail(assetId: targetAsset.id)
        #expect(detailBeforeReplace.asset.filename == "weather-cards-v1.pdf")
        #expect(detailBeforeReplace.asset.alreadyMade)
        let origPath = try #require(detailBeforeReplace.asset.localFilePath)
        #expect(try Data(contentsOf: URL(fileURLWithPath: origPath)) == originalPdf)
        #expect(mutationCount == 0)

        let reply = try #require(store.messages.last)
        let materialId = try #require(reply.previewMaterialIds.first)
        let material = try #require(store.previewMaterial(id: materialId))
        let version = try #require(material.displayedVersion)
        #expect(version.savedAssetId == nil)
        #expect(version.suggestedTargetAssetId == targetAsset.id)
        #expect(material.effectiveSuggestedTargetAssetId == targetAsset.id)

        // Verify persistence across a fresh GeminiStore + DB reload (including Recent Materials).
        let reloadedStore = GeminiStore(
            client: workspace.client,
            transport: ScriptedGeminiTransport(turns: []),
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "test-key"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase
        )
        await reloadedStore.load()
        let reloadedMaterial = try #require(reloadedStore.previewMaterial(id: materialId))
        #expect(reloadedMaterial.effectiveSuggestedTargetAssetId == targetAsset.id)
        await reloadedStore.refreshRecentMaterials()
        let recent = try #require(reloadedStore.recentMaterials.first(where: { $0.materialId == materialId }))
        #expect(recent.suggestedTargetAssetId == targetAsset.id)
        #expect(!recent.isSavedToVault)

        // Verify picker data pins suggested Asset first, excludes text-only Assets, and lists all file Assets.
        let pickerData = try await store.listFileBackedAssetsForReplacementPicker(
            lessonId: lesson.id,
            suggestedTargetAssetId: targetAsset.id
        )
        #expect(pickerData.suggestedAsset?.id == targetAsset.id)
        #expect(!pickerData.allFileBackedAssets.contains(where: { $0.kind == .text }))
        #expect(pickerData.allFileBackedAssets.contains(where: { $0.id == unrelatedAsset.id }))

        // Inspect + execute replacement from Temporary Preview.
        let preflight = try await store.inspectPreviewReplacement(
            materialId: materialId,
            targetAssetId: targetAsset.id
        )
        #expect(preflight.assetId == targetAsset.id)
        #expect(preflight.currentFilename == "weather-cards-v1.pdf")
        #expect(preflight.proposed.filename == "weather-cards-v2.pdf")
        #expect(!preflight.isIdenticalToCurrent)
        #expect(preflight.alreadyMade)

        let result = try await store.replaceExistingAssetWithPreview(
            materialId: materialId,
            targetAssetId: targetAsset.id,
            resetPrepProgress: true
        )
        #expect(!result.unchanged)
        #expect(result.asset.id == targetAsset.id)
        #expect(result.asset.filename == "weather-cards-v2.pdf")
        #expect(result.clearedAlreadyMade)
        #expect(!result.asset.alreadyMade)
        #expect(mutationCount == 1)
        #expect(replacedCallbackPaths?.0 == result.previousRelativePath)
        #expect(replacedCallbackPaths?.1 == result.asset.localFilePath)

        // Preview version now records savedAssetId == targetAsset.id and persists across reload.
        let updatedMaterial = try #require(store.previewMaterial(id: materialId))
        #expect(updatedMaterial.displayedVersion?.savedAssetId == targetAsset.id)
        let persisted = try #require(try await workspace.chatDatabase.loadPreviewMaterial(id: materialId))
        #expect(persisted.displayedVersion?.savedAssetId == targetAsset.id)

        let updatedPath = try #require(result.asset.localFilePath)
        #expect(try Data(contentsOf: URL(fileURLWithPath: updatedPath)) == revisedPdf)
    }

    @Test func `effectiveSuggestedTargetAssetId falls back to most recent earlier saved version`() {
        let v1 = TemporaryPreviewVersion(
            materialId: "mat-1",
            versionNumber: 1,
            title: "Worksheet",
            filename: "w-v1.pdf",
            relativeFilePath: "t/m-v1.pdf",
            localFilePath: "/tmp/m-v1.pdf",
            byteCount: 100,
            instructions: "v1",
            generationMode: .directPDF,
            savedAssetId: "asset-earlier"
        )
        let v2 = TemporaryPreviewVersion(
            materialId: "mat-1",
            versionNumber: 2,
            refinedFromVersionNumber: 1,
            title: "Worksheet",
            filename: "w-v2.pdf",
            relativeFilePath: "t/m-v2.pdf",
            localFilePath: "/tmp/m-v2.pdf",
            byteCount: 120,
            instructions: "v2",
            generationMode: .directPDF,
            savedAssetId: nil,
            suggestedTargetAssetId: nil
        )
        let material = TemporaryPreviewMaterial(
            id: "mat-1",
            threadId: "thread-1",
            messageId: "msg-1",
            versions: [v1, v2],
            displayedVersionIndex: 1
        )
        #expect(material.effectiveSuggestedTargetAssetId == "asset-earlier")
    }

    @Test func `save_generated_file_asset with replace_asset_id stays preview-first`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-replace-savegen")
        defer { workspace.cleanup() }

        let pdf = try Self.makeA4PDF(fillRed: 0.4)
        let catalog = try await GeminiMCPHost.loadCatalog(client: workspace.client)
        let descriptor = try #require(catalog.descriptor(for: "save_generated_file_asset"))

        let call = GeminiFunctionCall(
            id: "sgf-1",
            name: "save_generated_file_asset",
            argumentsJSON: """
                {
                  "title": "Revised Sheet",
                  "filename": "revised.pdf",
                  "content_base64": "\(pdf.base64EncodedString())",
                  "replace_asset_id": "asset-123"
                }
                """
        )
        let policy = GeminiToolExecutionPolicy(
            explicitSaveRequested: true,
            explicitAttachRequested: false,
            allowNewTags: false
        )
        let outcome = try await GeminiMCPHost.executeTool(
            call: call,
            descriptor: descriptor,
            client: workspace.client,
            pdfRenderer: StubA4PdfRenderer(),
            policy: policy,
            generatePDF: { _ in pdf }
        )
        #expect(outcome.succeeded)
        #expect(!outcome.didMutateVault)
        #expect(outcome.generatedPreview?.suggestedTargetAssetId == "asset-123")
        #expect(try await workspace.client.library().assets.isEmpty)
    }

    @Test func `legacy gemini_preview_materials table migrates cleanly with suggested_target_asset_id column`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-replace-db-migrate")
        defer { workspace.cleanup() }

        let dbURL = workspace.chatDatabase.databaseURL
        try FileManager.default.createDirectory(
            at: dbURL.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )

        // Create legacy schema without suggested_target_asset_id column.
        var db: OpaquePointer?
        #expect(sqlite3_open_v2(dbURL.path, &db, SQLITE_OPEN_CREATE | SQLITE_OPEN_READWRITE, nil) == SQLITE_OK)
        defer { sqlite3_close_v2(db) }
        let legacySQL = """
            CREATE TABLE gemini_threads (
                id TEXT PRIMARY KEY NOT NULL,
                title TEXT NOT NULL,
                created_at REAL NOT NULL,
                updated_at REAL NOT NULL
            );
            CREATE TABLE gemini_preview_materials (
                id TEXT PRIMARY KEY NOT NULL,
                thread_id TEXT NOT NULL REFERENCES gemini_threads(id) ON DELETE CASCADE,
                message_id TEXT NOT NULL,
                material_json TEXT NOT NULL,
                updated_at REAL NOT NULL
            );
            """
        #expect(sqlite3_exec(db, legacySQL, nil, nil, nil) == SQLITE_OK)
        sqlite3_close_v2(db)
        db = nil

        let thread = try await workspace.chatDatabase.createThread(title: "Legacy Thread")
        let version = TemporaryPreviewVersion(
            materialId: "mat-legacy",
            versionNumber: 1,
            title: "Legacy Card",
            filename: "legacy.pdf",
            relativeFilePath: "\(thread.id)/mat-legacy-v1-legacy.pdf",
            localFilePath: "/tmp/legacy.pdf",
            byteCount: 10,
            instructions: "test",
            generationMode: .directPDF,
            suggestedTargetAssetId: "asset-migrated"
        )
        let material = TemporaryPreviewMaterial(
            id: "mat-legacy",
            threadId: thread.id,
            messageId: "msg-1",
            versions: [version]
        )
        try await workspace.chatDatabase.upsertPreviewMaterial(material)
        let loaded = try #require(try await workspace.chatDatabase.loadPreviewMaterial(id: "mat-legacy"))
        #expect(loaded.effectiveSuggestedTargetAssetId == "asset-migrated")
    }

    @Test(arguments: [#""""#, "null"])
    func `save_generated_file_asset explicit save strips empty or null replace_asset_id before calling Rust`(
        rawReplaceValue: String
    ) async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-replace-strip-null")
        defer { workspace.cleanup() }

        let pdf = try Self.makeA4PDF(fillRed: 0.5)
        let catalog = try await GeminiMCPHost.loadCatalog(client: workspace.client)
        let descriptor = try #require(catalog.descriptor(for: "save_generated_file_asset"))

        let call = GeminiFunctionCall(
            id: "sgf-strip-\(rawReplaceValue)",
            name: "save_generated_file_asset",
            argumentsJSON: """
                {
                  "title": "Explicit Save Handout",
                  "filename": "handout.pdf",
                  "base64_content": "\(pdf.base64EncodedString())",
                  "replace_asset_id": \(rawReplaceValue)
                }
                """
        )
        let policy = GeminiToolExecutionPolicy(
            explicitSaveRequested: true,
            explicitAttachRequested: false,
            allowNewTags: false
        )
        let outcome = try await GeminiMCPHost.executeTool(
            call: call,
            descriptor: descriptor,
            client: workspace.client,
            pdfRenderer: StubA4PdfRenderer(),
            policy: policy,
            generatePDF: { _ in pdf }
        )
        #expect(outcome.succeeded)
        #expect(outcome.didMutateVault)
        let assets = try await workspace.client.library().assets
        #expect(assets.contains(where: { $0.title == "Explicit Save Handout" }))
    }

    @Test func `refining a preview after replacing a different Asset prioritizes savedAssetId over initial suggestedTargetAssetId`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-replace-refine-priority")
        defer { workspace.cleanup() }

        let pdfA = try Self.makeA4PDF(fillRed: 0.1)
        let pdfB = try Self.makeA4PDF(fillRed: 0.3)
        let pdfV1 = try Self.makeA4PDF(fillRed: 0.6)
        let pdfV2 = try Self.makeA4PDF(fillRed: 0.9)

        let assetA = try await workspace.client.saveGeneratedPdfAsset(
            SaveGeneratedPdfAssetInput(
                filename: "asset-a.pdf",
                pdfBytes: pdfA,
                title: "Asset A",
                notesMarkdown: "",
                themeIds: [],
                tagNames: [],
                lessonId: nil,
                groupId: nil
            )
        )
        let assetB = try await workspace.client.saveGeneratedPdfAsset(
            SaveGeneratedPdfAssetInput(
                filename: "asset-b.pdf",
                pdfBytes: pdfB,
                title: "Asset B",
                notesMarkdown: "",
                themeIds: [],
                tagNames: [],
                lessonId: nil,
                groupId: nil
            )
        )

        let transport = ScriptedGeminiTransport(turns: [
            .events([
                .functionCall(
                    GeminiFunctionCall(
                        id: "call-v1",
                        name: "generate_pdf_asset",
                        argumentsJSON: """
                            {
                              "title": "Worksheet",
                              "filename": "worksheet.pdf",
                              "brief": "Create worksheet v1.",
                              "replace_asset_id": "\(assetA.id)"
                            }
                            """
                    )
                ),
                .completed(finishReason: "STOP"),
            ]),
            .events([
                .textDelta("Preview ready."),
                .completed(finishReason: "STOP"),
            ]),
        ])
        transport.pdfResponse = pdfV1

        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "test-key"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase
        )
        await store.load()

        store.draftText = "Remake Asset A"
        await store.sendDraft()

        let reply = try #require(store.messages.last)
        let materialId = try #require(reply.previewMaterialIds.first)
        #expect(store.previewMaterial(id: materialId)?.effectiveSuggestedTargetAssetId == assetA.id)

        // Teacher chooses to update Asset B instead of suggested Asset A.
        _ = try await store.replaceExistingAssetWithPreview(
            materialId: materialId,
            targetAssetId: assetB.id,
            resetPrepProgress: true
        )

        // Refining to v2 should now target Asset B (savedAssetId) instead of stale Asset A.
        transport.pdfResponse = pdfV2
        await store.refinePreview(materialId: materialId, instructions: "Make font bigger")

        let refined = try #require(store.previewMaterial(id: materialId))
        #expect(refined.versions.count == 2)
        #expect(refined.displayedVersion?.versionNumber == 2)
        #expect(refined.displayedVersion?.suggestedTargetAssetId == assetB.id)
        #expect(refined.effectiveSuggestedTargetAssetId == assetB.id)
    }
}
