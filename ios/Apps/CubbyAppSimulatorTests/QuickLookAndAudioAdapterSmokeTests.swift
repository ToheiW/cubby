import AVFoundation
import CubbyAppCore
import CubbyClient
import Foundation
import QuickLook
import SwiftUI
import Testing
import UIKit

private actor PreviewProbe: ThumbnailRendererPort {
    private(set) var requested = Set<String>()
    private(set) var sizes: [String: CGSize] = [:]
    private(set) var rendered = false
    private var active = 0

    func settledRequests(including path: String) async throws -> Set<String> {
        let deadline = ContinuousClock.now + .seconds(10)
        while ContinuousClock.now < deadline {
            if active == 0 && requested.contains(path) {
                let snapshot = requested
                try await Task.sleep(for: .milliseconds(500))
                if active == 0 && requested == snapshot { return requested }
            } else {
                try await Task.sleep(for: .milliseconds(50))
            }
        }
        try #require(active == 0 && requested.contains(path))
        return requested
    }

    func render(url: URL, pixelSize: CGSize) async throws -> CGImage? {
        active += 1
        defer { active -= 1 }
        sizes[url.lastPathComponent] = pixelSize
        requested.insert(url.path)
        let image = try await NativeThumbnailRenderer().render(url: url, pixelSize: pixelSize)
        if image != nil { rendered = true }
        return image
    }
}

