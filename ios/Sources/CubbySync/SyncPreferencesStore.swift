import Foundation
#if canImport(UIKit)
import UIKit
#endif

/// Persists non-sensitive iPhone sync preferences in `UserDefaults`.
///
/// Secrets (`certFingerprint`, `bearerToken`, Gemini API key) NEVER enter `UserDefaults` — they
/// remain strictly in `KeychainStore`.
public struct SyncPreferencesStore: Sendable {
    private static let autoSyncKey = "cubby.sync.autoSyncWhenNearby"
    private static let localDeviceIdKey = "cubby.sync.localDeviceId"
    private static let lastSyncedAtKey = "cubby.sync.lastSyncedAt"

    public let suiteName: String?

    public init(suiteName: String? = nil) {
        self.suiteName = suiteName
    }

    private func makeDefaults() -> UserDefaults {
        if let suiteName, let suite = UserDefaults(suiteName: suiteName) {
            return suite
        }
        return .standard
    }

    /// *"Auto-sync when Mac is nearby"* preference — strictly **off by default** (`ADR-0015`).
    public var autoSyncWhenNearby: Bool {
        makeDefaults().bool(forKey: Self.autoSyncKey)
    }

    public func setAutoSyncWhenNearby(_ enabled: Bool) {
        makeDefaults().set(enabled, forKey: Self.autoSyncKey)
    }

    /// Stable device UUID representing this iPhone across peer sync sessions.
    public func localDeviceId() -> String {
        let defaults = makeDefaults()
        if let existing = defaults.string(forKey: Self.localDeviceIdKey), !existing.isEmpty {
            return existing
        }
        let generated = "ios-\(UUID().uuidString.lowercased())"
        defaults.set(generated, forKey: Self.localDeviceIdKey)
        return generated
    }

    public func localDeviceName() -> String {
        #if canImport(UIKit)
        return UIDevice.current.name
        #else
        return Host.current().localizedName ?? "iPhone"
        #endif
    }

    public var lastSyncedAt: Date? {
        let defaults = makeDefaults()
        guard defaults.object(forKey: Self.lastSyncedAtKey) != nil else {
            return nil
        }
        return Date(timeIntervalSince1970: defaults.double(forKey: Self.lastSyncedAtKey))
    }

    public func setLastSyncedAt(_ date: Date?) {
        let defaults = makeDefaults()
        if let date {
            defaults.set(date.timeIntervalSince1970, forKey: Self.lastSyncedAtKey)
        } else {
            defaults.removeObject(forKey: Self.lastSyncedAtKey)
        }
    }
}
