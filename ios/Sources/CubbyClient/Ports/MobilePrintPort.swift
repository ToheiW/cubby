import Foundation

// MARK: - Settings

/// Paper size for a direct school-copier print (ISO 216, `72 pt/in`).
public enum MobilePrintPaperSize: String, Codable, CaseIterable, Equatable, Hashable, Sendable {
    case a4
    case a3

    public var label: String {
        switch self {
        case .a4: "A4"
        case .a3: "A3"
        }
    }

    /// Exact portrait page width in PDF points.
    public var widthPoints: Double {
        switch self {
        case .a4: 595.28
        case .a3: 841.89
        }
    }

    /// Exact portrait page height in PDF points.
    public var heightPoints: Double {
        switch self {
        case .a4: 841.89
        case .a3: 1190.55
        }
    }
}

public enum MobilePrintPaperSource: String, Codable, CaseIterable, Equatable, Hashable, Sendable {
    case auto
    case bypassTray

    public var label: String {
        switch self {
        case .auto: "Auto"
        case .bypassTray: "Bypass"
        }
    }
}

public enum MobilePrintColorMode: String, Codable, CaseIterable, Equatable, Hashable, Sendable {
    case grayscale
    case color

    public var label: String {
        switch self {
        case .grayscale: "Gray"
        case .color: "Color"
        }
    }
}

public enum MobilePrintDuplexMode: String, Codable, CaseIterable, Equatable, Hashable, Sendable {
    case oneSided
    case twoSidedLongEdge
    case twoSidedShortEdge

    /// Compact segmented-control label.
    public var label: String {
        switch self {
        case .oneSided: "1-Sided"
        case .twoSidedLongEdge: "Long"
        case .twoSidedShortEdge: "Short"
        }
    }

    /// Recipe-line label (`Class Worksheet · 20× · A4 · Gray · 2-sided`).
    public var recipeLabel: String {
        switch self {
        case .oneSided: "1-sided"
        case .twoSidedLongEdge: "2-sided"
        case .twoSidedShortEdge: "2-sided short"
        }
    }

    public var isDuplex: Bool { self != .oneSided }
}

public enum MobilePrintScalingMode: String, Codable, CaseIterable, Equatable, Hashable, Sendable {
    case actualSize
    case fitToPage

    public var label: String {
        switch self {
        case .actualSize: "Actual"
        case .fitToPage: "Fit"
        }
    }
}

/// Fully resolved print recipe for one **Asset** (`Print Profile` + per-**Asset** overrides + any
/// edits made in the Print Batch sheet).
public struct MobilePrintSettings: Codable, Equatable, Hashable, Sendable {
    public static let copiesRange: ClosedRange<Int> = 1 ... 999

    public var paperSize: MobilePrintPaperSize
    public var paperSource: MobilePrintPaperSource
    public var copies: Int
    public var colorMode: MobilePrintColorMode
    public var duplexMode: MobilePrintDuplexMode
    /// 1-based page range such as `"1-3, 5, 8-10"`; `nil` prints every page.
    public var pageRange: String?
    public var scalingMode: MobilePrintScalingMode
    public var collate: Bool

    public init(
        paperSize: MobilePrintPaperSize = .a4,
        paperSource: MobilePrintPaperSource = .auto,
        copies: Int = 1,
        colorMode: MobilePrintColorMode = .grayscale,
        duplexMode: MobilePrintDuplexMode = .oneSided,
        pageRange: String? = nil,
        scalingMode: MobilePrintScalingMode = .actualSize,
        collate: Bool = true
    ) {
        self.paperSize = paperSize
        self.paperSource = paperSource
        self.copies = copies
        self.colorMode = colorMode
        self.duplexMode = duplexMode
        self.pageRange = pageRange
        self.scalingMode = scalingMode
        self.collate = collate
    }

    public static let `default` = MobilePrintSettings()

    /// Trimmed page range, or `nil` when blank.
    public var normalizedPageRange: String? {
        guard let trimmed = pageRange?.trimmingCharacters(in: .whitespacesAndNewlines),
              !trimmed.isEmpty
        else {
            return nil
        }
        return trimmed
    }

