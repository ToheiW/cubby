import os

/// Centralized structured `os.Logger` handles for all Cubby iOS modules (`ADR-0016`).
///
/// Non-numeric interpolated values default to `.private` in Apple Unified Logging; callers
/// should explicitly mark safe identifiers/metrics `.public` and sensitive paths/names `.private`.
public enum CubbyLog: Sendable {
    public static let subsystem = "com.cubby.lessonvault"

    public static let client = Logger(subsystem: subsystem, category: "client")
    public static let storage = Logger(subsystem: subsystem, category: "storage")
    public static let keychain = Logger(subsystem: subsystem, category: "keychain")
    public static let shareStaging = Logger(subsystem: subsystem, category: "share-staging")
    public static let shareExtension = Logger(subsystem: subsystem, category: "share-extension")
    public static let sync = Logger(subsystem: subsystem, category: "sync")
    public static let gemini = Logger(subsystem: subsystem, category: "gemini")
    public static let pdf = Logger(subsystem: subsystem, category: "pdf")
    public static let printing = Logger(subsystem: subsystem, category: "printing")
    public static let audio = Logger(subsystem: subsystem, category: "audio")
    public static let ui = Logger(subsystem: subsystem, category: "ui")
}
