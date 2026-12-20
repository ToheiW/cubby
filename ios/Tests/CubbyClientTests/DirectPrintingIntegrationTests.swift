import CryptoKit
import CubbyAppCore
import CubbyClient
import Foundation
import Testing

@Suite("Direct Printing Real Rust Vault & Embedded MCP Integration")
struct DirectPrintingIntegrationTests {
    @Test func `MobilePrintCoordinator resolves real Vault batch, saves defaults, marks Prep Steps, and powers EmbeddedMobile MCP printing`() async throws {
        let tempDir = try TestTempDirectory(prefix: "cubby-direct-print-e2e")
        defer { tempDir.cleanup() }

        let storage = PrivateVaultStorage(baseDirectoryURL: tempDir.url)
        let keychain = InMemoryKeychainStore()
        let client = try await CubbyClient.openPrivateVault(storage: storage)

        // 1. Seed a real PDF Asset into the local Vault via CubbyClient.
        let minimalPdf = Data(
            "%PDF-1.4\n1 0 obj<< /Type /Catalog /Pages 2 0 R >>endobj\n2 0 obj<< /Type /Pages /Kids [3 0 R] /Count 1 >>endobj\n3 0 obj<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] >>endobj\ntrailer<< /Root 1 0 R >>\n%%EOF\n".utf8
        )
        let savedAsset = try await client.saveGeneratedPdfAsset(
            SaveGeneratedPdfAssetInput(
                filename: "weather-worksheet.pdf",
                pdfBytes: minimalPdf,
                title: "Weather Worksheet",
                notesMarkdown: "",
                themeIds: [],
                tagNames: [],
                lessonId: nil,
                groupId: nil
            )
        )

        // 2. Provision a printer into ProvisionedPrinterStore + Keychain and construct MobilePrintCoordinator.
        let printerStore = ProvisionedPrinterStore(storage: storage, keychainStore: keychain)
        let officeCache = OfficePdfCacheStore(storage: storage)
        try printerStore.replaceAll(
            from: FfiPrintProvisioningPayload(
                schemaVersion: 1,
                provisionedAt: "2026-12-14T08:00:00Z",
                printers: [
                    FfiProvisionedPrinter(
                        id: "school-c458",
                        name: "KONICA MINOLTA bizhub C458",
                        host: "192.168.48.255",
                        rawPort: 9100,
                        ippUri: nil,
                        driverDialect: .konicaMinoltaC458,
                        isDefault: true,
                        maxCopiesPerItem: 100,
                        maxTotalSheetsPerBatch: 500,
                        authStatus: .ready,
                        authSummary: "User Auth ready",
                        pjlAuthLines: [
                            "@PJL SET KMUSERNAME=\"teacher\"",
                            "@PJL SET KMUSERKEY2=\"ENCRYPTED_TOKEN\"",
                        ]
                    ),
                ]
            )
        )

        let coordinator = MobilePrintCoordinator(
            client: client,
            printerStore: printerStore,
            officePdfCache: officeCache
        )

        // 3. Resolve a single-Asset batch through real Rust Vault + save Asset print defaults.
        let initialBatch = try await coordinator.resolveBatch(target: .asset(assetId: savedAsset.id))
        #expect(initialBatch.items.count == 1)
        #expect(initialBatch.items[0].assetId == savedAsset.id)
        #expect(initialBatch.items[0].effectiveSettings.copies == 1)
        #expect(initialBatch.items[0].effectiveSettings.paperSize == .a4)

        try await coordinator.saveAssetPrintDefaults(
            assetId: savedAsset.id,
            profileId: nil,
            overrides: FfiPrintSettingsPatch(
                paperSize: .a3,
                paperSource: .bypassTray,
                copies: 18,
                colorMode: .grayscale,
                duplexMode: .twoSidedLongEdge
            )
        )

        let updatedBatch = try await coordinator.resolveBatch(target: .asset(assetId: savedAsset.id))
        #expect(updatedBatch.items.count == 1)
        #expect(updatedBatch.items[0].effectiveSettings.copies == 18)
        #expect(updatedBatch.items[0].effectiveSettings.paperSize == .a3)
        #expect(updatedBatch.items[0].effectiveSettings.paperSource == .bypassTray)
        #expect(updatedBatch.items[0].effectiveSettings.colorMode == .grayscale)
        #expect(updatedBatch.items[0].effectiveSettings.duplexMode == .twoSidedLongEdge)

        // 4. Mark weekly `print` Prep Step complete through real Rust Vault.
        let marked = try await coordinator.markPrintPrepStepsComplete(
            weekStartDate: "2026-12-14",
            assetIds: [savedAsset.id]
        )
        #expect(marked == 1)

        // 5. Attach MobilePrintCoordinator as MobilePrintHostCallback and verify EmbeddedMobile MCP tools!
        try await client.attachMobilePrintHost(coordinator)

        let toolsJSON = try await client.mcpListToolsJSON()
        let toolsData = Data(toolsJSON.utf8)
        let toolList = try JSONSerialization.jsonObject(with: toolsData) as? [[String: Any]] ?? []
        let toolNames = Set(toolList.compactMap { $0["name"] as? String })

        #expect(toolNames.contains("printer_status"))
        #expect(toolNames.contains("list_print_profiles"))
        #expect(toolNames.contains("plan_timetable_day_print"))
        #expect(toolNames.contains("plan_timetable_week_print"))
        #expect(toolNames.contains("plan_asset_print_batch"))
        #expect(toolNames.contains("submit_print_batch"))
        // Desktop-only / arbitrary disk-path print tools MUST remain excluded.
        #expect(!toolNames.contains("list_printers"))
        #expect(!toolNames.contains("plan_print_batch"))

        // 6. Execute `plan_asset_print_batch` via real EmbeddedMobile MCP server!
        let planArgs = """
        {
          "items": [
            { "asset_id": "\(savedAsset.id)", "copies": 5, "duplex_mode": "oneSided" }
          ]
        }
        """
        let planResultJSON = try await client.mcpCallToolJSON(
            name: "plan_asset_print_batch",
            argumentsJSON: planArgs
        )
        let planWrapper = try JSONSerialization.jsonObject(with: Data(planResultJSON.utf8)) as? [String: Any]
        #expect((planWrapper?["isError"] as? Bool) == false)

        let contentArr = planWrapper?["content"] as? [[String: Any]]
        let payloadText = contentArr?.first?["text"] as? String ?? ""
        let payloadObj = try JSONSerialization.jsonObject(with: Data(payloadText.utf8)) as? [String: Any]
        #expect((payloadObj?["planToken"] as? String)?.isEmpty == false)
        #expect((payloadObj?["totalEstimatedSheets"] as? Int) == 5)
        let plannedItems = payloadObj?["items"] as? [[String: Any]] ?? []
        #expect(plannedItems.count == 1)
        #expect((plannedItems[0]["label"] as? String) == "Weather Worksheet")

        // 7. EmbeddedMobile MCP printing must remain strictly Vault-Asset-only (never arbitrary paths).
        #expect(!toolNames.contains("plan_file_print_batch"))
        let invalidPathPlan = try await client.mcpCallToolJSON(
            name: "plan_asset_print_batch",
            argumentsJSON: #"{"items":[{"asset_id":"/tmp/unsaved-preview.pdf","copies":1}]}"#
        )
        let invalidPlanWrapper = try JSONSerialization.jsonObject(
            with: Data(invalidPathPlan.utf8)
        ) as? [String: Any]
        #expect((invalidPlanWrapper?["isError"] as? Bool) == true)
    }