    /// Crisp one-line recipe such as `Class Worksheet · 20× · A4 · Gray · 2-sided`.
    public func recipeSummary(profileName: String? = nil) -> String {
        var parts: [String] = []
        if let profileName, !profileName.isEmpty {
            parts.append(profileName)
        }
        parts.append("\(copies)×")
        parts.append(paperSize.label)
        if paperSource == .bypassTray {
            parts.append("Bypass")
        }
        parts.append(colorMode.label)
        parts.append(duplexMode.recipeLabel)
        if let range = normalizedPageRange {
            parts.append("p. \(range)")
        }
        return parts.joined(separator: " · ")
    }
}

/// Sparse per-**Asset** override set persisted back to the **Vault** by *Save as Default*.
/// Every `nil` field means "inherit from the linked **Print Profile** / global default".
public struct MobilePrintSettingsPatch: Codable, Equatable, Hashable, Sendable {
    public var paperSize: MobilePrintPaperSize?
    public var paperSource: MobilePrintPaperSource?
    public var copies: Int?
    public var colorMode: MobilePrintColorMode?
    public var duplexMode: MobilePrintDuplexMode?
    /// Empty string clears the stored page range.
    public var pageRange: String?
    public var scalingMode: MobilePrintScalingMode?
    public var collate: Bool?

    public init(
        paperSize: MobilePrintPaperSize? = nil,
        paperSource: MobilePrintPaperSource? = nil,
        copies: Int? = nil,
        colorMode: MobilePrintColorMode? = nil,
        duplexMode: MobilePrintDuplexMode? = nil,
        pageRange: String? = nil,
        scalingMode: MobilePrintScalingMode? = nil,
        collate: Bool? = nil
    ) {
        self.paperSize = paperSize
        self.paperSource = paperSource
        self.copies = copies
        self.colorMode = colorMode
        self.duplexMode = duplexMode
        self.pageRange = pageRange
        self.scalingMode = scalingMode
        self.collate = collate
    }

    public var isEmpty: Bool { self == MobilePrintSettingsPatch() }

    public func applying(to base: MobilePrintSettings) -> MobilePrintSettings {
        var result = base
        if let paperSize { result.paperSize = paperSize }
        if let paperSource { result.paperSource = paperSource }
        if let copies { result.copies = copies }
        if let colorMode { result.colorMode = colorMode }
        if let duplexMode { result.duplexMode = duplexMode }
        if let pageRange {
            result.pageRange = pageRange.trimmingCharacters(in: .whitespaces).isEmpty ? nil : pageRange
        }
        if let scalingMode { result.scalingMode = scalingMode }
        if let collate { result.collate = collate }
        return result
    }

    /// Patch containing only the fields where `edited` differs from `base`.
    public static func diff(
        from base: MobilePrintSettings,
        to edited: MobilePrintSettings
    ) -> MobilePrintSettingsPatch {
        var patch = MobilePrintSettingsPatch()
        if edited.paperSize != base.paperSize { patch.paperSize = edited.paperSize }
        if edited.paperSource != base.paperSource { patch.paperSource = edited.paperSource }
        if edited.copies != base.copies { patch.copies = edited.copies }
        if edited.colorMode != base.colorMode { patch.colorMode = edited.colorMode }
        if edited.duplexMode != base.duplexMode { patch.duplexMode = edited.duplexMode }
        if edited.normalizedPageRange != base.normalizedPageRange {
            patch.pageRange = edited.normalizedPageRange ?? ""
        }
        if edited.scalingMode != base.scalingMode { patch.scalingMode = edited.scalingMode }
        if edited.collate != base.collate { patch.collate = edited.collate }
        return patch
    }
}

/// Named **Print Profile** read from the **Vault** (CRUD stays on the MacBook).
public struct MobilePrintProfile: Codable, Equatable, Hashable, Identifiable, Sendable {
    public let id: String
    public let name: String
    public let settings: MobilePrintSettings

    public init(id: String, name: String, settings: MobilePrintSettings) {
        self.id = id
        self.name = name
        self.settings = settings
    }
}

// MARK: - Printers

/// Result of the MacBook's offline Konica Minolta preset auth extraction, as stored in the iPhone
/// Keychain (opaque `@PJL` lines are never exposed to Swift UI code).
public enum PrinterAuthStatus: String, Codable, Equatable, Hashable, Sendable {
    case ready
    case missingPreset
    case incompleteCredentials
    case notRequired

    /// `true` when a job can be authenticated (or does not need authentication).
    public var isUsable: Bool { self == .ready || self == .notRequired }
}

