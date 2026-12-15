import CubbyClient
import Foundation

/// Value-type snapshot of Rust `SyncProgress` surfaced by `SyncStore`'s `.syncing` state.
public nonisolated struct SyncProgressSnapshot: Equatable, Hashable, Sendable {
    public let phase: SyncPhase
    public let completedFiles: UInt32
    public let totalFiles: UInt32
    public let transferredBytes: UInt64
    public let totalBytes: UInt64
    public let currentItem: String?

    public init(
        phase: SyncPhase,
        completedFiles: UInt32,
        totalFiles: UInt32,
        transferredBytes: UInt64,
        totalBytes: UInt64,
        currentItem: String?
    ) {
        self.phase = phase
        self.completedFiles = completedFiles
        self.totalFiles = totalFiles
        self.transferredBytes = transferredBytes
        self.totalBytes = totalBytes
        self.currentItem = currentItem
    }

    public init(from progress: SyncProgress) {
        self.phase = progress.phase
        self.completedFiles = progress.completedFiles
        self.totalFiles = progress.totalFiles
        self.transferredBytes = progress.transferredBytes
        self.totalBytes = progress.totalBytes
        self.currentItem = progress.currentItem
    }

    /// Determinate fraction `[0, 1]` when file or byte totals are known.
    public var fractionCompleted: Double? {
        if totalFiles > 0 {
            return min(1.0, max(0.0, Double(completedFiles) / Double(totalFiles)))
        }
        if totalBytes > 0 {
            return min(1.0, max(0.0, Double(transferredBytes) / Double(totalBytes)))
        }
        return nil
    }

    /// Compact determinate progress string (e.g. `3 / 12 files`) for the top-bar pill and QR sheet.
    public var filesLabel: String {
        if totalFiles > 0 {
            return "\(completedFiles) / \(totalFiles) files"
        }
        switch phase {
        case .handshaking:
            return "Connecting..."
        case .bootstrappingDatabase:
            return "Downloading Vault..."
        case .pushingOps:
            return "Uploading edits..."
        case .pullingOps:
            return "Downloading edits..."
        case .uploadingBlobs:
            return "Uploading files..."
        case .downloadingBlobs:
            return "Downloading files..."
        case .completed:
            return "Synced"
        }
    }
}

public struct SyncFailure: Equatable, Hashable, Sendable {
    public enum Kind: Equatable, Hashable, Sendable {
        case discoveryTimeout
        case permissionDenied
        case tlsPinMismatch
        case unauthorized
        case vaultMismatch
        case cancelled
        case network
        case validation
        case other
    }

    public let kind: Kind
    public let message: String
    public let recoveryHint: String?

    public init(kind: Kind, message: String, recoveryHint: String? = nil) {
        self.kind = kind
        self.message = message
        self.recoveryHint = recoveryHint
    }

    public static func from(ffiError: CubbyFfiError) -> SyncFailure {
        switch ffiError {
        case .TlsPinMismatch(let message):
            return SyncFailure(
                kind: .tlsPinMismatch,
                message: "MacBook certificate fingerprint did not match the pinned identity.",
                recoveryHint: "Verify your MacBook in Settings or scan a fresh pairing QR code. (\(message))"
            )
        case .Unauthorized(let message):
            return SyncFailure(
                kind: .unauthorized,
                message: "This iPhone is no longer authorized by MacBook Cubby.",
                recoveryHint: "Pair again with a fresh QR code from MacBook Cubby Settings. (\(message))"
            )
        case .VaultMismatch(let message):
            return SyncFailure(
                kind: .vaultMismatch,
                message: "MacBook Cubby is open to a different Vault.",
                recoveryHint: "Open the matching Vault on your MacBook, or choose Unpair & Switch Vault in Settings. (\(message))"
            )
        case .Cancelled:
            return SyncFailure(
                kind: .cancelled,
                message: "Sync paused before finishing.",
                recoveryHint: "Tap Sync when back in Cubby to resume cleanly."
            )
        case .Network(let message):
            return SyncFailure(
                kind: .network,
                message: "Could not reach MacBook Cubby over Wi-Fi.",
                recoveryHint: "Check that both devices are on the same network, or scan MacBook's live QR code on restricted school Wi-Fi. (\(message))"
            )
        case .Validation(let message):
            return SyncFailure(
                kind: .validation,
                message: message,
                recoveryHint: nil
            )
        case .VaultNotFound(let message),
             .InvalidVault(let message),
             .Io(let message),
             .Database(let message),
             .IntegrityError(let message),
             .NotFound(let message),
             .Internal(let message):
            return SyncFailure(kind: .other, message: message, recoveryHint: nil)
        }
    }
}

