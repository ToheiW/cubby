import CubbyAppCore
import CubbyClient
import Foundation
import Testing

@Suite("AssetShareController Tests")
struct AssetShareControllerTests {
    private func makeAssetSummary(
        id: String,
        title: String,
        filename: String? = nil,
        localFilePath: String? = nil,
        kind: MobileAssetKind = .pdf,
        notesMarkdown: String = "",
        isMissing: Bool = false
    ) -> MobileAssetSummary {
        MobileAssetSummary(
            id: id,
            groupId: nil,
            title: title,
            notesMarkdown: notesMarkdown,
            filename: filename,
            relativePath: nil,
            localFilePath: localFilePath,
            mimeType: kind == .pdf ? "application/pdf" : (kind == .text ? "text/plain" : "application/octet-stream"),
            kind: kind,
            sizeBytes: 0,
            isMissing: isMissing,
            themeIds: [],
            tags: [],
            lessonIds: [],
            prepSteps: [],
            prepNoPrepNeeded: false,
            alreadyMade: false,
            createdAt: "2026-01-01T00:00:00Z",
            updatedAt: "2026-01-01T00:00:00Z"
        )
    }

    @Test("Prepares single file-backed Asset from real Vault preserving clean original filename")
    func preparesSingleRealVaultAssetWithFriendlyFilename() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-share-single")
        defer { tempDir.cleanup() }

        let vaultURL = tempDir.url.appendingPathComponent("Vault", isDirectory: true)
        let stagingURL = tempDir.url.appendingPathComponent("ShareStaging", isDirectory: true)
        let client = try await CubbyClient.openOrCreate(at: vaultURL)

        let pdfBytes = Data("%PDF-1.4\nhello quick share\n%%EOF\n".utf8)
        let savedAsset = try await client.saveGeneratedPdfAsset(
            SaveGeneratedPdfAssetInput(
                filename: "Phonics Cards A-Z.pdf",
                pdfBytes: pdfBytes,
                title: "Phonics Cards A-Z",
                notesMarkdown: "",
                themeIds: [],
                tagNames: [],
                lessonId: nil,
                groupId: nil
            )
        )
        let detail = try await client.assetDetail(assetId: savedAsset.id)

        let controller = AssetShareController(stagingRootURL: stagingURL)
        let prepared = await controller.shareAsset(detail.asset, vaultURL: client.vaultURL)
        #expect(prepared)
        #expect(!controller.isPreparing)
        #expect(controller.errorMessage == nil)
        #expect(controller.skippedNotice == nil)

        let payload = try #require(controller.activePayload)
        #expect(payload.activityItems.count == 1)
        let sharedURL = try #require(payload.activityItems.first as? URL)
        #expect(sharedURL.lastPathComponent == "Phonics Cards A-Z.pdf")
        #expect(try Data(contentsOf: sharedURL) == pdfBytes)

        // Proving copy isolation (no hardlinking): mutating or deleting the staged file must never
        // modify or remove the live Vault blob.
        let originalVaultPath = try #require(detail.asset.localFilePath)
        let originalVaultURL = URL(fileURLWithPath: originalVaultPath)
        try Data("MUTATED BY SHARE EXTENSION".utf8).write(to: sharedURL)
        #expect(try Data(contentsOf: originalVaultURL) == pdfBytes)

        try FileManager.default.removeItem(at: sharedURL)
        #expect(FileManager.default.fileExists(atPath: originalVaultURL.path))
        #expect(try Data(contentsOf: originalVaultURL) == pdfBytes)

        let stagedDir = try #require(payload.stagingDirectoryURL)
        #expect(FileManager.default.fileExists(atPath: stagedDir.path))