/// Read-only view of a printer provisioned from the paired MacBook. Never carries secrets.
public struct ProvisionedPrinter: Codable, Equatable, Hashable, Identifiable, Sendable {
    public let id: String
    public let name: String
    public let host: String
    public let isDefault: Bool
    public let authStatus: PrinterAuthStatus
    /// `false` for printers without IPP telemetry (preflight is skipped, never blocking).
    public let supportsIppStatus: Bool
    public let maxCopiesPerItem: Int
    public let maxTotalSheetsPerBatch: Int

    public init(
        id: String,
        name: String,
        host: String,
        isDefault: Bool,
        authStatus: PrinterAuthStatus,
        supportsIppStatus: Bool = true,
        maxCopiesPerItem: Int = 100,
        maxTotalSheetsPerBatch: Int = 500
    ) {
        self.id = id
        self.name = name
        self.host = host
        self.isDefault = isDefault
        self.authStatus = authStatus
        self.supportsIppStatus = supportsIppStatus
        self.maxCopiesPerItem = maxCopiesPerItem
        self.maxTotalSheetsPerBatch = maxTotalSheetsPerBatch
    }
}

public enum MobilePrinterState: String, Codable, Equatable, Hashable, Sendable {
    case idle
    case processing
    case stopped
    case unknown
}

public enum MobileTrayLevel: String, Codable, Equatable, Hashable, Sendable {
    case ok
    case low
    case empty
    case unknown
}

public struct MobilePrinterTray: Codable, Equatable, Hashable, Identifiable, Sendable {
    public let id: String
    public let name: String
    /// Loaded media such as `"A4"` or `"A3"`; `nil` when unreported.
    public let media: String?
    public let levelPercent: Int?
    public let level: MobileTrayLevel

    public init(
        id: String,
        name: String,
        media: String? = nil,
        levelPercent: Int? = nil,
        level: MobileTrayLevel = .unknown
    ) {
        self.id = id
        self.name = name
        self.media = media
        self.levelPercent = levelPercent
        self.level = level
    }
}

public enum MobileMarkerColor: String, Codable, Equatable, Hashable, Sendable {
    case black
    case cyan
    case magenta
    case yellow
    case other
}

public struct MobilePrinterMarker: Codable, Equatable, Hashable, Identifiable, Sendable {
    public let id: String
    public let name: String
    public let color: MobileMarkerColor
    public let levelPercent: Int?
    public let isLow: Bool

    public init(
        id: String,
        name: String,
        color: MobileMarkerColor,
        levelPercent: Int?,
        isLow: Bool = false
    ) {
        self.id = id
        self.name = name
        self.color = color
        self.levelPercent = levelPercent
        self.isLow = isLow
    }
}

/// Live unauthenticated IPP `Get-Printer-Attributes` telemetry, already classified by Rust into
/// transient **blocking errors** (unreachable / stopped / not accepting jobs) and non-blocking
/// **warnings** (low paper, low toner, toner filter full…).
public struct MobilePrinterStatus: Codable, Equatable, Hashable, Sendable {
    public let printerId: String
    public let state: MobilePrinterState
    public let reachable: Bool
    public let acceptingJobs: Bool
    public let stateReasons: [String]
    public let alerts: [String]
    public let trays: [MobilePrinterTray]
    public let markers: [MobilePrinterMarker]
    public let queuedJobCount: Int
    public let blockingErrors: [String]
    public let warnings: [String]

    public init(
        printerId: String,
        state: MobilePrinterState = .idle,
        reachable: Bool = true,
        acceptingJobs: Bool = true,
        stateReasons: [String] = [],
        alerts: [String] = [],
        trays: [MobilePrinterTray] = [],
        markers: [MobilePrinterMarker] = [],
        queuedJobCount: Int = 0,
        blockingErrors: [String] = [],
        warnings: [String] = []
    ) {
        self.printerId = printerId
        self.state = state
        self.reachable = reachable
        self.acceptingJobs = acceptingJobs
        self.stateReasons = stateReasons
        self.alerts = alerts
        self.trays = trays
        self.markers = markers
        self.queuedJobCount = queuedJobCount
        self.blockingErrors = blockingErrors
        self.warnings = warnings
    }

