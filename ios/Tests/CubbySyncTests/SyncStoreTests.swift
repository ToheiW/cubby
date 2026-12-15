import CubbyClient
import CubbySync
import Foundation
import os
import Testing

@Suite("SyncStore State Machine, Discovery, Pairing, Settings & Real CubbyClient")
struct SyncStoreTests {
    private func makeFixture(
        prefix: String,
        discovery: ScriptedPeerDiscoveryPort = ScriptedPeerDiscoveryPort(),
        keychain: StubKeychainStore = StubKeychainStore(),
        backgroundRunner: StubBackgroundSyncTaskRunner = StubBackgroundSyncTaskRunner(),
        gateway: ScriptedSyncPeerGateway = ScriptedSyncPeerGateway(),
        completionNoticeDuration: Duration = .seconds(4)
    ) async throws -> (
        tempDir: SyncTestTempDirectory,
        storage: PrivateVaultStorage,
        store: SyncStore,
        suiteName: String
    ) {
        let tempDir = try SyncTestTempDirectory(prefix: prefix)
        let storage = PrivateVaultStorage(baseDirectoryURL: tempDir.url)
        let client = try await CubbyClient.openPrivateVault(storage: storage)
        let suiteName = "com.cubby.sync.test.\(UUID().uuidString)"
        let preferences = SyncPreferencesStore(suiteName: suiteName)

        let store = SyncStore(
            client: client,
            keychainStore: keychain,
            peerDiscovery: discovery,
            backgroundTaskRunner: backgroundRunner,
            peerGateway: gateway,
            preferences: preferences,
            discoveryWaitingTimeout: .milliseconds(50),
            completionNoticeDuration: completionNoticeDuration,
            resetLocalVault: {
                let freshURL = try await storage.resetVaultDirectory()
                return try await CubbyClient.openOrCreate(at: freshURL)
            }
        )
        return (tempDir, storage, store, suiteName)
    }

    private func cleanupFixture(tempDir: SyncTestTempDirectory, suiteName: String) {
        UserDefaults.standard.removePersistentDomain(forName: suiteName)
        tempDir.cleanup()
    }

    private func waitFor(
        timeout: Duration = .seconds(3),
        condition: @MainActor () -> Bool
    ) async {
        let clock = ContinuousClock()
        let deadline = clock.now + timeout
        while clock.now < deadline {
            if condition() { return }
            try? await Task.sleep(for: .milliseconds(15))
        }
    }

    @Test func `detects matching paired MacBook nearby, ignores other Vaults, and clears on removal`() async throws {
        let discovery = ScriptedPeerDiscoveryPort()
        let keychain = StubKeychainStore()
        try keychain.writePairedMacCredentials(
            PairedMacCredentials(
                vaultId: "vault-paired",
                deviceId: "ios-1",
                peerDeviceId: "mac-1",
                peerName: "Classroom MacBook",
                certFingerprint: "sha256:paired",
                bearerToken: "token-1"
            )
        )

        let (tempDir, _, store, suiteName) = try await makeFixture(
            prefix: "sync-discovery",
            discovery: discovery,
            keychain: keychain
        )
        defer {
            store.stopBrowsing()
            cleanupFixture(tempDir: tempDir, suiteName: suiteName)
        }

        store.startBrowsingAfterBecomeActive()
        #expect(store.state == .browsing)

        // Different teacher's MacBook must not light up the Emerald pill for our paired Vault.
        discovery.emit(
            .peerAvailable(
                DiscoveredPeer(
                    id: "other-mac",
                    deviceName: "Other Teacher Mac",
                    host: "192.168.1.90",
                    port: 44123,
                    vaultId: "vault-other",
                    certFingerprint: "sha256:other"
                )
            )
        )
        try await Task.sleep(for: .milliseconds(25))
        #expect(!store.isPairedMacNearby)
        #expect(store.nearbyPeer == nil)

        // Matching paired MacBook lights up Emerald nearby presence.
        let matchingPeer = DiscoveredPeer(
            id: "my-mac",
            deviceName: "Classroom MacBook",
            host: "192.168.1.42",
            port: 44123,
            vaultId: "vault-paired",
            certFingerprint: "sha256:paired"
        )
        discovery.emit(.peerAvailable(matchingPeer))
        await waitFor { store.isPairedMacNearby }
        #expect(store.isPairedMacNearby)
        #expect(store.nearbyPeer == matchingPeer)

        // Removing the peer turns off nearby presence.
        discovery.emit(.peerRemoved(id: "my-mac"))
        await waitFor { !store.isPairedMacNearby }
        #expect(!store.isPairedMacNearby)
        #expect(store.nearbyPeer == nil)
    }