    @Test func `UI and EmbeddedMobile MCP enforce identical Office PDF cache SHA-256 staleness verification`() async throws {
        let tempDir = try TestTempDirectory(prefix: "cubby-office-sha-parity")
        defer { tempDir.cleanup() }

        let storage = PrivateVaultStorage(baseDirectoryURL: tempDir.url)
        let keychain = InMemoryKeychainStore()
        let client = try await CubbyClient.openPrivateVault(storage: storage)

        // Seed a real Office Asset (.docx) via Inbox -> File as Asset.
        let v1Bytes = Data("Fake DOCX version 1 bytes".utf8)
        let stagedDocx = tempDir.url.appendingPathComponent("lesson-plan.docx")
        try v1Bytes.write(to: stagedDocx)
        let inboxItem = try await client.ingestStagedInboxFile(
            stagedPath: stagedDocx.path,
            suggestedFilename: "lesson-plan.docx"
        )
        let filed = try await client.fileInboxItems(
            MobileFileInboxInput(
                relativePaths: [inboxItem.relativePath],
                title: "Lesson Plan",
                notesMarkdown: "",
                themeIds: [],
                tagNames: [],
                lessonId: nil,
                groupId: nil,
                createGroupTitle: nil,
                allowUnassigned: true
            )
        )
        let officeAsset = try #require(filed.first)
        #expect(officeAsset.kind == .office)

        // Write a matching cached PDF + manifest entry for v1's SHA-256.
        let printerStore = ProvisionedPrinterStore(storage: storage, keychainStore: keychain)
        let officeCache = OfficePdfCacheStore(storage: storage)
        try printerStore.replaceAll(
            from: FfiPrintProvisioningPayload(
                schemaVersion: 1,
                provisionedAt: "2026-12-14T08:00:00Z",
                printers: [
                    FfiProvisionedPrinter(
                        id: "school-c458",
                        name: "KONICA MINOLTA bizhub C458",
                        host: "192.168.48.255",
                        rawPort: 9100,
                        ippUri: nil,
                        driverDialect: .konicaMinoltaC458,
                        isDefault: true,
                        maxCopiesPerItem: 100,
                        maxTotalSheetsPerBatch: 500,
                        authStatus: .ready,
                        authSummary: "User Auth ready",
                        pjlAuthLines: ["@PJL SET KMUSERNAME=\"teacher\""]
                    ),
                ]
            )
        )

        try FileManager.default.createDirectory(
            at: officeCache.cacheDirectoryURL,
            withIntermediateDirectories: true
        )
        let cachedPdfURL = officeCache.cacheDirectoryURL
            .appendingPathComponent("\(officeAsset.id).pdf", isDirectory: false)
        let minimalPdf = Data(
            "%PDF-1.4\n1 0 obj<< /Type /Catalog /Pages 2 0 R >>endobj\n2 0 obj<< /Type /Pages /Kids [3 0 R] /Count 1 >>endobj\n3 0 obj<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] >>endobj\ntrailer<< /Root 1 0 R >>\n%%EOF\n".utf8
        )
        try minimalPdf.write(to: cachedPdfURL)

        let v1Sha = SHA256.hash(data: v1Bytes).map { String(format: "%02x", $0) }.joined()
        let pdfSha = SHA256.hash(data: minimalPdf).map { String(format: "%02x", $0) }.joined()
        let manifestData = try JSONEncoder().encode([
            OfficePdfCacheStore.CachedEntry(
                assetId: officeAsset.id,
                sourceSha256: v1Sha,
                pdfSha256: pdfSha,
                pdfSizeBytes: UInt64(minimalPdf.count),
                convertedAt: "2026-12-14T08:00:00Z",
                localPdfPath: cachedPdfURL.path
            )
        ])
        try manifestData.write(to: officeCache.manifestURL, options: [.atomic])

        let coordinator = MobilePrintCoordinator(
            client: client,
            printerStore: printerStore,
            officePdfCache: officeCache
        )
        try await client.attachMobilePrintHost(coordinator)

        // 1. Fresh cache: BOTH UI and Embedded MCP accept the cached PDF!
        let uiFresh = await coordinator.cachedOfficePdfURL(assetId: officeAsset.id)
        #expect(uiFresh?.standardizedFileURL == cachedPdfURL.standardizedFileURL)

        let freshPlanJSON = try await client.mcpCallToolJSON(
            name: "plan_asset_print_batch",
            argumentsJSON: #"{"items":[{"asset_id":"\#(officeAsset.id)","copies":1}]}"#
        )
        let freshWrapper = try #require(
            try JSONSerialization.jsonObject(with: Data(freshPlanJSON.utf8)) as? [String: Any]
        )
        #expect((freshWrapper["isError"] as? Bool) == false)
        let freshText = ((freshWrapper["content"] as? [[String: Any]])?.first?["text"] as? String) ?? ""
        let freshPayload = try #require(
            try JSONSerialization.jsonObject(with: Data(freshText.utf8)) as? [String: Any]
        )
        #expect((freshPayload["items"] as? [[String: Any]])?.count == 1)
        #expect(((freshPayload["skippedItems"] as? [[String: Any]]) ?? []).isEmpty)

        // 2. Mutate the Vault's Office file on disk without updating the PDF cache -> stale!
        let officeFilePath = try #require(officeAsset.localFilePath)
        try Data("Fake DOCX version 2 — edited on Mac!".utf8).write(
            to: URL(fileURLWithPath: officeFilePath),
            options: [.atomic]
        )

        // BOTH UI and Embedded MCP MUST reject the stale cached PDF!
        let uiStale = await coordinator.cachedOfficePdfURL(assetId: officeAsset.id)
        #expect(uiStale == nil)
        #expect(coordinator.resolveCachedOfficePdf(assetId: officeAsset.id) == nil)

        let stalePlanJSON = try await client.mcpCallToolJSON(
            name: "plan_asset_print_batch",
            argumentsJSON: #"{"items":[{"asset_id":"\#(officeAsset.id)","copies":1}]}"#
        )
        let staleWrapper = try #require(
            try JSONSerialization.jsonObject(with: Data(stalePlanJSON.utf8)) as? [String: Any]
        )
        let staleText = ((staleWrapper["content"] as? [[String: Any]])?.first?["text"] as? String) ?? ""
        let stalePayload = try #require(
            try JSONSerialization.jsonObject(with: Data(staleText.utf8)) as? [String: Any]
        )
        let staleItems = (stalePayload["items"] as? [[String: Any]]) ?? []
        let staleSkipped = (stalePayload["skippedItems"] as? [[String: Any]]) ?? []
        #expect(staleItems.isEmpty)
        #expect(staleSkipped.count == 1)
        #expect((staleSkipped[0]["kind"] as? String) == "uncachedOfficeAsset")
    }

    @Test func `unsaved local preview PDF target leaves Vault Assets and Prep Checklist untouched`() async throws {
        let tempDir = try TestTempDirectory(prefix: "cubby-unsaved-print")
        defer { tempDir.cleanup() }

        let storage = PrivateVaultStorage(baseDirectoryURL: tempDir.url)
        let client = try await CubbyClient.openPrivateVault(storage: storage)

        let previewURL = tempDir.url.appendingPathComponent("unsaved-preview.pdf")
        let previewPdf = Data(
            "%PDF-1.4\n1 0 obj<< /Type /Catalog /Pages 2 0 R >>endobj\n2 0 obj<< /Type /Pages /Kids [3 0 R] /Count 1 >>endobj\n3 0 obj<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] >>endobj\ntrailer<< /Root 1 0 R >>\n%%EOF\n".utf8
        )
        try previewPdf.write(to: previewURL)

        let target = MobilePrintBatchTarget.localPdf(
            filePath: previewURL.path,
            title: "Unsaved Worksheet Preview"
        )
        #expect(target.id == "local-pdf:\(previewURL.path)")
        #expect(target.isUnsavedLocalFile)

        // Direct print preflight validation failure (missing auth) must not manufacture any Asset or Prep state.
        let unauthedPrinter = FfiProvisionedPrinter(
            id: "school-c458",
            name: "KONICA MINOLTA bizhub C458",
            host: "127.0.0.1",
            rawPort: 9100,
            ippUri: nil,
            driverDialect: .konicaMinoltaC458,
            isDefault: true,
            maxCopiesPerItem: 100,
            maxTotalSheetsPerBatch: 500,
            authStatus: .missingPreset,
            authSummary: "Auth Missing",
            pjlAuthLines: []
        )
        let defaultSettings = FfiPrintSettings.default

        await #expect(throws: CubbyFfiError.self) {
            _ = try await client.submitDirectPjlPdfJob(
                printer: unauthedPrinter,
                jobName: "Unsaved Worksheet Preview",
                settings: defaultSettings,
                pdfBytes: previewPdf,
                timeoutMs: 1_000
            )
        }

        let library = try await client.library()
        #expect(library.assets.isEmpty)
        let prep = try await client.prepChecklist(weekDate: "2026-12-14", todayOverride: "2026-12-14")
        #expect(prep.items.isEmpty)
    }
}
