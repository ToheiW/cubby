import CubbyAppCore
import CubbyClient
import CubbyGemini
import CubbySync
import Foundation
import os
import Testing

/// Per-test isolated directory for parallel `CubbyAppCoreTests` suites.
struct OperateTestTempDir: Sendable {
    let url: URL

    init(prefix: String = "cubby-operate-test") throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("\(prefix)-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        self.url = dir
    }

    func cleanup() {
        try? FileManager.default.removeItem(at: url)
    }
}

/// Thin `@MainActor` `AudioPlaybackPort` stub for fast deterministic audio playback,
/// interruption (call), and route-change (Bluetooth disconnect) tests.
final class StubAudioPlaybackPort: AudioPlaybackPort {
    private(set) var state: AudioPlaybackState = .idle {
        didSet {
            for continuation in continuations.values {
                continuation.yield(state)
            }
        }
    }

    private(set) var playedTracks: [AudioTrack] = []
    private(set) var stopCallCount = 0
    var stubDuration: TimeInterval = 120
    var errorToThrowOnPlay: Error?

    private var continuations: [UUID: AsyncStream<AudioPlaybackState>.Continuation] = [:]
    private var activeTrack: AudioTrack?
    private var currentTime: TimeInterval = 0

    var stateUpdates: AsyncStream<AudioPlaybackState> {
        let id = UUID()
        let (stream, continuation) = AsyncStream.makeStream(of: AudioPlaybackState.self)
        continuations[id] = continuation
        continuation.yield(state)
        continuation.onTermination = { [weak self] _ in
            Task { @MainActor [weak self] in
                self?.continuations.removeValue(forKey: id)
            }
        }
        return stream
    }

    func play(track: AudioTrack) throws {
        if let error = errorToThrowOnPlay {
            state = .failed(track: track, message: error.localizedDescription)
            throw error
        }
        activeTrack = track
        currentTime = 0
        playedTracks.append(track)
        state = .playing(track: track, currentTime: 0, duration: stubDuration)
    }

    func pause() {
        guard let activeTrack else { return }
        state = .paused(
            track: activeTrack,
            currentTime: currentTime,
            duration: stubDuration,
            reason: .user
        )
    }

    func resume() throws {
        guard let activeTrack else { return }
        state = .playing(track: activeTrack, currentTime: currentTime, duration: stubDuration)
    }

    func seek(to seconds: TimeInterval) {
        currentTime = min(max(0, seconds), stubDuration)
        guard let activeTrack else { return }
        switch state {
        case .playing:
            state = .playing(track: activeTrack, currentTime: currentTime, duration: stubDuration)
        case .paused(_, _, _, let reason):
            state = .paused(
                track: activeTrack,
                currentTime: currentTime,
                duration: stubDuration,
                reason: reason
            )
        case .idle, .failed:
            break
        }
    }

    func stop() {
        stopCallCount += 1
        activeTrack = nil
        currentTime = 0
        state = .idle
    }

    func simulateInterruptionBegan() {
        guard let activeTrack else { return }
        state = .paused(
            track: activeTrack,
            currentTime: currentTime,
            duration: stubDuration,
            reason: .interruption
        )
    }

    func simulateRouteChangeDisconnected() {
        guard let activeTrack else { return }
        state = .paused(
            track: activeTrack,
            currentTime: currentTime,
            duration: stubDuration,
            reason: .routeChange
        )
    }

    func simulateTrackEnded() {
        guard let activeTrack else { return }
        currentTime = stubDuration
        state = .paused(
            track: activeTrack,
            currentTime: stubDuration,
            duration: stubDuration,
            reason: .ended
        )
    }
}