    @Test func `waiting timeout transitions to Local Network and school Wi-Fi QR recovery guidance`() async throws {
        let discovery = ScriptedPeerDiscoveryPort()
        let (tempDir, _, store, suiteName) = try await makeFixture(
            prefix: "sync-waiting",
            discovery: discovery
        )
        defer {
            store.stopBrowsing()
            cleanupFixture(tempDir: tempDir, suiteName: suiteName)
        }

        store.startBrowsingAfterBecomeActive()
        discovery.emit(.waiting(.waitingTimeout))
        await waitFor {
            if case .failed = store.state { return true }
            return false
        }

        guard case .failed(let failure) = store.state else {
            Issue.record("Expected .failed(.discoveryTimeout), got \(store.state)")
            return
        }
        #expect(failure.kind == .discoveryTimeout)
        #expect(store.discoveryGuidance == .waitingTimeout)
        #expect(store.discoveryGuidance?.recommendsQRReconnect == true)

        // Finding a peer later clears the recovery hint and returns to .browsing.
        discovery.emit(
            .peerAvailable(
                DiscoveredPeer(
                    id: "mac-1",
                    deviceName: "MacBook",
                    host: "192.168.1.42",
                    port: 44123,
                    vaultId: "vault-1",
                    certFingerprint: "sha256:1"
                )
            )
        )
        await waitFor { store.state == .browsing && store.discoveryGuidance == nil }
        #expect(store.discoveryGuidance == nil)
        #expect(store.state == .browsing)
    }

    @Test func `syncNow transitions through connecting, syncing progress, guards reentrancy, and notifies tabs`() async throws {
        let discovery = ScriptedPeerDiscoveryPort()
        let keychain = StubKeychainStore()
        let backgroundRunner = StubBackgroundSyncTaskRunner()
        let syncStarted = OSAllocatedUnfairLock(initialState: false)
        let releaseSync = OSAllocatedUnfairLock(initialState: false)

        try keychain.writePairedMacCredentials(
            PairedMacCredentials(
                vaultId: "vault-live",
                deviceId: "ios-1",
                peerDeviceId: "mac-1",
                peerName: "Scott's MacBook",
                certFingerprint: "sha256:pinned",
                bearerToken: "secret-token",
                lastKnownHost: "192.168.1.42",
                lastKnownPort: 44123
            )
        )

        let gateway = ScriptedSyncPeerGateway(syncHandler: { config, _, onProgress in
            syncStarted.withLock { $0 = true }
            onProgress?(
                SyncProgress(
                    phase: .downloadingBlobs,
                    completedFiles: 2,
                    totalFiles: 5,
                    transferredBytes: 4_096,
                    totalBytes: 10_240,
                    currentItem: "flashcards.pdf"
                )
            )
            while !releaseSync.withLock({ $0 }) {
                try? await Task.sleep(for: .milliseconds(5))
            }
            return SyncSummary(
                didBootstrap: false,
                vaultId: config.expectedVaultId ?? "vault-live",
                serverDeviceId: "mac-1",
                serverDeviceName: "Scott's MacBook",
                pushedOps: 2,
                pulledOps: 3,
                uploadedBlobs: 1,
                downloadedBlobs: 2,
                noteConflictsMerged: 0,
                prepUnionsMerged: 0,
                oversizedInboxWarnings: []
            )
        })

        let (tempDir, _, store, suiteName) = try await makeFixture(
            prefix: "sync-transitions",
            discovery: discovery,
            keychain: keychain,
            backgroundRunner: backgroundRunner,
            gateway: gateway
        )
        defer {
            store.stopBrowsing()
            cleanupFixture(tempDir: tempDir, suiteName: suiteName)
        }

        var didNotifyVaultSyncCount = 0
        store.onVaultDidSync = { didNotifyVaultSyncCount += 1 }
        store.startBrowsingAfterBecomeActive()

        let firstSync = Task { await store.syncNow() }

        for _ in 0..<60 where !syncStarted.withLock({ $0 }) {
            try await Task.sleep(for: .milliseconds(5))
        }
        try await Task.sleep(for: .milliseconds(15))

        // Verify determinate progress state (`2 / 5 files`) while in flight.
        if case .syncing(let progress) = store.state {
            #expect(progress.filesLabel == "2 / 5 files")
            #expect(progress.fractionCompleted == 0.4)
        } else {
            Issue.record("Expected .syncing progress state, got \(store.state)")
        }

        // Duplicate tap while syncing must be ignored by reentrancy guard.
        await store.syncNow()
        #expect(gateway.syncConfigs.count == 1)

        releaseSync.withLock { $0 = true }
        await firstSync.value

        #expect(store.state == .browsing)
        #expect(store.lastCompletion?.summaryText == "Synced · 5 edits, 3 files")
        #expect(didNotifyVaultSyncCount == 1)
        #expect(backgroundRunner.startedNames == ["CubbyPeerSync"])
        #expect(backgroundRunner.completedCount == 1)
    }

