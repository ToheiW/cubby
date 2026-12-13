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
    enum Surface: CaseIterable { case collapsedGroup, lesson, lessonDetail }

    @Test(arguments: Surface.allCases)
    func libraryShowsOnlyTheCoverAndLessonDetailShowsLocalMembers(surface: Surface) async throws {
        let directory = try OperateTestTempDir()
        defer { directory.cleanup() }
        let renderer = CoverRenderer()
        let environment = CubbyAppEnvironment(
            vaultStorage: PrivateVaultStorage(baseDirectoryURL: directory.url),
            keychainStore: StubOperateKeychainStore(apiKey: nil),
            shareStagingStore: nil, peerDiscovery: StubOperatePeerDiscovery(),
            thumbnailRenderer: renderer, thumbnailCacheDirectory: directory.url.appending(path: "cache")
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
        try await callRealMCPTool(client: client, name: "create_lesson", argumentsJSON: """
            {"title":"Weather","group_ids":["\(group.id)"]}
            """)
        await store.load()
        #expect(store.assetGroups.first?.hasMissingFiles == true)
        #expect(store.lessons.first?.coverLocalFilePath == cover)
        let lesson = try #require(store.lessons.first)
        let localMembers = try #require(store.assetGroups.first).assets.compactMap(\.localFilePath)
        #expect(localMembers.count == 2)
        let expected = surface == .lessonDetail ? localMembers : [cover]

        _ = NSApplication.shared
        let window = NSWindow(contentRect: CGRect(x: 0, y: 0, width: 420, height: 900),
                              styleMask: .borderless, backing: .buffered, defer: false)
        if surface == .lessonDetail {
            window.contentView = NSHostingView(rootView: LessonDetailView(
                lessonId: lesson.id, client: client, environment: environment
            ))
        } else {
            store.selectedSegment = surface == .lesson ? .lessons : .assets
            window.contentView = NSHostingView(rootView: LibraryTabView(store: store, environment: environment))
        }
        window.setFrameOrigin(NSPoint(x: -5000, y: -5000))
        window.orderFront(nil)
        window.layoutIfNeeded()
        window.displayIfNeeded()
        defer { window.orderOut(nil) }
        let deadline = ContinuousClock.now + .seconds(3)
        while await renderer.paths.count < expected.count && ContinuousClock.now < deadline {
            try await Task.sleep(for: .milliseconds(25))
        }
        try await Task.sleep(for: .milliseconds(200))
        let actual = await renderer.paths.sorted()
        let resolved = expected.map { URL(fileURLWithPath: $0).resolvingSymlinksInPath().path }.sorted()
        #expect(actual == resolved)
    }
}
#endif