@Suite("Simulator Real Quick Look & AVAudioSession Smoke Tests", .serialized)
struct QuickLookAndAudioAdapterSmokeTests {
    @MainActor
    @Test func quickLookReservesPlayerSpaceUntilAudioIsDismissed() async throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: root) }
        let vault = try PrivateVaultStorage(baseDirectoryURL: root).prepareVaultDirectorySync()
        let song = vault.appending(path: "assets/song.wav")
        let image = vault.appending(path: "assets/cards.png")
        try Self.makeSineWaveWAV(durationSeconds: 3).write(to: song)
        try Self.makeOnePixelPNG().write(to: image)

        let audio = AudioPlayerStore()
        let preview = QuickLookPreviewStore()
        let scene = try #require(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        let previous = scene.keyWindow
        let host = UIHostingController(rootView: Color.white.cubbyQuickLook(store: preview, audio: audio))
        window.rootViewController = host
        window.makeKeyAndVisible()
        defer {
            audio.stop()
            audio.stopObserving()
            window.isHidden = true
            previous?.makeKey()
        }
        host.view.layoutIfNeeded()
        audio.play(assetId: "song", title: "Song", localFilePath: song.path, vaultURL: vault)
        try #require(audio.isPlaying)
        audio.pause()
        try #require(preview.present(localFilePath: image.path, title: "Cards", vaultURL: vault))
        try #require(await Self.waitUntil {
            guard let modal = host.presentedViewController else { return false }
            return !modal.isBeingPresented && modal.view.window != nil
        })
        let modal = try #require(host.presentedViewController)
        let navigation = try #require(modal.children.compactMap { $0 as? UINavigationController }.first)
        let file = try #require(navigation.topViewController as? QLPreviewController)
        #expect(file.navigationItem.leftBarButtonItem != nil)
        let height = navigation.view.bounds.height
        #expect(height > 0)
        audio.stop()
        #expect(await Self.waitUntil { navigation.view.bounds.height >= height + 44 })
        #expect(preview.activePreviewURL != nil)
        preview.dismiss()
        #expect(await Self.waitUntil { host.presentedViewController == nil })
    }

    @MainActor
    @Test func inboxAndFiledAssetRequestVisiblePreviewsAtDisplayScale() async throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: root) }
        let probe = PreviewProbe()
        let environment = CubbyAppEnvironment(
            vaultStorage: PrivateVaultStorage(baseDirectoryURL: root),
            shareStagingStore: nil, thumbnailRenderer: probe, thumbnailCacheDirectory: root.appending(path: "cache")
        )
        defer { environment.stopObservingShareStaging() }
        await environment.bootstrapIfNeeded()
        let client = try #require(environment.client)
        let library = try #require(environment.libraryStore)
        let source = root.appendingPathComponent("cards.png")
        try Self.makeOnePixelPNG().write(to: source)
        let item = try await client.ingestStagedInboxFile(stagedPath: source.path, suggestedFilename: "cards.png")
        let song = root.appendingPathComponent("song.wav")
        try Self.makeSineWaveWAV(durationSeconds: 0.1).write(to: song)
        _ = try await client.ingestStagedInboxFile(stagedPath: song.path, suggestedFilename: "song.wav")
        await library.load()
        #expect(await probe.requested.isEmpty)

        let scene = try #require(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        let previous = scene.keyWindow
        window.rootViewController = UIHostingController(rootView: InboxTriageSheetView(store: library, environment: environment))
        window.makeKeyAndVisible()
        defer {
            window.isHidden = true
            previous?.makeKey()
        }
        let scale = window.screen.scale
        let deadline = ContinuousClock.now + .seconds(5)
        while await !probe.rendered && ContinuousClock.now < deadline {
            try await Task.sleep(for: .milliseconds(100))
        }
        #expect(await probe.sizes == [item.filename: CGSize(width: 80 * scale, height: 100 * scale)])

        let assets = try await library.fileInboxItem(relativePath: item.relativePath, title: "Flashcards")
        let asset = try #require(assets.first)
        window.rootViewController = UIHostingController(rootView: NavigationStack {
            AssetDetailView(assetId: asset.id, client: client, environment: environment)
        })
        let detailDeadline = ContinuousClock.now + .seconds(5)
        while await probe.requested.count < 2 && ContinuousClock.now < detailDeadline {
            try await Task.sleep(for: .milliseconds(100))
        }
        let size = try #require(await probe.sizes.values.first { $0.width > 80 * scale })
        #expect(size.width > window.bounds.width * scale / 2)
        #expect(size.height <= ceil(window.bounds.height * scale * 0.4))
        #expect(await probe.sizes["song.wav"] == nil)
    }

    @MainActor
    @Test func visibleLibraryRowsRenderNativePDFsWithoutLoadingTheEntireList() async throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        defer { try? FileManager.default.removeItem(at: root) }
        let probe = PreviewProbe()
        let environment = CubbyAppEnvironment(
            vaultStorage: PrivateVaultStorage(baseDirectoryURL: root),
            shareStagingStore: nil, thumbnailRenderer: probe, thumbnailCacheDirectory: root.appending(path: "cache")
        )
        defer { environment.stopObservingShareStaging() }
        await environment.bootstrapIfNeeded()
        let client = try #require(environment.client)
        let library = try #require(environment.libraryStore)
        for index in 0..<24 {
            let renderer = UIGraphicsPDFRenderer(bounds: CGRect(x: 0, y: 0, width: 200, height: 300))
            let title = "Worksheet \(index)"
            let data = renderer.pdfData { context in
                context.beginPage()
                (title as NSString).draw(at: CGPoint(x: 10, y: 20), withAttributes: nil)
            }
            try #require(!data.isEmpty)
            _ = try await client.saveGeneratedPdfAsset(SaveGeneratedPdfAssetInput(
                filename: "sheet-\(index).pdf", pdfBytes: data, title: title,
                notesMarkdown: "", themeIds: [], tagNames: [], lessonId: nil, groupId: nil
            ))
        }
        await library.load()
        try #require(library.standaloneAssets.count == 24)
        #expect(await probe.requested.isEmpty)
        let scene = try #require(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
        let window = UIWindow(windowScene: scene)
        let previous = scene.keyWindow
        var scroll: ScrollViewProxy?
        window.rootViewController = UIHostingController(rootView: NavigationStack {
            ScrollViewReader { proxy in
                LibraryTabView(store: library, environment: environment)
                    .onAppear { scroll = proxy }
            }
        })
        window.makeKeyAndVisible()
        defer {
            window.isHidden = true
            previous?.makeKey()
        }
        let rows = library.standaloneAssets
        let paths = try rows.map { asset in
            URL(fileURLWithPath: try #require(asset.localFilePath)).resolvingSymlinksInPath().path
        }
        let first = try await probe.settledRequests(including: paths[0])
        #expect(await probe.rendered)
        #expect(first == Set(paths.prefix(first.count)))
        #expect(first.count <= Int(ceil(window.bounds.height / 72)) + 1)

        let proxy = try #require(scroll)
        proxy.scrollTo(rows[23].id, anchor: .bottom)
        let afterScroll = try await probe.settledRequests(including: paths[23])
        let additional = afterScroll.subtracting(first)
        #expect(!additional.isEmpty)
        #expect(additional == Set(paths.suffix(additional.count)))
        #expect(afterScroll.count < rows.count)
    }

    @Test func `real Quick Look URL staging from private Application Support preserves all file extensions and rejects escapes`() throws {
        let tempBase = FileManager.default.temporaryDirectory
            .appendingPathComponent("cubby-sim-ql-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: tempBase) }

        let storage = PrivateVaultStorage(baseDirectoryURL: tempBase)
        let vaultDir = try storage.prepareVaultDirectorySync()
        let assetsDir = vaultDir.appendingPathComponent("assets", isDirectory: true)

        let fixtures: [(filename: String, data: Data, expectQLCanPreview: Bool)] = [
            ("worksheet.pdf", Data("%PDF-1.4\n1 0 obj << /Type /Catalog >> endobj\n%%EOF\n".utf8), true),
            ("lesson-plan.docx", Data([0x50, 0x4B, 0x03, 0x04, 0x14, 0x00]), false),
            ("circle-slides.pptx", Data([0x50, 0x4B, 0x03, 0x04, 0x14, 0x00]), false),
            ("prep-roster.xlsx", Data([0x50, 0x4B, 0x03, 0x04, 0x14, 0x00]), false),
            ("flashcard.png", Self.makeOnePixelPNG(), true),
        ]

        let previewStore = QuickLookPreviewStore()

        for fixture in fixtures {
            let fileURL = assetsDir.appendingPathComponent(fixture.filename)
            try fixture.data.write(to: fileURL)

            let resolvedURL = try QuickLookPreviewService.validateAndResolveFileURL(
                localFilePath: fileURL.path,
                vaultURL: vaultDir,
                expectedFilename: fixture.filename
            )
            let expectedExt = (fixture.filename as NSString).pathExtension
            #expect(resolvedURL.pathExtension == expectedExt)
            #expect(FileManager.default.isReadableFile(atPath: resolvedURL.path))

            if fixture.expectQLCanPreview {
                #expect(QLPreviewController.canPreview(resolvedURL as NSURL))
            }

            let didPresent = previewStore.present(
                localFilePath: fileURL.path,
                title: fixture.filename,
                vaultURL: vaultDir,
                expectedFilename: fixture.filename
            )
            #expect(didPresent)
            #expect(previewStore.activePreviewURL == resolvedURL)
            previewStore.dismiss()
        }

        // Escape outside private Vault must fail closed.
        let outsideFile = tempBase.appendingPathComponent("outside.pdf")
        try Data("%PDF-1.4\n%%EOF\n".utf8).write(to: outsideFile)
        #expect(throws: QuickLookPreviewError.self) {
            _ = try QuickLookPreviewService.validateAndResolveFileURL(
                localFilePath: outsideFile.path,
                vaultURL: vaultDir
            )
        }
    }

    @Test func `real AVAudioPlaybackAdapter configures playback session and auto-pauses on interruption and Bluetooth route disconnect`() async throws {
        let tempBase = FileManager.default.temporaryDirectory
            .appendingPathComponent("cubby-sim-audio-\(UUID().uuidString)", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: tempBase) }

        let storage = PrivateVaultStorage(baseDirectoryURL: tempBase)
        let vaultDir = try storage.prepareVaultDirectorySync()
        let audioURL = vaultDir
            .appendingPathComponent("assets", isDirectory: true)
            .appendingPathComponent("morning-song.wav")
        try Self.makeSineWaveWAV(durationSeconds: 3.0).write(to: audioURL)

        let adapter = AVAudioPlaybackAdapter()
        let store = AudioPlayerStore(adapter: adapter)
        defer {
            store.stop()
            store.stopObserving()
        }

        store.play(
            assetId: "sim-audio-1",
            title: "Morning Greeting Song",
            localFilePath: audioURL.path,
            vaultURL: vaultDir
        )

        #expect(store.isPlaying)
        #expect(AVAudioSession.sharedInstance().category == .playback)

        // Post real AVAudioSession interruption (.began) notification -> must auto-pause cleanly.
        NotificationCenter.default.post(
            name: AVAudioSession.interruptionNotification,
            object: AVAudioSession.sharedInstance(),
            userInfo: [
                AVAudioSessionInterruptionTypeKey: AVAudioSession.InterruptionType.began.rawValue,
            ]
        )

        let pausedForInterruption = await Self.waitUntil {
            if case .paused(_, _, _, .interruption) = store.state { return true }
            return false
        }
        #expect(pausedForInterruption)
        #expect(!store.isPlaying)

        // Resume playback, then post real route-change (.oldDeviceUnavailable) -> must auto-pause.
        store.resume()
        #expect(store.isPlaying)

        NotificationCenter.default.post(
            name: AVAudioSession.routeChangeNotification,
            object: AVAudioSession.sharedInstance(),
            userInfo: [
                AVAudioSessionRouteChangeReasonKey: AVAudioSession.RouteChangeReason.oldDeviceUnavailable.rawValue,
            ]
        )

        let pausedForRouteChange = await Self.waitUntil {
            if case .paused(_, _, _, .routeChange) = store.state { return true }
            return false
        }
        #expect(pausedForRouteChange)
        #expect(!store.isPlaying)

        store.stop()
        #expect(store.state == .idle)
    }

    private static func waitUntil(
        timeout: Duration = .seconds(3),
        condition: @MainActor () -> Bool
    ) async -> Bool {
        let clock = ContinuousClock()
        let deadline = clock.now + timeout
        while clock.now < deadline {
            if condition() { return true }
            try? await Task.sleep(for: .milliseconds(20))
        }
        return condition()
    }

    private static func makeOnePixelPNG() -> Data {
        let renderer = UIGraphicsImageRenderer(size: CGSize(width: 2, height: 2))
        return renderer.pngData { context in
            UIColor.systemGreen.setFill()
            context.fill(CGRect(x: 0, y: 0, width: 2, height: 2))
        }
    }

    /// Generates a valid 16-bit mono PCM WAV file (44.1 kHz) so `AVAudioPlayer` plays real audio
    /// inside iOS Simulator without external fixtures.
    private static func makeSineWaveWAV(durationSeconds: Double) -> Data {
        let sampleRate: UInt32 = 16_000
        let channels: UInt16 = 1
        let bitsPerSample: UInt16 = 16
        let sampleCount = Int(Double(sampleRate) * durationSeconds)
        let dataSize = UInt32(sampleCount * Int(channels) * Int(bitsPerSample / 8))
        let byteRate = sampleRate * UInt32(channels) * UInt32(bitsPerSample / 8)
        let blockAlign = channels * (bitsPerSample / 8)
        let riffChunkSize: UInt32 = 36 + dataSize

        var data = Data()
        data.reserveCapacity(44 + Int(dataSize))
        data.append(contentsOf: "RIFF".utf8)
        data.append(contentsOf: withUnsafeBytes(of: riffChunkSize.littleEndian, Array.init))
        data.append(contentsOf: "WAVE".utf8)
        data.append(contentsOf: "fmt ".utf8)
        data.append(contentsOf: withUnsafeBytes(of: UInt32(16).littleEndian, Array.init))
        data.append(contentsOf: withUnsafeBytes(of: UInt16(1).littleEndian, Array.init)) // PCM
        data.append(contentsOf: withUnsafeBytes(of: channels.littleEndian, Array.init))
        data.append(contentsOf: withUnsafeBytes(of: sampleRate.littleEndian, Array.init))
        data.append(contentsOf: withUnsafeBytes(of: byteRate.littleEndian, Array.init))
        data.append(contentsOf: withUnsafeBytes(of: blockAlign.littleEndian, Array.init))
        data.append(contentsOf: withUnsafeBytes(of: bitsPerSample.littleEndian, Array.init))
        data.append(contentsOf: "data".utf8)
        data.append(contentsOf: withUnsafeBytes(of: dataSize.littleEndian, Array.init))

        // Quiet 440 Hz tone
        for index in 0 ..< sampleCount {
            let phase = (2.0 * Double.pi * 440.0 * Double(index)) / Double(sampleRate)
            let sample = Int16(sin(phase) * 1200.0)
            data.append(contentsOf: withUnsafeBytes(of: sample.littleEndian, Array.init))
        }
        return data
    }
}