/// Thin `Sendable` Keychain stub.
nonisolated final class StubOperateKeychainStore: KeychainStore {
    private struct Storage: Sendable {
        var geminiAPIKey: String?
        var pairedMacCredentials: PairedMacCredentials?
        var provisionedPrinterAuth: [String: [String]] = [:]
    }

    private let lock: OSAllocatedUnfairLock<Storage>

    init(apiKey: String? = nil, pairedCredentials: PairedMacCredentials? = nil) {
        self.lock = OSAllocatedUnfairLock(
            initialState: Storage(
                geminiAPIKey: apiKey,
                pairedMacCredentials: pairedCredentials
            )
        )
    }

    func readGeminiAPIKey() throws -> String? { lock.withLock { $0.geminiAPIKey } }
    func writeGeminiAPIKey(_ apiKey: String) throws { lock.withLock { $0.geminiAPIKey = apiKey } }
    func deleteGeminiAPIKey() throws { lock.withLock { $0.geminiAPIKey = nil } }

    func readPairedMacCredentials() throws -> PairedMacCredentials? {
        lock.withLock { $0.pairedMacCredentials }
    }

    func writePairedMacCredentials(_ credentials: PairedMacCredentials) throws {
        lock.withLock { $0.pairedMacCredentials = credentials }
    }

    func deletePairedMacCredentials() throws {
        lock.withLock { $0.pairedMacCredentials = nil }
    }

    func readProvisionedPrinterAuth() throws -> [String: [String]] {
        lock.withLock { $0.provisionedPrinterAuth }
    }

    func writeProvisionedPrinterAuth(_ authByPrinterId: [String: [String]]) throws {
        lock.withLock { $0.provisionedPrinterAuth = authByPrinterId }
    }

    func deleteProvisionedPrinterAuth() throws {
        lock.withLock { $0.provisionedPrinterAuth = [:] }
    }
}

/// Thin `PeerDiscoveryPort` stub tracking `discoverPeers` start/stop lifecycle.
nonisolated final class StubOperatePeerDiscovery: PeerDiscoveryPort, Sendable {
    private struct State: Sendable {
        var startCount = 0
        var activeTerminationCount = 0
        var continuation: AsyncStream<PeerDiscoveryEvent>.Continuation?
    }

    private let state = OSAllocatedUnfairLock(initialState: State())

    var startCount: Int { state.withLock { $0.startCount } }
    var terminationCount: Int { state.withLock { $0.activeTerminationCount } }

    func discoverPeers(
        serviceType: String,
        waitingTimeout: Duration
    ) -> AsyncStream<PeerDiscoveryEvent> {
        _ = (serviceType, waitingTimeout)
        return AsyncStream { continuation in
            state.withLock {
                $0.startCount += 1
                $0.continuation = continuation
            }
            continuation.yield(.browsingStarted)
            continuation.onTermination = { [weak self] _ in
                self?.state.withLock {
                    $0.activeTerminationCount += 1
                    $0.continuation = nil
                }
            }
        }
    }

    func emit(_ event: PeerDiscoveryEvent) {
        let cont = state.withLock { $0.continuation }
        cont?.yield(event)
    }
}

/// Thin `BackgroundSyncTaskRunner` stub.
nonisolated final class StubOperateBackgroundRunner: BackgroundSyncTaskRunner, Sendable {
    @MainActor
    func runWithBackgroundExpiration<T: Sendable>(
        name: String,
        cancellation: CubbySyncCancellation,
        operation: @MainActor () async throws -> T
    ) async throws -> T {
        _ = (name, cancellation)
        return try await operation()
    }
}