    /// Status used when the copier cannot be reached (off school Wi-Fi, powered off…).
    public static func unreachable(printerId: String, message: String) -> MobilePrinterStatus {
        MobilePrinterStatus(
            printerId: printerId,
            state: .unknown,
            reachable: false,
            acceptingJobs: false,
            blockingErrors: [message]
        )
    }

    /// Transient IPP findings that block printing unless the teacher explicitly overrides them.
    public var transientBlockMessages: [String] {
        var messages = blockingErrors
        if messages.isEmpty {
            if !reachable {
                messages.append("Copier unreachable — join school Wi-Fi.")
            } else if state == .stopped {
                messages.append("Copier is stopped.")
            } else if !acceptingJobs {
                messages.append("Copier is not accepting jobs.")
            }
        }
        return messages
    }
}

// MARK: - Batch Resolution

public enum MobilePrintAssetKind: String, Codable, Equatable, Hashable, Sendable {
    case pdf
    case image
    case office
}

/// Entry point that opened the Print Batch sheet.
public enum MobilePrintBatchTarget: Codable, Equatable, Hashable, Identifiable, Sendable {
    case timetableDay(isoDate: String)
    case timetableWeekRemaining(weekStartDate: String)
    case lesson(lessonId: String)
    case assetGroup(groupId: String)
    case asset(assetId: String)
    case localPdf(filePath: String, title: String)
    case inboxFile(relativePath: String, filePath: String, title: String, kind: MobilePrintAssetKind)

    public var id: String {
        switch self {
        case .timetableDay(let isoDate): "day:\(isoDate)"
        case .timetableWeekRemaining(let weekStartDate): "week-remaining:\(weekStartDate)"
        case .lesson(let lessonId): "lesson:\(lessonId)"
        case .assetGroup(let groupId): "group:\(groupId)"
        case .asset(let assetId): "asset:\(assetId)"
        case .localPdf(let filePath, _): "local-pdf:\(filePath)"
        case .inboxFile(let relativePath, _, _, _): "inbox-file:\(relativePath)"
        }
    }
}

/// One printable **Asset** row in a resolved batch (already deduplicated across **Slots**).
public struct MobilePrintBatchItem: Codable, Equatable, Hashable, Identifiable, Sendable {
    public var id: String { assetId }
    public let assetId: String
    public let title: String
    public let kind: MobilePrintAssetKind
    public let filename: String?
    /// Absolute on-device Vault path for PDF/image Assets; `nil` for Office Assets.
    public let localFilePath: String?
    /// Slot context pills such as `"Circle Time"` or `"Mon 09:00"`.
    public let slotLabels: [String]
    public let profileId: String?
    public let profileName: String?
    /// Effective settings: Print Profile + per-Asset overrides + global defaults.
    public let settings: MobilePrintSettings
    /// Non-nil when the Asset is *Already Made* or its `print` Prep Step is already complete.
    public let alreadyReadyReason: String?
    /// `true` when printing an unsaved local preview PDF (ADR-0018) that is not a Vault Asset.
    public let isUnsavedLocalFile: Bool

    public init(
        assetId: String,
        title: String,
        kind: MobilePrintAssetKind,
        filename: String? = nil,
        localFilePath: String? = nil,
        slotLabels: [String] = [],
        profileId: String? = nil,
        profileName: String? = nil,
        settings: MobilePrintSettings = .default,
        alreadyReadyReason: String? = nil,
        isUnsavedLocalFile: Bool = false
    ) {
        self.assetId = assetId
        self.title = title
        self.kind = kind
        self.filename = filename
        self.localFilePath = localFilePath
        self.slotLabels = slotLabels
        self.profileId = profileId
        self.profileName = profileName
        self.settings = settings
        self.alreadyReadyReason = alreadyReadyReason
        self.isUnsavedLocalFile = isUnsavedLocalFile
    }
}

/// Non-printable or unavailable **Asset** (Audio, Text, missing file, uncached Office…).
public struct MobileSkippedPrintItem: Codable, Equatable, Hashable, Identifiable, Sendable {
    public var id: String { assetId }
    public let assetId: String
    public let title: String
    public let reason: String
    public let filename: String?
    /// Vault path used for 1-tap Quick Look when the file exists.
    public let localFilePath: String?

    public init(
        assetId: String,
        title: String,
        reason: String,
        filename: String? = nil,
        localFilePath: String? = nil
    ) {
        self.assetId = assetId
        self.title = title
        self.reason = reason
        self.filename = filename
        self.localFilePath = localFilePath
    }

