import Foundation

public enum CubbyDiscoveryConstants: Sendable {
    public static let bonjourServiceType = "_cubby-sync._tcp"
    public static let defaultWaitingTimeout: Duration = .seconds(5)
}

/// A nearby MacBook Cubby sync peer resolved from Bonjour (`NWEndpoint.service`) to `(host, port)`.
public struct DiscoveredPeer: Equatable, Hashable, Identifiable, Sendable {
    public let id: String
    public let deviceName: String
    public let host: String
    public let port: UInt16
    public let vaultId: String?
    public let certFingerprint: String?

    public init(
        id: String,
        deviceName: String,
        host: String,
        port: UInt16,
        vaultId: String? = nil,
        certFingerprint: String? = nil
    ) {
        self.id = id
        self.deviceName = deviceName
        self.host = host
        self.port = port
        self.vaultId = vaultId
        self.certFingerprint = certFingerprint
    }
}

public enum PeerDiscoveryFailure: Error, Equatable, Hashable, Sendable, LocalizedError {
    case waitingTimeout
    case permissionDenied(String)
    case networkUnavailable(String)
    case resolutionFailed(String)

    public var errorDescription: String? {
        switch self {
        case .waitingTimeout:
            return "Timed out waiting for local network discovery. Check Local Network permission or scan MacBook Cubby's live QR code."
        case .permissionDenied(let message):
            return "Local Network access denied: \(message)"
        case .networkUnavailable(let message):
            return "Local network unavailable: \(message)"
        case .resolutionFailed(let message):
            return "Failed to resolve nearby MacBook endpoint: \(message)"
        }
    }
}

public enum PeerDiscoveryEvent: Equatable, Hashable, Sendable {
    case browsingStarted
    case peerAvailable(DiscoveredPeer)
    case peerRemoved(id: String)
    case waiting(PeerDiscoveryFailure)
    case failed(PeerDiscoveryFailure)
}

/// Thin `Sendable` OS port wrapping `NWBrowser` + endpoint resolution (`ADR-0016`).
///
/// The live adapter (Ticket 08) starts browsing strictly after `didBecomeActive`, enforces a 4–5 s
/// `.waiting` timeout surfacing Local Network permission / school Wi-Fi live QR hints, and resolves
/// `NWEndpoint.service` → `(host, port)` for Rust `PeerSyncClient`.
public protocol PeerDiscoveryPort: Sendable {
    func discoverPeers(
        serviceType: String,
        waitingTimeout: Duration
    ) -> AsyncStream<PeerDiscoveryEvent>
}

extension PeerDiscoveryPort {
    public func discoverPeers() -> AsyncStream<PeerDiscoveryEvent> {
        discoverPeers(
            serviceType: CubbyDiscoveryConstants.bonjourServiceType,
            waitingTimeout: CubbyDiscoveryConstants.defaultWaitingTimeout
        )
    }
}