/// Thin `SyncPeerGateway` stub executing an optional closure against the real `CubbyClient`
/// (e.g. simulating a pulled Lesson/Todo arriving from MacBook during sync).
nonisolated final class StubOperateSyncGateway: SyncPeerGateway, Sendable {
    typealias SyncHook = @Sendable (CubbyClient, PeerSyncConfig) async throws -> SyncSummary

    private let hookLock = OSAllocatedUnfairLock<SyncHook?>(initialState: nil)

    init(syncHook: SyncHook? = nil) {
        hookLock.withLock { $0 = syncHook }
    }

    func setSyncHook(_ hook: @escaping SyncHook) {
        hookLock.withLock { $0 = hook }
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
        _ = (client, host, port, pairingCode, deviceId, deviceName)
        return MobilePairResult(
            protocolVersion: 1,
            bearerToken: "test-token",
            vaultId: "vault-test",
            serverDeviceId: "mac-1",
            serverDeviceName: "MacBook Pro",
            certFingerprint: certFingerprint
        )
    }

    func syncWithPeer(
        client: CubbyClient,
        config: PeerSyncConfig,
        cancellation: CubbySyncCancellation?,
        onProgress: (@Sendable (SyncProgress) -> Void)?
    ) async throws -> SyncSummary {
        _ = (cancellation, onProgress)
        if let hook = hookLock.withLock({ $0 }) {
            return try await hook(client, config)
        }
        return SyncSummary(
            didBootstrap: false,
            vaultId: config.expectedVaultId ?? "vault-test",
            serverDeviceId: "mac-1",
            serverDeviceName: "MacBook Pro",
            pushedOps: 0,
            pulledOps: 1,
            uploadedBlobs: 0,
            downloadedBlobs: 0,
            noteConflictsMerged: 0,
            prepUnionsMerged: 0,
            oversizedInboxWarnings: []
        )
    }
}

/// Thin `GeminiTransport` stub returning scripted SSE events.
nonisolated final class StubOperateGeminiTransport: GeminiTransport {
    func generatePDF(apiKey: String, model: String, brief: String) async throws -> Data {
        throw GeminiTransportError.offline("Offline")
    }

    func listModels(apiKey: String) async throws -> [String] {
        throw GeminiTransportError.offline("Offline")
    }

    private let turnsLock: OSAllocatedUnfairLock<[[GeminiStreamEvent]]>

    init(turns: [[GeminiStreamEvent]] = []) {
        self.turnsLock = OSAllocatedUnfairLock(initialState: turns)
    }

    func enqueueTurn(_ events: [GeminiStreamEvent]) {
        turnsLock.withLock { $0.append(events) }
    }

    func streamGenerateContent(
        _ request: GeminiStreamRequest
    ) -> AsyncThrowingStream<GeminiStreamEvent, Error> {
        _ = request
        let next = turnsLock.withLock { turns -> [GeminiStreamEvent]? in
            guard !turns.isEmpty else { return nil }
            return turns.removeFirst()
        }
        return AsyncThrowingStream { continuation in
            guard let events = next else {
                continuation.finish(
                    throwing: GeminiTransportError.decodingError("No scripted turn remaining.")
                )
                return
            }
            for event in events {
                continuation.yield(event)
            }
            continuation.finish()
        }
    }
}

/// Thin `@MainActor` `PdfRendererPort` stub returning minimal valid PDF bytes.
final class StubOperatePdfRenderer: PdfRendererPort {
    let stubPDFData = Data("%PDF-1.4\n1 0 obj << /Type /Catalog >> endobj\n%%EOF\n".utf8)

    func renderHTMLToA4PDF(html: String, baseURL: URL?) async throws -> Data {
        _ = (html, baseURL)
        return stubPDFData
    }
}

// MARK: - Helpers

/// Executes a real embedded Rust MCP tool and asserts `isError == false`.
@discardableResult
func callRealMCPTool(
    client: CubbyClient,
    name: String,
    argumentsJSON: String
) async throws -> String {
    let raw = try await client.mcpCallToolJSON(name: name, argumentsJSON: argumentsJSON)
    let data = try #require(raw.data(using: .utf8))
    let obj = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
    let isError = (obj["isError"] as? Bool) ?? true
    #expect(!isError, "MCP tool '\(name)' returned error: \(raw)")
    return raw
}

/// Polls a `@MainActor` condition with short sleeps so tests never rely on fragile fixed delays.
func waitUntil(
    timeout: Duration = .seconds(5),
    pollInterval: Duration = .milliseconds(25),
    condition: @MainActor () -> Bool
) async -> Bool {
    let clock = ContinuousClock()
    let deadline = clock.now + timeout
    while clock.now < deadline {
        if condition() {
            return true
        }
        try? await Task.sleep(for: pollInterval)
    }
    return condition()
}