    @Test func `pendingUnsyncedEditCount tracks real local Vault mutations via CubbyClient`() async throws {
        let (tempDir, _, store, suiteName) = try await makeFixture(prefix: "sync-badge")
        defer { cleanupFixture(tempDir: tempDir, suiteName: suiteName) }

        await store.refreshLocalState()
        let initialCount = store.pendingUnsyncedEditCount

        _ = try await store.client.createCalendarTodo(
            CreateMobileTodoInput(
                title: "Laminate animal cards",
                notes: nil,
                dueDate: "2026-03-20",
                eventId: nil
            )
        )
        _ = try await store.client.createCalendarEvent(
            CreateMobileEventInput(
                title: "Parent Open Day",
                startDate: "2026-03-22",
                endDate: nil,
                startTime: "10:00",
                endTime: "12:00",
                color: "emerald",
                notes: nil
            )
        )

        await store.refreshLocalState()
        #expect(store.pendingUnsyncedEditCount >= initialCount + 2)
    }

    @Test func `autoSyncWhenNearby defaults to off and triggers once when opted in`() async throws {
        let discovery = ScriptedPeerDiscoveryPort()
        let keychain = StubKeychainStore()
        let gateway = ScriptedSyncPeerGateway()

        try keychain.writePairedMacCredentials(
            PairedMacCredentials(
                vaultId: "vault-auto",
                deviceId: "ios-1",
                peerDeviceId: "mac-1",
                peerName: "MacBook",
                certFingerprint: "sha256:auto",
                bearerToken: "token-auto"
            )
        )

        let (tempDir, _, store, suiteName) = try await makeFixture(
            prefix: "sync-autosync",
            discovery: discovery,
            keychain: keychain,
            gateway: gateway
        )
        defer {
            store.stopBrowsing()
            cleanupFixture(tempDir: tempDir, suiteName: suiteName)
        }

        // Strictly off by default.
        #expect(!store.autoSyncWhenNearby)
        #expect(!store.preferences.autoSyncWhenNearby)

        store.startBrowsingAfterBecomeActive()
        discovery.emit(
            .peerAvailable(
                DiscoveredPeer(
                    id: "mac-1",
                    deviceName: "MacBook",
                    host: "192.168.1.42",
                    port: 44123,
                    vaultId: "vault-auto",
                    certFingerprint: "sha256:auto"
                )
            )
        )
        await waitFor { store.isPairedMacNearby }
        #expect(store.isPairedMacNearby)
        #expect(gateway.syncConfigs.isEmpty)

        // Opting in persists preference and triggers automatic sync once while MacBook is nearby.
        store.autoSyncWhenNearby = true
        #expect(store.preferences.autoSyncWhenNearby)
        await waitFor { !gateway.syncConfigs.isEmpty }
        #expect(gateway.syncConfigs.count == 1)
    }

