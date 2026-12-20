import Foundation

// MARK: - Direct Copier Network Transport Port (`ADR-0017`)

/// Thin `Sendable`, `nonisolated` network I/O seam for direct school-copier communication
/// (`ADR-0017`): unauthenticated IPP `631` readiness/tray/toner queries and raw TCP `9100`
/// PJL + PDF job submission.
///
/// Receives `FfiProvisionedPrinter` (hydrated inside `MobilePrintCoordinator` from
/// `ProvisionedPrinterStore` + `KeychainStore`) so opaque Konica Minolta `@PJL SET` auth
/// lines stay strictly behind Keychain and never leak into SwiftUI or `PrintBatchStore`.
public protocol DirectPrinterTransport: Sendable {
    /// Queries live unauthenticated IPP `631` status for `printer`.
    func queryStatus(
        printer: FfiProvisionedPrinter,
        timeoutMs: UInt32?
    ) async throws -> FfiPrinterStatus

    /// Frames `pdfBytes` with PJL auth/layout and streams the job to `printer` over TCP `9100`.
    func submitJob(
        printer: FfiProvisionedPrinter,
        jobName: String,
        settings: FfiPrintSettings,
        pdfBytes: Data,
        timeoutMs: UInt32?
    ) async throws -> FfiDirectJobSubmission
}

/// Production `DirectPrinterTransport` forwarding IPP `631` status queries and TCP `9100`
/// PJL + PDF submissions directly to `CubbyClient` (`CubbyCore.xcframework`).
public struct RustDirectPrinterTransport: DirectPrinterTransport {
    private let client: CubbyClient

    public init(client: CubbyClient) {
        self.client = client
    }

    public func queryStatus(
        printer: FfiProvisionedPrinter,
        timeoutMs: UInt32?
    ) async throws -> FfiPrinterStatus {
        try await client.queryDirectPrinterStatus(printer: printer, timeoutMs: timeoutMs)
    }

    public func submitJob(
        printer: FfiProvisionedPrinter,
        jobName: String,
        settings: FfiPrintSettings,
        pdfBytes: Data,
        timeoutMs: UInt32?
    ) async throws -> FfiDirectJobSubmission {
        try await client.submitDirectPjlPdfJob(
            printer: printer,
            jobName: jobName,
            settings: settings,
            pdfBytes: pdfBytes,
            timeoutMs: timeoutMs
        )
    }
}

// MARK: - Swift-Only Print Target & Error Types

/// UI entry point that opened the Print Batch sheet.
///
/// Includes native iPhone-only targets (`.localPdf` for **Temporary Previews** and `.inboxFile`
/// for untriaged **Inbox** items) that have no `FfiPrintBatchTarget` equivalent and remain
/// excluded from embedded MCP (`ADR-0017`).
public enum MobilePrintBatchTarget: Equatable, Hashable, Identifiable, Sendable {
    case timetableDay(isoDate: String)
    case timetableWeekRemaining(weekStartDate: String)
    case lesson(lessonId: String)
    case assetGroup(groupId: String)
    case asset(assetId: String)
    case localPdf(filePath: String, title: String)
    case inboxFile(relativePath: String, filePath: String, title: String, kind: MobileAssetKind)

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

    /// `true` when printing an unsaved **Temporary Preview** or untriaged **Inbox** file that is
    /// not a Vault **Asset** (disables *Save as Default* and weekly **Prep Step** completion).
    public var isUnsavedLocalFile: Bool {
        switch self {
        case .localPdf, .inboxFile: true
        case .timetableDay, .timetableWeekRemaining, .lesson, .assetGroup, .asset: false
        }
    }
}

public enum MobilePrintError: Error, Equatable, Hashable, Sendable, LocalizedError {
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