/// Explicit state machine governing the iPhone sync lifecycle (`ADR-0016`, Ticket 08).
public enum SyncState: Equatable, Sendable {
    case idle
    case browsing
    case connecting(peerName: String)
    case syncing(SyncProgressSnapshot)
    case failed(SyncFailure)

    public var isActiveTransfer: Bool {
        switch self {
        case .connecting, .syncing:
            return true
        case .idle, .browsing, .failed:
            return false
        }
    }
}

public struct SyncCompletionNotice: Equatable, Sendable {
    public let didBootstrap: Bool
    public let pushedOps: UInt32
    public let pulledOps: UInt32
    public let uploadedBlobs: UInt32
    public let downloadedBlobs: UInt32
    public let noteConflictsMerged: UInt32
    public let prepUnionsMerged: UInt32
    public let offloadedPhotos: UInt32
    public let offloadedBytes: UInt64
    public let completedAt: Date

    public init(from summary: SyncSummary, completedAt: Date = Date()) {
        self.didBootstrap = summary.didBootstrap
        self.pushedOps = summary.pushedOps
        self.pulledOps = summary.pulledOps
        self.uploadedBlobs = summary.uploadedBlobs
        self.downloadedBlobs = summary.downloadedBlobs
        self.noteConflictsMerged = summary.noteConflictsMerged
        self.prepUnionsMerged = summary.prepUnionsMerged
        self.offloadedPhotos = summary.offloadedPhotos
        self.offloadedBytes = summary.offloadedBytes
        self.completedAt = completedAt
    }

    public var summaryText: String {
        if didBootstrap {
            return "Vault downloaded"
        }
        let totalOps = pushedOps + pulledOps
        let totalFiles = uploadedBlobs + downloadedBlobs
        if totalOps == 0 && totalFiles == 0 {
            return "Up to date"
        }
        var parts: [String] = []
        if totalOps > 0 {
            parts.append(totalOps == 1 ? "1 edit" : "\(totalOps) edits")
        }
        if totalFiles > 0 {
            parts.append(totalFiles == 1 ? "1 file" : "\(totalFiles) files")
        }
        return "Synced · " + parts.joined(separator: ", ")
    }
}

/// Soft warning displayed when untriaged **Inbox** files exceed the 250 MB threshold (`ADR-0015`).
public struct OversizedInboxBanner: Equatable, Sendable {
    public static let defaultThresholdBytes: UInt64 = 250 * 1024 * 1024

    public let warnings: [MobileOversizedInboxWarning]
    public let totalBytes: UInt64
    public let thresholdBytes: UInt64

    public init(
        warnings: [MobileOversizedInboxWarning],
        thresholdBytes: UInt64 = Self.defaultThresholdBytes
    ) {
        self.warnings = warnings
        self.totalBytes = warnings.reduce(0) { $0 + $1.sizeBytes }
        self.thresholdBytes = thresholdBytes
    }

    public var formattedTotalSize: String {
        ByteCountFormatter.string(fromByteCount: Int64(min(totalBytes, UInt64(Int64.max))), countStyle: .file)
    }
}

public enum UnpairConfirmationState: Equatable, Sendable {
    case idle
    case awaitingConfirmation(unsyncedEditCount: UInt32)
    case unpairing
}

/// Surfaces actionable guidance when Bonjour `.waiting` exceeds 4–5 s (Local Network permission
/// denied or school Wi-Fi blocking mDNS multicast).
public struct DiscoveryGuidance: Equatable, Sendable {
    public let title: String
    public let message: String
    public let recommendsQRReconnect: Bool

    public init(title: String, message: String, recommendsQRReconnect: Bool) {
        self.title = title
        self.message = message
        self.recommendsQRReconnect = recommendsQRReconnect
    }

    public static let waitingTimeout = DiscoveryGuidance(
        title: "MacBook Not Found Over Local Network",
        message: "Check iOS Settings -> Privacy & Security -> Local Network for Cubby, or scan MacBook Cubby's live QR code to connect directly over LAN or Tailscale on school Wi-Fi.",
        recommendsQRReconnect: true
    )

    public static func permissionDenied(_ detail: String) -> DiscoveryGuidance {
        DiscoveryGuidance(
            title: "Local Network Permission Needed",
            message: "Allow Local Network access for Cubby in iOS Settings, or scan MacBook's live QR code to reconnect directly. (\(detail))",
            recommendsQRReconnect: true
        )
    }
}

public enum SyncQRPayloadError: Error, Equatable, Sendable, LocalizedError {
    case invalidJSON
    case missingRequiredField(String)
    case invalidHost
    case invalidPort
    case expired

    public var errorDescription: String? {
        switch self {
        case .invalidJSON:
            return "QR code is not a valid Cubby pairing payload."
        case .missingRequiredField(let field):
            return "QR payload is missing required field '\(field)'."
        case .invalidHost:
            return "QR payload contains an invalid MacBook host address."
        case .invalidPort:
            return "QR payload contains an invalid port number."
        case .expired:
            return "This pairing QR code has expired. Generate a fresh QR code in MacBook Cubby Settings."
        }
    }
}