    @Test func `propagates oversized Inbox warning above 250 MB and supports dismissal`() async throws {
        let keychain = StubKeychainStore()
        try keychain.writePairedMacCredentials(
            PairedMacCredentials(
                vaultId: "vault-inbox",
                deviceId: "ios-1",
                peerDeviceId: "mac-1",
                peerName: "MacBook",
                certFingerprint: "sha256:inbox",
                bearerToken: "token-inbox",
                lastKnownHost: "192.168.1.42",
                lastKnownPort: 44123
            )
        )

        let warning = MobileOversizedInboxWarning(
            relativePath: "large-recording.mov",
            sizeBytes: 310 * 1024 * 1024,
            thresholdBytes: OversizedInboxBanner.defaultThresholdBytes
        )
        let gateway = ScriptedSyncPeerGateway(syncHandler: { config, _, _ in
            SyncSummary(
                didBootstrap: false,
                vaultId: config.expectedVaultId ?? "vault-inbox",
                serverDeviceId: "mac-1",
                serverDeviceName: "MacBook",
                pushedOps: 0,
                pulledOps: 0,
                uploadedBlobs: 0,
                downloadedBlobs: 0,
                noteConflictsMerged: 0,
                prepUnionsMerged: 0,
                oversizedInboxWarnings: [warning]
            )
        })

        let (tempDir, _, store, suiteName) = try await makeFixture(
            prefix: "sync-oversized",
            keychain: keychain,
            gateway: gateway
        )
        defer { cleanupFixture(tempDir: tempDir, suiteName: suiteName) }

        await store.syncNow()

        let banner = try #require(store.oversizedInboxBanner)
        #expect(banner.warnings == [warning])
        #expect(banner.totalBytes == 310 * 1024 * 1024)

        store.dismissOversizedInboxBanner()
        #expect(store.oversizedInboxBanner == nil)
    }