        controller.completeCurrentShare()
        #expect(controller.activePayload == nil)
        #expect(!FileManager.default.fileExists(atPath: stagedDir.path))
        #expect(try Data(contentsOf: originalVaultURL) == pdfBytes)
    }

    @Test("Multi-Asset share deduplicates colliding names, shares text notes, and skips missing files")
    func preparesMultiAssetBatchWithCollisionsTextAndMissing() throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-share-multi")
        defer { tempDir.cleanup() }

        let vaultURL = tempDir.url.appendingPathComponent("Vault", isDirectory: true)
        let assetsDir = vaultURL.appendingPathComponent("Assets", isDirectory: true)
        let stagingURL = tempDir.url.appendingPathComponent("ShareStaging", isDirectory: true)
        try FileManager.default.createDirectory(at: assetsDir, withIntermediateDirectories: true)

        let fileA = assetsDir.appendingPathComponent("uuid-a.pdf")
        let fileB = assetsDir.appendingPathComponent("uuid-b.pdf")
        let bytesA = Data("pdf-a-content".utf8)
        let bytesB = Data("pdf-b-content".utf8)
        try bytesA.write(to: fileA)
        try bytesB.write(to: fileB)

        let assetA = makeAssetSummary(
            id: "a1",
            title: "Worksheet",
            filename: "Worksheet.pdf",
            localFilePath: fileA.path
        )
        let assetB = makeAssetSummary(
            id: "a2",
            title: "Worksheet Copy",
            filename: "Worksheet.pdf",
            localFilePath: fileB.path
        )
        let textAsset = makeAssetSummary(
            id: "t1",
            title: "Chant Lyrics",
            kind: .text,
            notesMarkdown: "Clap clap, jump up!"
        )
        let missingAsset = makeAssetSummary(
            id: "m1",
            title: "Un-downloaded Poster",
            filename: "Poster.pdf",
            localFilePath: nil,
            isMissing: true
        )

        let result = AssetSharePreparation.prepareItems(
            for: [assetA, assetB, textAsset, missingAsset],
            vaultURL: vaultURL,
            stagingRootURL: stagingURL
        )

        #expect(result.hasShareableItems)
        #expect(result.fileURLs.count == 2)
        #expect(result.fileURLs.map(\.lastPathComponent) == ["Worksheet.pdf", "Worksheet (2).pdf"])
        #expect(try Data(contentsOf: result.fileURLs[0]) == bytesA)
        #expect(try Data(contentsOf: result.fileURLs[1]) == bytesB)
        #expect(result.textItems == ["Chant Lyrics\n\nClap clap, jump up!"])
        #expect(result.skippedAssets.count == 1)
        #expect(result.skippedAssets.first?.id == "m1")
        #expect(result.skippedNotice?.contains("Un-downloaded Poster") == true)

        AssetSharePreparation.cleanupStagingDirectory(result.stagingDirectoryURL)
        if let dir = result.stagingDirectoryURL {
            #expect(!FileManager.default.fileExists(atPath: dir.path))
        }
    }

    @Test("Rejects file paths escaping the private Vault root and reports failure cleanly")
    func rejectsPathOutsideVault() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-share-escape")
        defer { tempDir.cleanup() }

        let vaultURL = tempDir.url.appendingPathComponent("Vault", isDirectory: true)
        let stagingURL = tempDir.url.appendingPathComponent("ShareStaging", isDirectory: true)
        try FileManager.default.createDirectory(at: vaultURL, withIntermediateDirectories: true)

        let outsideFile = tempDir.url.appendingPathComponent("secret.pdf")
        try Data("outside".utf8).write(to: outsideFile)

        let escapingAsset = makeAssetSummary(
            id: "esc-1",
            title: "Outside File",
            filename: "secret.pdf",
            localFilePath: outsideFile.path
        )

        let controller = AssetShareController(stagingRootURL: stagingURL)
        let didPrepare = await controller.shareAsset(escapingAsset, vaultURL: vaultURL)
        #expect(!didPrepare)
        #expect(controller.activePayload == nil)
        #expect(controller.errorMessage?.contains("Outside File") == true)
    }

    @Test("Selection state transitions toggle, selectAll (skipping missing), and clear cleanly")
    func selectionStateTransitions() {
        let available = makeAssetSummary(id: "1", title: "Cards", localFilePath: "/vault/a.pdf")
        let missing = makeAssetSummary(id: "2", title: "Missing", isMissing: true)
        let note = makeAssetSummary(id: "3", title: "Circle Time Note", kind: .text, notesMarkdown: "Hello!")
        let emptyNote = makeAssetSummary(id: "4", title: "", kind: .text, notesMarkdown: "")
        let all = [available, missing, note, emptyNote]

        var selection = AssetShareSelection()
        #expect(selection.isEmpty)

        selection.selectAll(from: all)
        #expect(selection.count == 2)
        #expect(selection.isSelected("1"))
        #expect(!selection.isSelected("2"))
        #expect(selection.isSelected("3"))
        #expect(!selection.isSelected("4"))

        selection.toggle("1")
        #expect(selection.count == 1)
        #expect(!selection.isSelected("1"))
        #expect(selection.selectedAssets(from: all).map(\.id) == ["3"])

        selection.clear()
        #expect(selection.isEmpty)
    }

    @Test("Starting a second share cleans up the previous staging directory")
    func nextShareCleansUpPreviousStagingDir() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-share-cleanup")
        defer { tempDir.cleanup() }

        let vaultURL = tempDir.url.appendingPathComponent("Vault", isDirectory: true)
        let assetsDir = vaultURL.appendingPathComponent("Assets", isDirectory: true)
        let stagingURL = tempDir.url.appendingPathComponent("ShareStaging", isDirectory: true)
        try FileManager.default.createDirectory(at: assetsDir, withIntermediateDirectories: true)

        let fileA = assetsDir.appendingPathComponent("a.pdf")
        let fileB = assetsDir.appendingPathComponent("b.pdf")
        try Data("A".utf8).write(to: fileA)
        try Data("B".utf8).write(to: fileB)

        let assetA = makeAssetSummary(id: "a", title: "A", filename: "A.pdf", localFilePath: fileA.path)
        let assetB = makeAssetSummary(id: "b", title: "B", filename: "B.pdf", localFilePath: fileB.path)

        let controller = AssetShareController(stagingRootURL: stagingURL)
        #expect(await controller.shareAsset(assetA, vaultURL: vaultURL))
        let firstDir = try #require(controller.activePayload?.stagingDirectoryURL)
        #expect(FileManager.default.fileExists(atPath: firstDir.path))

        #expect(await controller.shareAsset(assetB, vaultURL: vaultURL))
        let secondDir = try #require(controller.activePayload?.stagingDirectoryURL)
        #expect(!FileManager.default.fileExists(atPath: firstDir.path))
        #expect(FileManager.default.fileExists(atPath: secondDir.path))

        controller.completeCurrentShare()
        #expect(!FileManager.default.fileExists(atPath: secondDir.path))
    }

    @Test("Prunes stale staging folders left behind by a prior crashed session on init")
    func prunesStaleStagingDirectoriesOnInit() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-share-stale")
        defer { tempDir.cleanup() }

        let vaultURL = tempDir.url.appendingPathComponent("Vault", isDirectory: true)
        let assetsDir = vaultURL.appendingPathComponent("Assets", isDirectory: true)
        let stagingURL = tempDir.url.appendingPathComponent("ShareStaging", isDirectory: true)
        let staleDir = stagingURL.appendingPathComponent("stale-batch-from-crash", isDirectory: true)
        try FileManager.default.createDirectory(at: assetsDir, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: staleDir, withIntermediateDirectories: true)
        try Data("stale".utf8).write(to: staleDir.appendingPathComponent("leftover.pdf"))

        let freshFile = assetsDir.appendingPathComponent("fresh.pdf")
        try Data("fresh".utf8).write(to: freshFile)
        let freshAsset = makeAssetSummary(
            id: "fresh",
            title: "Fresh",
            filename: "Fresh.pdf",
            localFilePath: freshFile.path
        )

        let controller = AssetShareController(stagingRootURL: stagingURL)
        // Sharing runs on the same serial staging queue after init's prune task, guaranteeing
        // stale directories are removed before the fresh batch is staged.
        #expect(await controller.shareAsset(freshAsset, vaultURL: vaultURL))
        #expect(!FileManager.default.fileExists(atPath: staleDir.path))

        let activeDir = try #require(controller.activePayload?.stagingDirectoryURL)
        #expect(FileManager.default.fileExists(atPath: activeDir.path))
        controller.completeCurrentShare()
    }

    @Test("Sanitizes unsafe filename characters and preserves file extension including dotted titles")
    func sanitizesFilenameAndPreservesExtension() {
        let asset = makeAssetSummary(
            id: "s1",
            title: "Unit 3/4: Review",
            filename: nil,
            localFilePath: "/vault/Assets/12345.pdf"
        )
        #expect(AssetSharePreparation.sanitizedFilename(for: asset) == "Unit 3_4_ Review.pdf")

        let dotfileAsset = makeAssetSummary(
            id: "s2",
            title: "Hidden",
            filename: "...secret",
            localFilePath: "/vault/Assets/abc.docx"
        )
        #expect(AssetSharePreparation.sanitizedFilename(for: dotfileAsset) == "secret.docx")

        let dottedChapterAsset = makeAssetSummary(
            id: "s3",
            title: "Ch. 2 Notes",
            filename: nil,
            localFilePath: "/vault/Assets/ch2.pdf"
        )
        #expect(AssetSharePreparation.sanitizedFilename(for: dottedChapterAsset) == "Ch. 2 Notes.pdf")

        let dottedUnitAsset = makeAssetSummary(
            id: "s4",
            title: "Unit 3.4",
            filename: nil,
            localFilePath: "/vault/Assets/u34.pdf"
        )
        #expect(AssetSharePreparation.sanitizedFilename(for: dottedUnitAsset) == "Unit 3.4.pdf")

        let alreadyHasExtAsset = makeAssetSummary(
            id: "s5",
            title: "Ch. 2 Notes.PDF",
            filename: nil,
            localFilePath: "/vault/Assets/ch2.pdf"
        )
        #expect(AssetSharePreparation.sanitizedFilename(for: alreadyHasExtAsset) == "Ch. 2 Notes.PDF")
    }
}