/// Typed representation of MacBook Cubby's pairing / school Wi-Fi live reconnect QR payload.
public struct SyncQRPayload: Equatable, Hashable, Sendable, Codable {
    public let version: Int?
    public let host: String
    public let port: UInt16
    public let vaultId: String
    public let certFingerprint: String
    public let pairingCode: String
    public let fallbackHosts: [String]
    public let expiresAt: String?

    enum CodingKeys: String, CodingKey {
        case version
        case host
        case port
        case vaultId
        case certFingerprint
        case pairingCode
        case fallbackHosts
        case expiresAt
    }

    public init(
        version: Int? = 1,
        host: String,
        port: UInt16,
        vaultId: String,
        certFingerprint: String,
        pairingCode: String,
        fallbackHosts: [String] = [],
        expiresAt: String? = nil
    ) {
        self.version = version
        self.host = host
        self.port = port
        self.vaultId = vaultId
        self.certFingerprint = certFingerprint
        self.pairingCode = pairingCode
        self.fallbackHosts = fallbackHosts
        self.expiresAt = expiresAt
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.version = try container.decodeIfPresent(Int.self, forKey: .version)
        self.host = try container.decode(String.self, forKey: .host)
        self.port = try container.decode(UInt16.self, forKey: .port)
        self.vaultId = try container.decode(String.self, forKey: .vaultId)
        self.certFingerprint = try container.decode(String.self, forKey: .certFingerprint)
        self.pairingCode = try container.decode(String.self, forKey: .pairingCode)
        self.fallbackHosts = try container.decodeIfPresent([String].self, forKey: .fallbackHosts) ?? []
        self.expiresAt = try container.decodeIfPresent(String.self, forKey: .expiresAt)
    }

    /// Ordered, deduplicated host list (primary LAN host first, then Tailscale / fallback IPs).
    public var candidateHosts: [String] {
        var seen: Set<String> = []
        var result: [String] = []
        for raw in [host] + fallbackHosts {
            let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty, seen.insert(trimmed).inserted else { continue }
            result.append(trimmed)
        }
        return result
    }

    public func isExpired(at now: Date = Date()) -> Bool {
        guard let expiresAt, !expiresAt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            return false
        }
        let isoWithFractional = ISO8601DateFormatter()
        isoWithFractional.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        if let parsed = isoWithFractional.date(from: expiresAt) {
            return parsed < now
        }
        let isoStandard = ISO8601DateFormatter()
        isoStandard.formatOptions = [.withInternetDateTime]
        if let parsed = isoStandard.date(from: expiresAt) {
            return parsed < now
        }
        return false
    }

    public static func parse(from rawString: String) throws -> SyncQRPayload {
        let trimmed = rawString.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let data = trimmed.data(using: .utf8) else {
            throw SyncQRPayloadError.invalidJSON
        }

        let decoded: SyncQRPayload
        do {
            decoded = try JSONDecoder().decode(SyncQRPayload.self, from: data)
        } catch let DecodingError.keyNotFound(key, _) {
            throw SyncQRPayloadError.missingRequiredField(key.stringValue)
        } catch {
            throw SyncQRPayloadError.invalidJSON
        }

        let cleanHost = decoded.host.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !cleanHost.isEmpty,
              !cleanHost.contains(where: { $0.isWhitespace || $0 == "/" || $0 == "@" })
        else {
            throw SyncQRPayloadError.invalidHost
        }

        guard decoded.port > 0 else {
            throw SyncQRPayloadError.invalidPort
        }

        let cleanVaultId = decoded.vaultId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !cleanVaultId.isEmpty else {
            throw SyncQRPayloadError.missingRequiredField("vaultId")
        }

        let cleanFingerprint = decoded.certFingerprint.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !cleanFingerprint.isEmpty else {
            throw SyncQRPayloadError.missingRequiredField("certFingerprint")
        }

        let cleanPairingCode = decoded.pairingCode.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !cleanPairingCode.isEmpty else {
            throw SyncQRPayloadError.missingRequiredField("pairingCode")
        }

        let cleanFallbacks = decoded.fallbackHosts
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty && !$0.contains(where: { $0.isWhitespace || $0 == "/" || $0 == "@" }) }

        return SyncQRPayload(
            version: decoded.version,
            host: cleanHost,
            port: decoded.port,
            vaultId: cleanVaultId,
            certFingerprint: cleanFingerprint,
            pairingCode: cleanPairingCode,
            fallbackHosts: cleanFallbacks,
            expiresAt: decoded.expiresAt
        )
    }
}