    public static let officeNotCachedReason = "Office file — schedule & sync with Mac to cache PDF"
}

public struct MobileResolvedPrintBatch: Codable, Equatable, Hashable, Sendable {
    public let target: MobilePrintBatchTarget
    /// Contextual sheet title such as `Print Tuesday` or `Print Remaining`.
    public let title: String
    /// Timetable Week used to auto-complete the `print` Prep Step; `nil` outside a Timetable Week.
    public let weekStartDate: String?
    public let items: [MobilePrintBatchItem]
    public let skipped: [MobileSkippedPrintItem]

    public init(
        target: MobilePrintBatchTarget,
        title: String,
        weekStartDate: String? = nil,
        items: [MobilePrintBatchItem],
        skipped: [MobileSkippedPrintItem] = []
    ) {
        self.target = target
        self.title = title
        self.weekStartDate = weekStartDate
        self.items = items
        self.skipped = skipped
    }
}

// MARK: - Preparation & Submission

/// File a print job is built from, resolved by Rust with strict Vault/cache path confinement.
public struct MobilePrintSourceDocument: Equatable, Hashable, Sendable {
    public enum Format: String, Equatable, Hashable, Sendable {
        case pdf
        case image
    }

    public let url: URL
    public let format: Format

    public init(url: URL, format: Format) {
        self.url = url
        self.format = format
    }
}

/// Final PDF bytes (page range sliced, scaled, paper-sized on-device with `PDFKit`) plus the
/// printer-side options Rust frames into PJL. `settings.pageRange` is always `nil` here because
/// the range has already been applied to `pdfData`.
public struct MobilePreparedPrintJob: Equatable, Sendable {
    public let itemId: String
    public let assetId: String
    public let title: String
    public let pdfData: Data
    public let pageCount: Int
    public let sheetCount: Int
    public let settings: MobilePrintSettings

    public init(
        itemId: String,
        assetId: String,
        title: String,
        pdfData: Data,
        pageCount: Int,
        sheetCount: Int,
        settings: MobilePrintSettings
    ) {
        self.itemId = itemId
        self.assetId = assetId
        self.title = title
        self.pdfData = pdfData
        self.pageCount = pageCount
        self.sheetCount = sheetCount
        self.settings = settings
    }
}

public struct MobilePrintSubmissionOutcome: Equatable, Hashable, Sendable {
    public let itemId: String
    /// IPP/PJL job reference when the copier reports one.
    public let jobReference: String?
    public let bytesSent: Int

    public init(itemId: String, jobReference: String? = nil, bytesSent: Int = 0) {
        self.itemId = itemId
        self.jobReference = jobReference
        self.bytesSent = bytesSent
    }
}

public enum MobilePrintError: Error, Equatable, Hashable, Sendable, LocalizedError {
    case unavailable
    case printerNotFound(String)
    case authMissing(String)
    case unreachable(String)
    case fileMissing(String)
    case officePdfNotCached(String)
    case invalidDocument(String)
    case submissionFailed(String)
    case cancelled

    public var errorDescription: String? {
        switch self {
        case .unavailable:
            "Direct printing isn't available yet. Pair with your Mac and sync to provision the copier."
        case .printerNotFound(let name):
            "Printer \(name) is no longer provisioned. Re-sync with your Mac."
        case .authMissing(let name):
            "\(name) has no copier login on this iPhone. Re-sync with your Mac."
        case .unreachable(let detail):
            "Couldn't reach the copier: \(detail)"
        case .fileMissing(let title):
            "\(title) is missing from the Vault."
        case .officePdfNotCached(let title):
            "\(title) has no cached PDF. Schedule it and sync with your Mac."
        case .invalidDocument(let detail):
            detail
        case .submissionFailed(let detail):
            detail
        case .cancelled:
            "Printing was interrupted."
        }
    }
}

/// State machine shared by `PrintBatchStore` and the Print Batch sheet.
public enum MobilePrintBatchState: Equatable, Sendable {
    case idle
    case loading
    case preparing(current: Int, total: Int, label: String)
    case submitting(current: Int, total: Int, label: String)
    case completed(sentCount: Int, prepMarkedCount: Int)
    case halted(sentCount: Int, failedItemId: String?, remainingCount: Int, error: String)