    @Test func `pairAndBootstrap falls back from unreachable LAN IP to Tailscale IP and saves Keychain credentials`() async throws {
        let keychain = StubKeychainStore()
        let gateway = ScriptedSyncPeerGateway(pairHandler: { host, _, certFingerprint, _, _, _ in
            if host == "192.168.1.42" {
                throw CubbyFfiError.Network(message: "School Wi-Fi blocked LAN peer-to-peer")
            }
            return MobilePairResult(
                protocolVersion: 1,
                bearerToken: "tailscale-bearer-token",
                vaultId: "vault-school-1",
                serverDeviceId: "mac-school-1",
                serverDeviceName: "School MacBook",
                certFingerprint: certFingerprint
            )
        })

        let (tempDir, _, store, suiteName) = try await makeFixture(
            prefix: "sync-pair-tailscale",
            keychain: keychain,
            gateway: gateway
        )
        defer { cleanupFixture(tempDir: tempDir, suiteName: suiteName) }

        let qrPayload = SyncQRPayload(
            host: "192.168.1.42",
            port: 44123,
            vaultId: "vault-school-1",
            certFingerprint: "sha256:schoolpin",
            pairingCode: "555-888",
            fallbackHosts: ["100.77.88.99"]
        )

        try await store.pairAndBootstrap(using: qrPayload)

        #expect(gateway.pairCallHosts == ["192.168.1.42", "100.77.88.99"])
        #expect(gateway.syncConfigs.count == 1)
        #expect(gateway.syncConfigs.first?.host == "100.77.88.99")
        // Initial bootstrap passes expectedVaultId == paired vaultId so handshake verifies Vault identity.
        #expect(gateway.syncConfigs.first?.expectedVaultId == "vault-school-1")

        let savedCreds = try #require(try keychain.readPairedMacCredentials())
        #expect(savedCreds.vaultId == "vault-school-1")
        #expect(savedCreds.bearerToken == "tailscale-bearer-token")
        #expect(savedCreds.certFingerprint == "sha256:schoolpin")
        #expect(savedCreds.lastKnownHost == "100.77.88.99")

        // School Wi-Fi reconnect with a mismatched vaultId must refuse cross-Vault mixing.
        let wrongVaultPayload = SyncQRPayload(
            host: "100.77.88.99",
            port: 44123,
            vaultId: "vault-other-999",
            certFingerprint: "sha256:other",
            pairingCode: "123-456"
        )
        await #expect(throws: CubbyFfiError.self) {
            try await store.reconnectAndSync(using: wrongVaultPayload)
        }
        if case .failed(let failure) = store.state {
            #expect(failure.kind == .vaultMismatch)
        } else {
            Issue.record("Expected .failed(.vaultMismatch), got \(store.state)")
        }
    }

    @Test func `Unpair and Switch Vault gates on unsynced local edits, preserves Gemini key, and resets local Vault`() async throws {
        let keychain = StubKeychainStore()
        try keychain.writeGeminiAPIKey("AIza-keep-me")
        try keychain.writePairedMacCredentials(
            PairedMacCredentials(
                vaultId: "vault-old",
                deviceId: "ios-1",
                peerDeviceId: "mac-old",
                peerName: "Old MacBook",
                certFingerprint: "sha256:old",
                bearerToken: "token-old"
            )
        )

        let (tempDir, _, store, suiteName) = try await makeFixture(
            prefix: "sync-unpair",
            keychain: keychain
        )
        defer { cleanupFixture(tempDir: tempDir, suiteName: suiteName) }

        var resetCallbackCount = 0
        store.onVaultDidReset = { resetCallbackCount += 1 }

        let oldVaultId = try await store.client.syncStatus().vaultId

        // Create a real local edit so pendingUnsyncedEditCount > 0.
        _ = try await store.client.createCalendarTodo(
            CreateMobileTodoInput(
                title: "Unsynced lesson prep",
                notes: nil,
                dueDate: nil,
                eventId: nil
            )
        )

        // First request must gate on explicit confirmation without touching Keychain or Vault.
        await store.requestUnpairAndSwitchVault()
        guard case .awaitingConfirmation(let unsyncedCount) = store.unpairState else {
            Issue.record("Expected .awaitingConfirmation, got \(store.unpairState)")
            return
        }
        #expect(unsyncedCount >= 1)
        #expect(try keychain.readPairedMacCredentials() != nil)
        #expect(try await store.client.syncStatus().vaultId == oldVaultId)

        // Cancelling leaves everything intact.
        store.cancelUnpairRequest()
        #expect(store.unpairState == .idle)
        #expect(try keychain.readPairedMacCredentials() != nil)

        // Confirming clears paired credentials, preserves Gemini key, and resets local private Vault.
        try await store.confirmUnpairAndSwitchVault()
        #expect(store.unpairState == .idle)
        #expect(!store.isPaired)
        #expect(try keychain.readPairedMacCredentials() == nil)
        #expect(try keychain.readGeminiAPIKey() == "AIza-keep-me")
        #expect(store.isGeminiAPIKeyConfigured)
        #expect(resetCallbackCount == 1)

        let newStatus = try await store.client.syncStatus()
        #expect(newStatus.vaultId != oldVaultId)
        #expect(store.pendingUnsyncedEditCount == 0)
    }

    @Test func `background expiration handler cancels CubbySyncCancellation cleanly`() async throws {
        let keychain = StubKeychainStore()
        let backgroundRunner = StubBackgroundSyncTaskRunner()
        let syncEntered = OSAllocatedUnfairLock(initialState: false)
        let observedCancelled = OSAllocatedUnfairLock(initialState: false)

        try keychain.writePairedMacCredentials(
            PairedMacCredentials(
                vaultId: "vault-bg",
                deviceId: "ios-1",
                peerDeviceId: "mac-1",
                peerName: "MacBook",
                certFingerprint: "sha256:bg",
                bearerToken: "token-bg",
                lastKnownHost: "192.168.1.42",
                lastKnownPort: 44123
            )
        )

        let gateway = ScriptedSyncPeerGateway(syncHandler: { _, cancellation, _ in
            syncEntered.withLock { $0 = true }
            for _ in 0..<200 {
                if cancellation?.isCancelled == true {
                    observedCancelled.withLock { $0 = true }
                    throw CubbyFfiError.Cancelled(message: "Background task expired")
                }
                try? await Task.sleep(for: .milliseconds(5))
            }
            throw CubbyFfiError.Internal(message: "Timed out waiting for expiration")
        })

        let (tempDir, _, store, suiteName) = try await makeFixture(
            prefix: "sync-bg-cancel",
            keychain: keychain,
            backgroundRunner: backgroundRunner,
            gateway: gateway
        )
        defer { cleanupFixture(tempDir: tempDir, suiteName: suiteName) }

        let syncTask = Task { await store.syncNow() }
        for _ in 0..<60 where !syncEntered.withLock({ $0 }) {
            try await Task.sleep(for: .milliseconds(5))
        }

        // Simulate iOS background task expiration firing expirationHandler.
        backgroundRunner.simulateExpiration()
        await syncTask.value

        #expect(observedCancelled.withLock { $0 })
        #expect(backgroundRunner.completedCount == 1)
        if case .failed(let failure) = store.state {
            #expect(failure.kind == .cancelled)
        } else {
            Issue.record("Expected .failed(.cancelled), got \(store.state)")
        }
    }

    @Test func `optional Gemini API key management saves and clears cleanly via KeychainStore`() async throws {
        let keychain = StubKeychainStore()
        let (tempDir, _, store, suiteName) = try await makeFixture(
            prefix: "sync-gemini-key",
            keychain: keychain
        )
        defer { cleanupFixture(tempDir: tempDir, suiteName: suiteName) }

        #expect(!store.isGeminiAPIKeyConfigured)
        try store.saveGeminiAPIKey("  AIza-teacher-key  ")
        #expect(store.isGeminiAPIKeyConfigured)
        #expect(try keychain.readGeminiAPIKey() == "AIza-teacher-key")

        try store.clearGeminiAPIKey()
        #expect(!store.isGeminiAPIKeyConfigured)
        #expect(try keychain.readGeminiAPIKey() == nil)
    }

    @Test func `completion confirmation auto-dismisses after completionNoticeDuration even while MacBook is nearby`() async throws {
        let discovery = ScriptedPeerDiscoveryPort()
        let keychain = StubKeychainStore()
        try keychain.writePairedMacCredentials(
            PairedMacCredentials(
                vaultId: "vault-complete",
                deviceId: "ios-1",
                peerDeviceId: "mac-1",
                peerName: "MacBook",
                certFingerprint: "sha256:complete",
                bearerToken: "token-complete",
                lastKnownHost: "192.168.1.42",
                lastKnownPort: 44123
            )
        )

        let (tempDir, _, store, suiteName) = try await makeFixture(
            prefix: "sync-complete-dismiss",
            discovery: discovery,
            keychain: keychain,
            completionNoticeDuration: .milliseconds(250)
        )
        defer {
            store.stopBrowsing()
            cleanupFixture(tempDir: tempDir, suiteName: suiteName)
        }

        store.startBrowsingAfterBecomeActive()
        discovery.emit(
            .peerAvailable(
                DiscoveredPeer(
                    id: "mac-1",
                    deviceName: "MacBook",
                    host: "192.168.1.42",
                    port: 44123,
                    vaultId: "vault-complete",
                    certFingerprint: "sha256:complete"
                )
            )
        )
        await waitFor { store.isPairedMacNearby }
        #expect(store.isPairedMacNearby)

        await store.syncNow()
        #expect(store.lastCompletion != nil)

        await waitFor { store.lastCompletion == nil }
        #expect(store.lastCompletion == nil)
    }

    @Test func `pairAndBootstrap rolls back Keychain credentials when bootstrap fails with VaultMismatch`() async throws {
        let keychain = StubKeychainStore()
        let gateway = ScriptedSyncPeerGateway(syncHandler: { _, _, _ in
            throw CubbyFfiError.VaultMismatch(message: "Local Vault has different vault_id")
        })

        let (tempDir, _, store, suiteName) = try await makeFixture(
            prefix: "sync-rollback",
            keychain: keychain,
            gateway: gateway
        )
        defer { cleanupFixture(tempDir: tempDir, suiteName: suiteName) }

        let payload = SyncQRPayload(
            host: "192.168.1.42",
            port: 44123,
            vaultId: "vault-mac-1",
            certFingerprint: "sha256:pin",
            pairingCode: "999-111"
        )

        await #expect(throws: CubbyFfiError.VaultMismatch(message: "Local Vault has different vault_id")) {
            try await store.pairAndBootstrap(using: payload)
        }

        #expect(try keychain.readPairedMacCredentials() == nil)
        #expect(store.pairedCredentials == nil)
        if case .failed(let failure) = store.state {
            #expect(failure.kind == .vaultMismatch)
        } else {
            Issue.record("Expected .failed(.vaultMismatch), got \(store.state)")
        }
    }

    @Test func `reconnectAndSync preserves exact TlsPinMismatch and rejects concurrent calls while busy`() async throws {
        let keychain = StubKeychainStore()
        try keychain.writePairedMacCredentials(
            PairedMacCredentials(
                vaultId: "vault-pin",
                deviceId: "ios-1",
                peerDeviceId: "mac-1",
                peerName: "MacBook",
                certFingerprint: "sha256:pinned",
                bearerToken: "token-pin",
                lastKnownHost: "192.168.1.42",
                lastKnownPort: 44123
            )
        )

        let pinError = CubbyFfiError.TlsPinMismatch(message: "Certificate pin mismatch")
        let gateway = ScriptedSyncPeerGateway(syncHandler: { _, _, _ in
            throw pinError
        })

        let (tempDir, _, store, suiteName) = try await makeFixture(
            prefix: "sync-pin-error",
            keychain: keychain,
            gateway: gateway
        )
        defer { cleanupFixture(tempDir: tempDir, suiteName: suiteName) }

        let payload = SyncQRPayload(
            host: "100.64.0.10",
            port: 44123,
            vaultId: "vault-pin",
            certFingerprint: "sha256:pinned",
            pairingCode: "222-333"
        )

        await #expect(throws: pinError) {
            try await store.reconnectAndSync(using: payload)
        }

        // Now verify reconnectAndSync / pairAndBootstrap throw instead of silently succeeding while busy.
        let entered = OSAllocatedUnfairLock(initialState: false)
        let release = OSAllocatedUnfairLock(initialState: false)
        gateway.setSyncHandler { config, _, _ in
            entered.withLock { $0 = true }
            while !release.withLock({ $0 }) {
                try? await Task.sleep(for: .milliseconds(5))
            }
            return SyncSummary(
                didBootstrap: false,
                vaultId: config.expectedVaultId ?? "vault-pin",
                serverDeviceId: "mac-1",
                serverDeviceName: "MacBook",
                pushedOps: 0,
                pulledOps: 0,
                uploadedBlobs: 0,
                downloadedBlobs: 0,
                noteConflictsMerged: 0,
                prepUnionsMerged: 0,
                oversizedInboxWarnings: []
            )
        }

        let activeSync = Task { await store.syncNow() }
        for _ in 0..<50 where !entered.withLock({ $0 }) {
            try await Task.sleep(for: .milliseconds(5))
        }

        await #expect(throws: CubbyFfiError.self) {
            try await store.reconnectAndSync(using: payload)
        }

        release.withLock { $0 = true }
        await activeSync.value
    }

    @Test func `requestUnpairAndSwitchVault fails closed without wiping Keychain or Vault if syncStatus fails`() async throws {
        let keychain = StubKeychainStore()
        try keychain.writePairedMacCredentials(
            PairedMacCredentials(
                vaultId: "vault-failclosed",
                deviceId: "ios-1",
                peerDeviceId: "mac-1",
                peerName: "MacBook",
                certFingerprint: "sha256:fc",
                bearerToken: "token-fc"
            )
        )

        let (tempDir, storage, store, suiteName) = try await makeFixture(
            prefix: "sync-failclosed",
            keychain: keychain
        )
        defer { cleanupFixture(tempDir: tempDir, suiteName: suiteName) }

        // Replace vault.db with a directory so real Rust CubbyClient.syncStatus() fails.
        let fm = FileManager.default
        try fm.removeItem(at: storage.vaultDatabaseURL)
        try fm.createDirectory(at: storage.vaultDatabaseURL, withIntermediateDirectories: true)

        await store.requestUnpairAndSwitchVault()

        // Must fail closed: Keychain credentials stay intact and Vault directory is NOT wiped.
        #expect(store.unpairState == .idle)
        #expect(try keychain.readPairedMacCredentials() != nil)
        #expect(fm.fileExists(atPath: storage.vaultDatabaseURL.path))
        if case .failed = store.state {
            // Expected failure state surfaced to user.
        } else {
            Issue.record("Expected .failed state when syncStatus fails, got \(store.state)")
        }
    }

    @Test func `syncNow strips interface scope from peer host and falls back to lastKnownHost on network error`() async throws {
        let discovery = ScriptedPeerDiscoveryPort()
        let keychain = StubKeychainStore()
        try keychain.writePairedMacCredentials(
            PairedMacCredentials(
                vaultId: "vault-scope",
                deviceId: "ios-1",
                peerDeviceId: "mac-1",
                peerName: "Scott's MacBook",
                certFingerprint: "sha256:scope",
                bearerToken: "token-scope",
                lastKnownHost: "100.77.88.99",
                lastKnownPort: 41000
            )
        )

        let attemptedEndpoints = OSAllocatedUnfairLock(initialState: [(String, UInt16)]())
        let gateway = ScriptedSyncPeerGateway(syncHandler: { config, _, _ in
            attemptedEndpoints.withLock { $0.append((config.host, config.port)) }
            if config.host == "192.168.2.121" {
                throw CubbyFfiError.Network(message: "LAN host unreachable")
            }
            return SyncSummary(
                didBootstrap: false,
                vaultId: "vault-scope",
                serverDeviceId: "mac-1",
                serverDeviceName: "Scott's MacBook",
                pushedOps: 0,
                pulledOps: 0,
                uploadedBlobs: 0,
                downloadedBlobs: 0,
                noteConflictsMerged: 0,
                prepUnionsMerged: 0,
                oversizedInboxWarnings: []
            )
        })

        let (tempDir, _, store, suiteName) = try await makeFixture(
            prefix: "sync-scope-fallback",
            discovery: discovery,
            keychain: keychain,
            gateway: gateway
        )
        defer {
            store.stopBrowsing()
            cleanupFixture(tempDir: tempDir, suiteName: suiteName)
        }

        store.startBrowsingAfterBecomeActive()
        discovery.emit(
            .peerAvailable(
                DiscoveredPeer(
                    id: "mac-bonjour",
                    deviceName: "Scott's MacBook",
                    host: "192.168.2.121%en0",
                    port: 57640,
                    vaultId: "vault-scope",
                    certFingerprint: "sha256:scope"
                )
            )
        )
        await waitFor { store.isPairedMacNearby }

        await store.syncNow()

        let attempts = attemptedEndpoints.withLock { $0 }
        #expect(attempts.count == 2)
        #expect(attempts[0].0 == "192.168.2.121")
        #expect(attempts[0].1 == 57640)
        #expect(attempts[1].0 == "100.77.88.99")
        #expect(attempts[1].1 == 57640)
        #expect(store.state == .browsing)
        #expect(store.lastCompletion != nil)
    }

    @Test func `autoOffloadArchivedSemesters defaults to true, persists across reloads, and propagates into PeerSyncConfig`() async throws {
        let keychain = StubKeychainStore()
        try keychain.writePairedMacCredentials(
            PairedMacCredentials(
                vaultId: "vault-offload-flag",
                deviceId: "ios-flag-1",
                peerDeviceId: "mac-flag-1",
                peerName: "Classroom MacBook",
                certFingerprint: "sha256:flag",
                bearerToken: "token-flag",
                lastKnownHost: "192.168.1.55",
                lastKnownPort: 44123
            )
        )

        let gateway = ScriptedSyncPeerGateway()
        let (tempDir, _, store, suiteName) = try await makeFixture(
            prefix: "sync-auto-offload-pref",
            keychain: keychain,
            gateway: gateway
        )
        defer { cleanupFixture(tempDir: tempDir, suiteName: suiteName) }

        // Default is ON (`true`) per ADR-0020.
        #expect(store.autoOffloadArchivedSemesters == true)
        #expect(store.preferences.autoOffloadArchivedSemesters == true)

        await store.syncNow()
        let firstConfig = try #require(gateway.syncConfigs.last)
        #expect(firstConfig.autoOffloadArchivedSemesters == true)

        // Toggling OFF persists in UserDefaults and propagates to subsequent PeerSyncConfig calls.
        store.autoOffloadArchivedSemesters = false
        #expect(store.preferences.autoOffloadArchivedSemesters == false)
        #expect(SyncPreferencesStore(suiteName: suiteName).autoOffloadArchivedSemesters == false)

        await store.syncNow()
        let secondConfig = try #require(gateway.syncConfigs.last)
        #expect(secondConfig.autoOffloadArchivedSemesters == false)
    }
}
