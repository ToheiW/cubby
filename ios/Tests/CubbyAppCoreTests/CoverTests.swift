#if os(macOS)
import AppKit
@testable import CubbyAppCore
import CubbyClient
import CubbySync
import SwiftUI
import Testing

private actor CoverRenderer: ThumbnailRendererPort {
    private(set) var paths: [String] = []

    func render(url: URL, pixelSize: CGSize) async throws -> CGImage? {
        paths.append(url.path)
        return nil
    }
}

struct CoverTests {
    @Test func collapsedGroupShowsAutomaticCoverDespiteMissingSibling() async throws {
        let directory = try OperateTestTempDir()
        defer { directory.cleanup() }
        let renderer = CoverRenderer()
        let environment = CubbyAppEnvironment(
            vaultStorage: PrivateVaultStorage(baseDirectoryURL: directory.url),
            keychainStore: StubOperateKeychainStore(apiKey: nil),
            shareStagingStore: nil, peerDiscovery: StubOperatePeerDiscovery(),
            thumbnailRenderer: renderer
        )
        defer { environment.stopObservingShareStaging() }
        await environment.bootstrapIfNeeded()
        let client = try #require(environment.client)
        let store = try #require(environment.libraryStore)
        var ids: [String] = []
        for name in ["Front", "Back", "Extra"] {
            let sheet = try await client.saveGeneratedPdfAsset(SaveGeneratedPdfAssetInput(
                filename: "\(name).pdf", pdfBytes: Data("%PDF-1.4\n\(name)\n%%EOF\n".utf8),
                title: name, notesMarkdown: "", themeIds: [], tagNames: [], lessonId: nil, groupId: nil
            ))
            ids.append(sheet.id)
        }
        try await callRealMCPTool(client: client, name: "manage_asset_group", argumentsJSON: """
            {"title":"Sheets","add_asset_ids":["\(ids[0])","\(ids[1])","\(ids[2])"]}
            """)
        await store.load()
        let group = try #require(store.assetGroups.first)
        #expect(group.coverAssetId == nil)
        let cover = try #require(group.coverLocalFilePath)
        let sibling = try #require(group.assets.compactMap(\.localFilePath).first { $0 != cover })
        try FileManager.default.removeItem(atPath: sibling)
        await store.load()
        #expect(store.assetGroups.first?.hasMissingFiles == true)

        _ = NSApplication.shared
        let window = NSWindow(contentRect: CGRect(x: 0, y: 0, width: 420, height: 900),
                              styleMask: .borderless, backing: .buffered, defer: false)
        window.contentView = NSHostingView(rootView: LibraryTabView(store: store, environment: environment))
        window.setFrameOrigin(NSPoint(x: -5000, y: -5000))
        window.orderFront(nil)
        window.layoutIfNeeded()
        window.displayIfNeeded()
        defer { window.orderOut(nil) }
        let deadline = ContinuousClock.now + .seconds(3)
        while await renderer.paths.isEmpty && ContinuousClock.now < deadline {
            try await Task.sleep(for: .milliseconds(25))
        }
        try await Task.sleep(for: .milliseconds(200))
        let actual = await renderer.paths
        #expect(actual == [URL(fileURLWithPath: cover).resolvingSymlinksInPath().path])
    }
}
#endif
