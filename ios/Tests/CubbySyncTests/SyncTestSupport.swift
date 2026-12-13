import CubbyClient
import CubbySync
import Foundation
import os

struct SyncTestTempDirectory: Sendable {
    let url: URL

    init(prefix: String = "cubby-sync-test") throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("\(prefix)-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        self.url = dir
    }

    func cleanup() {
        try? FileManager.default.removeItem(at: url)
    }
}

final class StubKeychainStore: KeychainStore {
    private struct Storage: Sendable {
        var geminiAPIKey: String?
        var pairedMacCredentials: PairedMacCredentials?
    }

    private let storage = OSAllocatedUnfairLock(initialState: Storage())

    func readGeminiAPIKey() throws -> String? {
        storage.withLock { $0.geminiAPIKey }
    }

    func writeGeminiAPIKey(_ apiKey: String) throws {
        storage.withLock { $0.geminiAPIKey = apiKey }
    }

    func deleteGeminiAPIKey() throws {
        storage.withLock { $0.geminiAPIKey = nil }
    }

    func readPairedMacCredentials() throws -> PairedMacCredentials? {
        storage.withLock { $0.pairedMacCredentials }
    }

    func writePairedMacCredentials(_ credentials: PairedMacCredentials) throws {
        storage.withLock { $0.pairedMacCredentials = credentials }
    }

    func deletePairedMacCredentials() throws {
        storage.withLock { $0.pairedMacCredentials = nil }
    }
}

/// Scriptable `PeerDiscoveryPort` test double emitting controlled Bonjour discovery events.
final class ScriptedPeerDiscoveryPort: PeerDiscoveryPort, Sendable {
    private let continuationLock = OSAllocatedUnfairLock<AsyncStream<PeerDiscoveryEvent>.Continuation?>(
        initialState: nil
    )
    private let queuedEventsLock = OSAllocatedUnfairLock<[PeerDiscoveryEvent]>(initialState: [])

    func discoverPeers(
        serviceType: String,
        waitingTimeout: Duration
    ) -> AsyncStream<PeerDiscoveryEvent> {
        AsyncStream { continuation in
            let buffered = queuedEventsLock.withLock { events -> [PeerDiscoveryEvent] in
                let copy = events
                events.removeAll()
                return copy
            }
            continuationLock.withLock { $0 = continuation }
            for event in buffered {
                continuation.yield(event)
            }
            continuation.onTermination = { [weak self] _ in
                self?.continuationLock.withLock { $0 = nil }
            }
        }
    }

    func emit(_ event: PeerDiscoveryEvent) {
        let activeContinuation = continuationLock.withLock { $0 }
        if let activeContinuation {
            activeContinuation.yield(event)
        } else {
            queuedEventsLock.withLock { $0.append(event) }
        }
    }

    func finish() {
        let activeContinuation = continuationLock.withLock { current -> AsyncStream<PeerDiscoveryEvent>.Continuation? in
            let existing = current
            current = nil
            return existing
        }
        activeContinuation?.finish()
    }
}

/// Thin `BackgroundSyncTaskRunner` test double tracking start/end lifecycle and simulating
/// iOS background expiration callbacks cleanly.
final class StubBackgroundSyncTaskRunner: BackgroundSyncTaskRunner, Sendable {
    private struct State: Sendable {
        var startedNames: [String] = []
        var completedCount: Int = 0
        var activeCancellation: CubbySyncCancellation?
    }

    private let stateLock = OSAllocatedUnfairLock(initialState: State())

    var startedNames: [String] {
        stateLock.withLock { $0.startedNames }
    }

    var completedCount: Int {
        stateLock.withLock { $0.completedCount }
    }

    func simulateExpiration() {
        let token = stateLock.withLock { $0.activeCancellation }
        token?.cancel()
    }

    @MainActor
    func runWithBackgroundExpiration<T: Sendable>(
        name: String,
        cancellation: CubbySyncCancellation,
        operation: @MainActor () async throws -> T
    ) async throws -> T {
        stateLock.withLock { state in
            state.startedNames.append(name)
            state.activeCancellation = cancellation
        }
        defer {
            stateLock.withLock { state in
                state.completedCount += 1
                state.activeCancellation = nil
            }
        }
        return try await operation()
    }
}

/// Scriptable network transport double for `SyncPeerGateway` (only network pairing/sync calls are
/// stubbed; all Vault state, `syncStatus()`, mutations, and resets run against real
/// `CubbyCore.xcframework`).
final class ScriptedSyncPeerGateway: SyncPeerGateway, Sendable {
    typealias PairHandler = @Sendable (String, UInt16, String, String, String, String) async throws -> MobilePairResult
    typealias SyncHandler = @Sendable (PeerSyncConfig, CubbySyncCancellation?, (@Sendable (SyncProgress) -> Void)?) async throws -> SyncSummary

    private struct State: Sendable {
        var pairCallHosts: [String] = []
        var syncConfigs: [PeerSyncConfig] = []
        var pairHandler: PairHandler?
        var syncHandler: SyncHandler?
    }

    private let stateLock = OSAllocatedUnfairLock(initialState: State())

    init(pairHandler: PairHandler? = nil, syncHandler: SyncHandler? = nil) {
        self.stateLock.withLock { state in
            state.pairHandler = pairHandler
            state.syncHandler = syncHandler
        }
    }

    var pairCallHosts: [String] {
        stateLock.withLock { $0.pairCallHosts }
    }

    var syncConfigs: [PeerSyncConfig] {
        stateLock.withLock { $0.syncConfigs }
    }

    func setSyncHandler(_ handler: @escaping SyncHandler) {
        stateLock.withLock { $0.syncHandler = handler }
    }

    func pairWithMac(
        client: CubbyClient,
        host: String,
        port: UInt16,
        certFingerprint: String,
        pairingCode: String,
        deviceId: String,
        deviceName: String
    ) async throws -> MobilePairResult {
        let handler = stateLock.withLock { state -> PairHandler? in
            state.pairCallHosts.append(host)
            return state.pairHandler
        }
        if let handler {
            return try await handler(host, port, certFingerprint, pairingCode, deviceId, deviceName)
        }
        return MobilePairResult(
            protocolVersion: 1,
            bearerToken: "bearer-256-bit-token",
            vaultId: "vault-mac-1",
            serverDeviceId: "mac-device-1",
            serverDeviceName: "Scott's MacBook",
            certFingerprint: certFingerprint
        )
    }

    func syncWithPeer(
        client: CubbyClient,
        config: PeerSyncConfig,
        cancellation: CubbySyncCancellation?,
        onProgress: (@Sendable (SyncProgress) -> Void)?
    ) async throws -> SyncSummary {
        let handler = stateLock.withLock { state -> SyncHandler? in
            state.syncConfigs.append(config)
            return state.syncHandler
        }
        if let handler {
            return try await handler(config, cancellation, onProgress)
        }
        return SyncSummary(
            didBootstrap: config.expectedVaultId == nil,
            vaultId: config.expectedVaultId ?? "vault-mac-1",
            serverDeviceId: "mac-device-1",
            serverDeviceName: "Scott's MacBook",
            pushedOps: 0,
            pulledOps: 0,
            uploadedBlobs: 0,
            downloadedBlobs: 0,
            noteConflictsMerged: 0,
            prepUnionsMerged: 0,
            oversizedInboxWarnings: []
        )
    }
}
