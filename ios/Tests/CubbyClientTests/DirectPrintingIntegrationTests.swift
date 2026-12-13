import CubbyAppCore
import CubbyClient
import Foundation
import Testing

@Suite("Direct Printing Real Rust Vault & Embedded MCP Integration")
struct DirectPrintingIntegrationTests {
    @Test func `RustMobilePrintPort resolves real Vault batch, saves defaults, marks Prep Steps, and powers EmbeddedMobile MCP printing`() async throws {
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

        // 2. Provision a printer into ProvisionedPrinterStore + Keychain and construct RustMobilePrintPort.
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

        let printPort = RustMobilePrintPort(
            client: client,
            printerStore: printerStore,
            officePdfCache: officeCache
        )

        // 3. Resolve a single-Asset batch through real Rust Vault + save Asset print defaults.
        let initialBatch = try await printPort.resolveBatch(target: .asset(assetId: savedAsset.id))
        #expect(initialBatch.items.count == 1)
        #expect(initialBatch.items[0].assetId == savedAsset.id)
        #expect(initialBatch.items[0].settings.copies == 1)
        #expect(initialBatch.items[0].settings.paperSize == .a4)

        try await printPort.saveAssetPrintDefaults(
            assetId: savedAsset.id,
            profileId: nil,
            overrides: MobilePrintSettingsPatch(
                paperSize: .a3,
                paperSource: .bypassTray,
                copies: 18,
                colorMode: .grayscale,
                duplexMode: .twoSidedLongEdge
            )
        )

        let updatedBatch = try await printPort.resolveBatch(target: .asset(assetId: savedAsset.id))
        #expect(updatedBatch.items.count == 1)
        #expect(updatedBatch.items[0].settings.copies == 18)
        #expect(updatedBatch.items[0].settings.paperSize == .a3)
        #expect(updatedBatch.items[0].settings.paperSource == .bypassTray)
        #expect(updatedBatch.items[0].settings.colorMode == .grayscale)
        #expect(updatedBatch.items[0].settings.duplexMode == .twoSidedLongEdge)

        // 4. Mark weekly `print` Prep Step complete through real Rust Vault.
        let marked = try await printPort.markPrintPrepStepsComplete(
            weekStartDate: "2026-12-14",
            assetIds: [savedAsset.id]
        )
        #expect(marked == 1)

        // 5. Attach RustMobilePrintPort as MobilePrintHostCallback and verify EmbeddedMobile MCP tools!
        try await client.attachMobilePrintHost(printPort)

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

        let item = MobilePrintBatchItem(
            assetId: "local-preview-1",
            title: "Unsaved Worksheet Preview",
            kind: .pdf,
            filename: "unsaved-preview.pdf",
            localFilePath: previewURL.path,
            isUnsavedLocalFile: true
        )
        #expect(item.isUnsavedLocalFile)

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
        let defaultSettings = FfiPrintSettings(
            paperSize: .a4,
            paperSource: .auto,
            copies: 1,
            colorMode: .grayscale,
            duplexMode: .oneSided,
            pageRange: nil,
            scalingMode: .actualSize,
            collate: true
        )

        await #expect(throws: CubbyFfiError.self) {
            _ = try await client.submitDirectPjlPdfJob(
                printer: unauthedPrinter,
                jobName: item.title,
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