    public var isRunning: Bool {
        switch self {
        case .loading, .preparing, .submitting: true
        case .idle, .completed, .halted: false
        }
    }
}

// MARK: - Port

/// Thin `Sendable`, `nonisolated` seam between the SwiftUI Print Batch UI and the Rust-backed
/// direct-print engine (raw TCP `9100` PJL + PDF submission, IPP `631` telemetry, Vault batch
/// resolution, Office PDF cache). The live adapter lives with the Rust integration; tests supply
/// a thin fake.
///
/// Blocking Rust/network work must be exported as UniFFI `async fn` or hopped onto a dedicated
/// queue — never run synchronously on `MainActor` or Swift's cooperative pool.
public protocol MobilePrintPort: Sendable {
    /// Printers provisioned from the paired MacBook (empty until first sync).
    func listProvisionedPrinters() async throws -> [ProvisionedPrinter]

    /// Vault **Print Profiles** (read-only on iPhone).
    func listPrintProfiles() async throws -> [MobilePrintProfile]

    /// Resolves a Timetable day / remaining-week / Lesson / Asset Group / Asset into a
    /// deduplicated batch with effective settings. Office Assets are returned as `.office` items;
    /// the UI classifies uncached ones via ``cachedOfficePdfURL(assetId:)``.
    func resolveBatch(target: MobilePrintBatchTarget) async throws -> MobileResolvedPrintBatch

    /// Live IPP telemetry. Never throws: failures are reported as `reachable == false`.
    func queryPrinterStatus(printerId: String) async -> MobilePrinterStatus

    /// Out-of-Vault iPhone Office PDF cache lookup; `nil` when the converted PDF isn't synced.
    func cachedOfficePdfURL(assetId: String) async -> URL?

    /// Resolves the printable source file for an item with strict path confinement (Vault file for
    /// PDF/image Assets, cached PDF for Office Assets).
    func preparePdfForItem(_ item: MobilePrintBatchItem) async throws -> MobilePrintSourceDocument

    /// Frames `job.pdfData` with PJL auth/layout and streams it to the copier. Must honor
    /// `cancellation` (set when iOS expires background execution time).
    func submitPreparedJob(
        _ job: MobilePreparedPrintJob,
        printerId: String,
        cancellation: CubbySyncCancellation
    ) async throws -> MobilePrintSubmissionOutcome

    /// Persists per-Asset overrides (and the linked Print Profile) in the Vault.
    func saveAssetPrintDefaults(
        assetId: String,
        profileId: String?,
        overrides: MobilePrintSettingsPatch
    ) async throws

    /// Marks the weekly `print` Prep Step complete for `assetIds`; returns how many were updated.
    func markPrintPrepStepsComplete(weekStartDate: String, assetIds: [String]) async throws -> Int
}

/// Default port so `CubbyAppEnvironment` boots cleanly before the live adapter is plugged in.
public struct UnavailableMobilePrintPort: MobilePrintPort {
    public init() {}

    public func listProvisionedPrinters() async throws -> [ProvisionedPrinter] { [] }

    public func listPrintProfiles() async throws -> [MobilePrintProfile] { [] }

    public func resolveBatch(target: MobilePrintBatchTarget) async throws -> MobileResolvedPrintBatch {
        throw MobilePrintError.unavailable
    }

    public func queryPrinterStatus(printerId: String) async -> MobilePrinterStatus {
        .unreachable(printerId: printerId, message: "Direct printing isn't available yet.")
    }

    public func cachedOfficePdfURL(assetId: String) async -> URL? { nil }

    public func preparePdfForItem(_ item: MobilePrintBatchItem) async throws -> MobilePrintSourceDocument {
        throw MobilePrintError.unavailable
    }

    public func submitPreparedJob(
        _ job: MobilePreparedPrintJob,
        printerId: String,
        cancellation: CubbySyncCancellation
    ) async throws -> MobilePrintSubmissionOutcome {
        throw MobilePrintError.unavailable
    }

    public func saveAssetPrintDefaults(
        assetId: String,
        profileId: String?,
        overrides: MobilePrintSettingsPatch
    ) async throws {
        throw MobilePrintError.unavailable
    }

    public func markPrintPrepStepsComplete(weekStartDate: String, assetIds: [String]) async throws -> Int {
        throw MobilePrintError.unavailable
    }
}
