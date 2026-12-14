import CubbyAppCore
import CubbyClient
import CubbyGemini
import CubbySync
import Foundation
import Testing

@Suite("Quick Look Staging, Classroom Audio & Cross-Tab Integration (Real Rust Vault)")
struct AudioQuickLookAndCrossTabTests {
    @Test(arguments: ["worksheet.pdf", "lesson.docx", "slides.pptx", "roster.xlsx", "flashcard.png"])
    func `QuickLookPreviewService resolves Vault files preserving exact extensions`(filename: String) throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-ql-ext")
        defer { tempDir.cleanup() }

        let vaultURL = tempDir.url.appendingPathComponent("CubbyVault", isDirectory: true)
        let assetsDir = vaultURL.appendingPathComponent("assets", isDirectory: true)
        try FileManager.default.createDirectory(at: assetsDir, withIntermediateDirectories: true)

        let fileURL = assetsDir.appendingPathComponent(filename)
        try Data("stub-content".utf8).write(to: fileURL)

        let resolved = try QuickLookPreviewService.validateAndResolveFileURL(
            localFilePath: fileURL.path,
            vaultURL: vaultURL,
            expectedFilename: filename
        )
        #expect(resolved.pathExtension == (filename as NSString).pathExtension)
        #expect(FileManager.default.fileExists(atPath: resolved.path))
    }

    @Test func `QuickLookPreviewService rejects path traversal and symlinks escaping private Vault`() throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-ql-escape")
        defer { tempDir.cleanup() }

        let vaultURL = tempDir.url.appendingPathComponent("CubbyVault", isDirectory: true)
        let assetsDir = vaultURL.appendingPathComponent("assets", isDirectory: true)
        try FileManager.default.createDirectory(at: assetsDir, withIntermediateDirectories: true)

        let outsideSecret = tempDir.url.appendingPathComponent("outside-secret.pdf")
        try Data("secret".utf8).write(to: outsideSecret)

        // Direct path traversal (`..`) outside Vault must be rejected.
        let traversalPath = assetsDir.path + "/../../outside-secret.pdf"
        #expect(throws: QuickLookPreviewError.self) {
            _ = try QuickLookPreviewService.validateAndResolveFileURL(
                localFilePath: traversalPath,
                vaultURL: vaultURL
            )
        }

        // Symlink inside `assets/` pointing outside Vault must be rejected.
        let symlinkURL = assetsDir.appendingPathComponent("evil-link.pdf")
        try FileManager.default.createSymbolicLink(at: symlinkURL, withDestinationURL: outsideSecret)
        #expect(throws: QuickLookPreviewError.self) {
            _ = try QuickLookPreviewService.validateAndResolveFileURL(
                localFilePath: symlinkURL.path,
                vaultURL: vaultURL
            )
        }
    }

    @Test func `AudioPlayerStore handles play, pause, interruption (call), Bluetooth route disconnect, and Vault path guard`() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-audio-store")
        defer { tempDir.cleanup() }

        let vaultURL = tempDir.url.appendingPathComponent("CubbyVault", isDirectory: true)
        let assetsDir = vaultURL.appendingPathComponent("assets", isDirectory: true)
        try FileManager.default.createDirectory(at: assetsDir, withIntermediateDirectories: true)

        let songURL = assetsDir.appendingPathComponent("hello-song.mp3")
        try Data([0x49, 0x44, 0x33, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10]).write(to: songURL)

        let outsideAudio = tempDir.url.appendingPathComponent("outside.mp3")
        try Data([0x49, 0x44, 0x33]).write(to: outsideAudio)

        let stubPort = StubAudioPlaybackPort()
        let store = AudioPlayerStore(adapter: stubPort)
        defer { store.stopObserving() }

        #expect(!store.isVisible)
        #expect(!store.isPlaying)

        // Play audio inside Vault -> active playing state.
        store.play(
            assetId: "asset-song-1",
            title: "Hello Morning Song",
            localFilePath: songURL.path,
            vaultURL: vaultURL
        )
        #expect(store.isVisible)
        #expect(store.isPlaying)
        #expect(store.isPlaying(assetId: "asset-song-1"))
        #expect(store.activeTrack?.title == "Hello Morning Song")

        // Simulated phone call interruption -> auto-pauses with `.interruption` reason.
        stubPort.simulateInterruptionBegan()
        let pausedForCall = await waitUntil {
            if case .paused(_, _, _, .interruption) = store.state { return true }
            return false
        }
        #expect(pausedForCall)
        #expect(!store.isPlaying)
        #expect(store.pauseStatusMessage == "Paused — Audio interrupted")

        // Resume then simulate Bluetooth speaker disconnect -> auto-pauses with `.routeChange`.
        store.resume()
        #expect(store.isPlaying)

        stubPort.simulateRouteChangeDisconnected()
        let pausedForRoute = await waitUntil {
            if case .paused(_, _, _, .routeChange) = store.state { return true }
            return false
        }
        #expect(pausedForRoute)
        #expect(!store.isPlaying)
        #expect(store.pauseStatusMessage == "Paused — Output disconnected")

        // Stop dismisses mini-player bar cleanly.
        store.stop()
        #expect(!store.isVisible)
        #expect(store.state == .idle)

        // Attempting to play an audio file outside the private Vault fails closed without calling adapter.
        let playCountBeforeEscape = stubPort.playedTracks.count
        store.play(
            assetId: "asset-escape",
            title: "Escaping Audio",
            localFilePath: outsideAudio.path,
            vaultURL: vaultURL
        )
        #expect(stubPort.playedTracks.count == playCountBeforeEscape)
        if case .failed(let failedTrack, _) = store.state {
            #expect(failedTrack == nil)
        } else {
            Issue.record("Expected .failed state when audio path escapes private Vault")
        }

        // Transient playback failure on a valid Vault file preserves `track` so togglePlayPause() can retry cleanly!
        stubPort.errorToThrowOnPlay = AudioPlaybackAdapterError.initializationFailed("Speaker busy")
        store.play(
            assetId: "asset-song-1",
            title: "Hello Morning Song",
            localFilePath: songURL.path,
            vaultURL: vaultURL
        )
        if case .failed(let retryableTrack, _) = store.state {
            #expect(retryableTrack?.assetId == "asset-song-1")
            #expect(store.activeTrack?.assetId == "asset-song-1")
        } else {
            Issue.record("Expected .failed(track:) preserving track for retry")
        }

        stubPort.errorToThrowOnPlay = nil
        store.togglePlayPause()
        #expect(store.isPlaying(assetId: "asset-song-1"))
    }

    @Test func `AVAudioPlaybackAdapter ignores interruptions and route changes when not actively playing`() {
        let adapter = AVAudioPlaybackAdapter()
        #expect(adapter.state == .idle)

        adapter.handleInterruptionBegan()
        #expect(adapter.state == .idle)

        adapter.handleRouteChangeOldDeviceUnavailable()
        #expect(adapter.state == .idle)
    }

    @Test func `resetVaultForSwitch cancels in-flight refreshes, clears transient store state, and loads fresh GeminiStore`() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-vault-reset")
        defer { tempDir.cleanup() }

        let storage = PrivateVaultStorage(
            baseDirectoryURL: tempDir.url.appendingPathComponent("AppSupport", isDirectory: true)
        )
        let suiteName = "com.cubby.reset.\(UUID().uuidString)"
        let userDefaults = try #require(UserDefaults(suiteName: suiteName))
        defer { userDefaults.removePersistentDomain(forName: suiteName) }

        let env = CubbyAppEnvironment(
            vaultStorage: storage,
            keychainStore: StubOperateKeychainStore(apiKey: "AIza-reset-key"),
            shareStagingStore: nil,
            peerDiscovery: StubOperatePeerDiscovery(),
            backgroundTaskRunner: StubOperateBackgroundRunner(),
            peerGateway: StubOperateSyncGateway(),
            syncPreferences: SyncPreferencesStore(suiteName: suiteName),
            geminiTransport: StubOperateGeminiTransport(),
            pdfRenderer: StubOperatePdfRenderer(),
            audioPlayback: StubAudioPlaybackPort(),
            todayOverride: "2026-04-20"
        )
        defer { env.stopObservingShareStaging() }

        await env.bootstrapIfNeeded()
        let oldClient = try #require(env.client)
        let oldGemini = try #require(env.geminiStore)
        let timetableStore = try #require(env.timetableStore)
        let libraryStore = try #require(env.libraryStore)
        let calendarStore = try #require(env.calendarStore)

        // Seed old-Vault entities and populate transient UI state across all stores.
        try await callRealMCPTool(
            client: oldClient,
            name: "create_theme",
            argumentsJSON: """
                { "name": "Old Theme", "icon": "leaf", "color": "emerald" }
                """
        )
        await libraryStore.load()
        let oldTheme = try #require(libraryStore.themes.first(where: { $0.name == "Old Theme" }))

        let prepStore = try #require(env.prepStore)
        libraryStore.selectedThemeId = oldTheme.id
        await libraryStore.updateSearchQuery("Old")
        prepStore.selectedFilter = .weekday(3)
        prepStore.hideReady = true
        calendarStore.selectedDateISO = "2026-04-22"

        // Start a concurrent refresh, then immediately trigger Vault reset.
        env.scheduleLiveRefresh()
        let reopenedClient = try await env.resetVaultForSwitch()
        let newGemini = try #require(env.geminiStore)

        #expect(ObjectIdentifier(newGemini) != ObjectIdentifier(oldGemini))
        #expect(newGemini.isLoaded)
        #expect(libraryStore.selectedThemeId == nil)
        #expect(libraryStore.searchQuery.isEmpty)
        #expect(libraryStore.searchView == nil)
        #expect(libraryStore.themes.isEmpty)
        #expect(prepStore.selectedFilter == .all)
        #expect(!prepStore.hideReady)
        #expect(calendarStore.selectedDateISO == nil)
        #expect(
            reopenedClient.vaultURL.resolvingSymlinksInPath().path
                == storage.vaultDirectoryURL.resolvingSymlinksInPath().path
        )
    }

    @Test func `Gemini result-card navigation routes to Quick Look, Lesson Detail, and Timetable day; Sync and MCP live-refresh open tabs`() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-env-routing")
        defer { tempDir.cleanup() }

        let storage = PrivateVaultStorage(
            baseDirectoryURL: tempDir.url.appendingPathComponent("AppSupport", isDirectory: true)
        )
        let keychain = StubOperateKeychainStore(
            apiKey: "AIza-test-key",
            pairedCredentials: PairedMacCredentials(
                vaultId: "vault-mac",
                deviceId: "iphone-1",
                peerDeviceId: "mac-1",
                peerName: "Classroom MacBook",
                certFingerprint: "aa:bb:cc",
                bearerToken: "bearer-1",
                lastKnownHost: "192.168.1.50",
                lastKnownPort: 41234
            )
        )
        let peerDiscovery = StubOperatePeerDiscovery()
        let syncGateway = StubOperateSyncGateway()
        let geminiTransport = StubOperateGeminiTransport()
        let pdfRenderer = StubOperatePdfRenderer()
        let audioPort = StubAudioPlaybackPort()

        let suiteName = "com.cubby.test.\(UUID().uuidString)"
        let userDefaults = try #require(UserDefaults(suiteName: suiteName))
        defer { userDefaults.removePersistentDomain(forName: suiteName) }
        let syncPrefs = SyncPreferencesStore(suiteName: suiteName)

        let env = CubbyAppEnvironment(
            vaultStorage: storage,
            keychainStore: keychain,
            shareStagingStore: nil,
            peerDiscovery: peerDiscovery,
            backgroundTaskRunner: StubOperateBackgroundRunner(),
            peerGateway: syncGateway,
            syncPreferences: syncPrefs,
            geminiTransport: geminiTransport,
            pdfRenderer: pdfRenderer,
            audioPlayback: audioPort,
            todayOverride: "2026-04-20"
        )
        defer { env.stopObservingShareStaging() }

        // Boot must NOT start NWBrowser before didBecomeActive!
        await env.bootstrapIfNeeded()
        #expect(env.selectedTab == .plan)
        #expect(env.selectedPlanSegment == .timetable)
        #expect(peerDiscovery.startCount == 0)

        // didBecomeActive starts NWBrowser; didEnterBackground stops it.
        await env.handleDidBecomeActive()
        #expect(peerDiscovery.startCount == 1)

        env.handleDidEnterBackground()
        let didStopDiscovery = await waitUntil { peerDiscovery.terminationCount >= 1 }
        #expect(didStopDiscovery)

        let client = try #require(env.client)
        let geminiStore = try #require(env.geminiStore)
        let timetableStore = try #require(env.timetableStore)
        let libraryStore = try #require(env.libraryStore)
        let calendarStore = try #require(env.calendarStore)
        let syncStore = try #require(env.syncStore)

        // Seed Timetable row so Gemini can create a Lesson + PDF Asset and we can verify live refresh!
        try await callRealMCPTool(
            client: client,
            name: "manage_timetable_week",
            argumentsJSON: """
                {
                  "week_date": "2026-04-20",
                  "action": "upsert_row",
                  "start_time": "09:00",
                  "default_label": "Morning Circle"
                }
                """
        )

        // Drive a real Gemini turn creating a Lesson + A4 PDF Asset -> must auto-refresh LibraryStore & pending edit count!
        geminiTransport.enqueueTurn([
            .functionCall(
                GeminiFunctionCall(
                    id: "call-1",
                    name: "create_lesson",
                    argumentsJSON: """
                        {
                          "title": "Rainbow Color Hunt",
                          "aims_markdown": "Find objects matching each color.",
                          "props": ["Color cards"]
                        }
                        """
                )
            ),
            .functionCall(
                GeminiFunctionCall(
                    id: "call-2",
                    name: GeminiMCPHost.renderHTMLToPDFAssetToolName,
                    argumentsJSON: """
                        {
                          "title": "Rainbow Hunt Sheet",
                          "html": "<h1>Rainbow Hunt</h1>",
                          "filename": "rainbow-hunt.pdf",
                          "notes_markdown": "Print 1 per child."
                        }
                        """
                )
            ),
            .completed(finishReason: "STOP"),
        ])
        geminiTransport.enqueueTurn([
            .textDelta("Created Rainbow Color Hunt and your worksheet!"),
            .completed(finishReason: "STOP"),
        ])

        env.selectedTab = .gemini
        await geminiStore.load()
        await geminiStore.sendPrompt("Make a Rainbow Color Hunt lesson and save a printable PDF to the Vault.")

        // Verify LibraryStore & SyncStore live-refreshed automatically after Gemini MCP writes!
        let libraryRefreshedAfterGemini = await waitUntil {
            libraryStore.lessons.contains { $0.title == "Rainbow Color Hunt" }
                && libraryStore.standaloneAssets.contains { $0.title == "Rainbow Hunt Sheet" }
                && syncStore.pendingUnsyncedEditCount > 0
        }
        #expect(libraryRefreshedAfterGemini)

        let createdLesson = try #require(
            libraryStore.lessons.first(where: { $0.title == "Rainbow Color Hunt" })
        )
        let createdPDF = try #require(
            libraryStore.standaloneAssets.first(where: { $0.title == "Rainbow Hunt Sheet" })
        )

        // 1. Gemini result card `.openAssetQuickLook` presents offline Quick Look with `.pdf` URL!
        await env.handleGeminiNavigation(.openAssetQuickLook(assetId: createdPDF.id))
        let previewURL = try #require(env.quickLookStore.activePreviewURL)
        #expect(previewURL.pathExtension == "pdf")
        env.quickLookStore.dismiss()

        // 2. Gemini result card `.openLesson` presents Lesson Detail!
        await env.handleGeminiNavigation(.openLesson(lessonId: createdLesson.id))
        #expect(env.presentedLessonId == createdLesson.id)

        // 3. Gemini result card `.openTimetableDay` switches to Plan -> Timetable and loads that exact day!
        await env.handleGeminiNavigation(.openTimetableDay(isoDate: "2026-04-22"))
        #expect(env.selectedTab == .plan)
        #expect(env.selectedPlanSegment == .timetable)
        #expect(timetableStore.todayView?.date == "2026-04-22")

        // 4. Post-Sync live refresh: simulate MacBook pushing a new Calendar Todo during sync!
        let realVaultId = try await client.syncStatus().vaultId
        let updatedCreds = PairedMacCredentials(
            vaultId: realVaultId,
            deviceId: "iphone-1",
            peerDeviceId: "mac-1",
            peerName: "Classroom MacBook",
            certFingerprint: "aa:bb:cc",
            bearerToken: "bearer-1",
            lastKnownHost: "192.168.1.50",
            lastKnownPort: 41234
        )
        try keychain.writePairedMacCredentials(updatedCreds)
        await syncStore.refreshLocalState()

        syncGateway.setSyncHook { activeClient, config in
            _ = try await activeClient.createCalendarTodo(
                CreateMobileTodoInput(
                    title: "Synced from MacBook: Order laminating pouches",
                    notes: nil,
                    dueDate: "2026-04-21",
                    eventId: nil
                )
            )
            return SyncSummary(
                didBootstrap: false,
                vaultId: config.expectedVaultId ?? realVaultId,
                serverDeviceId: "mac-1",
                serverDeviceName: "Classroom MacBook",
                pushedOps: 0,
                pulledOps: 1,
                uploadedBlobs: 0,
                downloadedBlobs: 0,
                noteConflictsMerged: 0,
                prepUnionsMerged: 0,
                oversizedInboxWarnings: []
            )
        }

        await syncStore.syncNow()

        let calendarRefreshedAfterSync = await waitUntil {
            calendarStore.activeTodos.contains {
                $0.title == "Synced from MacBook: Order laminating pouches"
            }
        }
        #expect(calendarRefreshedAfterSync)
    }
}
