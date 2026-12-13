import CubbyClient
import Foundation

/// Thin `Sendable` network transport seam for Rust `PeerSyncClient` (`pair` + `syncWithPeer`).
///
/// Production code uses `LiveSyncPeerGateway` (which calls `CubbyClient`'s pinned-TLS Rust
/// `PeerSyncClient`). Unit tests substitute only this network seam while still backing all Vault
/// state, `syncStatus()`, mutations, and resets with the **real** `CubbyCore.xcframework`.
public protocol SyncPeerGateway: Sendable {
    func pairWithMac(
        client: CubbyClient,
        host: String,
        port: UInt16,
        certFingerprint: String,
        pairingCode: String,
        deviceId: String,
        deviceName: String
    ) async throws -> MobilePairResult

    func syncWithPeer(
        client: CubbyClient,
        config: PeerSyncConfig,
        cancellation: CubbySyncCancellation?,
        onProgress: (@Sendable (SyncProgress) -> Void)?
    ) async throws -> SyncSummary

    func fetchPrintProvisioning(
        client: CubbyClient,
        config: PeerSyncConfig,
        cancellation: CubbySyncCancellation?
    ) async throws -> FfiPrintProvisioningPayload?

    func syncOfficePrintPdfs(
        client: CubbyClient,
        config: PeerSyncConfig,
        cacheDir: String,
        todayIso: String?,
        cancellation: CubbySyncCancellation?
    ) async throws -> FfiOfficePdfSyncResult?
}

public extension SyncPeerGateway {
    func fetchPrintProvisioning(
        client: CubbyClient,
        config: PeerSyncConfig,
        cancellation: CubbySyncCancellation?
    ) async throws -> FfiPrintProvisioningPayload? {
        nil
    }

    func syncOfficePrintPdfs(
        client: CubbyClient,
        config: PeerSyncConfig,
        cacheDir: String,
        todayIso: String?,
        cancellation: CubbySyncCancellation?
    ) async throws -> FfiOfficePdfSyncResult? {
        nil
    }
}

public struct LiveSyncPeerGateway: SyncPeerGateway {
    public init() {}

    public func pairWithMac(
        client: CubbyClient,
        host: String,
        port: UInt16,
        certFingerprint: String,
        pairingCode: String,
        deviceId: String,
        deviceName: String
    ) async throws -> MobilePairResult {
        try await client.pairWithMac(
            host: host,
            port: port,
            certFingerprint: certFingerprint,
            pairingCode: pairingCode,
            deviceId: deviceId,
            deviceName: deviceName
        )
    }

    public func syncWithPeer(
        client: CubbyClient,
        config: PeerSyncConfig,
        cancellation: CubbySyncCancellation?,
        onProgress: (@Sendable (SyncProgress) -> Void)?
    ) async throws -> SyncSummary {
        try await client.syncWithPeer(
            config: config,
            cancellation: cancellation,
            onProgress: onProgress
        )
    }

    public func fetchPrintProvisioning(
        client: CubbyClient,
        config: PeerSyncConfig,
        cancellation: CubbySyncCancellation?
    ) async throws -> FfiPrintProvisioningPayload? {
        try await client.fetchPrintProvisioning(
            config: config,
            cancellation: cancellation
        )
    }

    public func syncOfficePrintPdfs(
        client: CubbyClient,
        config: PeerSyncConfig,
        cacheDir: String,
        todayIso: String?,
        cancellation: CubbySyncCancellation?
    ) async throws -> FfiOfficePdfSyncResult? {
        try await client.syncOfficePrintPdfs(
            config: config,
            cacheDir: cacheDir,
            todayIso: todayIso,
            cancellation: cancellation
        )
    }
}
