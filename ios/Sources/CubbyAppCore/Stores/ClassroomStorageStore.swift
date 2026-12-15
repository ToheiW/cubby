import CubbyClient
import Foundation
import Observation
import os

/// `@Observable` `@MainActor` store backing **Settings → Classroom Storage** (`ADR-0020`, Ticket 07).
///
/// Reads on-iPhone Vault + local `FaceCache` byte metrics from `CubbyClient`, surfaces
/// unpaired/unsynced offload safety refusals, performs safe local offloading of archived
/// **Semesters**, and clears the device-local `FaceCache` without affecting `vault.db`.
@Observable
public final class ClassroomStorageStore {
    public private(set) var summary: MobileClassroomStorageSummary?
    public private(set) var offloadEligibility: MobileOffloadEligibility?
    public private(set) var isLoading = false
    public private(set) var isOffloading = false
    public private(set) var offloadingSemesterId: String?
    public private(set) var isClearingFaceCache = false
    public private(set) var lastOffloadResult: MobileOffloadArchivedPhotosResult?
    public private(set) var lastClearFaceCacheResult: MobileClearLocalFaceCacheResult?
    public private(set) var statusMessage: String?
    public private(set) var errorMessage: String?

    public var onVaultDidMutate: (@MainActor () -> Void)?
    public var onBeforeClearFaceCache: (@MainActor () async -> Void)?
    public var onFaceCacheDidClear: (@MainActor () -> Void)?

    private var client: CubbyClient
    private var loadGeneration: UInt64 = 0
    private var clientGeneration: UInt64 = 0

    public init(
        client: CubbyClient,
        onVaultDidMutate: (@MainActor () -> Void)? = nil,
        onBeforeClearFaceCache: (@MainActor () async -> Void)? = nil,
        onFaceCacheDidClear: (@MainActor () -> Void)? = nil
    ) {
        self.client = client
        self.onVaultDidMutate = onVaultDidMutate
        self.onBeforeClearFaceCache = onBeforeClearFaceCache
        self.onFaceCacheDidClear = onFaceCacheDidClear
    }

    public func attachClient(_ newClient: CubbyClient) {
        loadGeneration &+= 1
        clientGeneration &+= 1
        self.client = newClient
        summary = nil
        offloadEligibility = nil
        isLoading = false
        isOffloading = false
        offloadingSemesterId = nil
        isClearingFaceCache = false
        lastOffloadResult = nil
        lastClearFaceCacheResult = nil
        statusMessage = nil
        errorMessage = nil
    }

    // MARK: - Derived Breakdown Metrics

    public var semesters: [MobileSemesterStorageSummary] {
        summary?.semesters ?? []
    }

    public var archivedSemesters: [MobileSemesterStorageSummary] {
        semesters.filter(\.archived)
    }

    public var activeSemesters: [MobileSemesterStorageSummary] {
        semesters.filter { !$0.archived }
    }

    public var reclaimableArchivedBytes: UInt64 {
        archivedSemesters.reduce(0) { $0 &+ $1.onDiskBytes }
    }

    public var reclaimableArchivedPhotoCount: UInt32 {
        archivedSemesters.reduce(0) { $0 &+ $1.onDiskPhotoCount }
    }

    /// Total on-iPhone footprint across the private **Vault** and out-of-Vault **Face Cache**.
    public var totalOnPhoneBytes: UInt64 {
        guard let summary else { return 0 }
        return summary.totalVaultBytes &+ summary.faceCacheBytes
    }

    public var canOffloadAllArchivedSemesters: Bool {
        offloadEligibility?.eligible == true
            && reclaimableArchivedPhotoCount > 0
            && !isOffloading
            && !isClearingFaceCache
    }

    public func canOffloadSemester(_ semester: MobileSemesterStorageSummary) -> Bool {
        semester.archived
            && offloadEligibility?.eligible == true
            && semester.onDiskPhotoCount > 0
            && !isOffloading
            && !isClearingFaceCache
    }

    /// Calm human-readable explanation whenever offloading is unavailable or blocked.
    public var offloadDisabledReason: String? {
        if let eligibility = offloadEligibility, !eligibility.eligible {
            if let message = eligibility.message, !message.isEmpty {
                return message
            }
            if eligibility.reasons.contains(.notPaired) {
                return "Pair and sync with your MacBook before offloading archived photos."
            }
            return "Sync your pending local changes with your MacBook before offloading archived photos."
        }
        if summary != nil {
            if archivedSemesters.isEmpty {
                return "No archived Semesters on this iPhone yet."
            }
            if reclaimableArchivedPhotoCount == 0 {
                return "All archived Semester photos are already offloaded."
            }
        }
        return nil
    }

    public nonisolated static func formattedBytes(_ bytes: UInt64) -> String {
        ByteCountFormatter.string(
            fromByteCount: Int64(min(bytes, UInt64(Int64.max))),
            countStyle: .file
        )
    }

    // MARK: - Loading & Actions

    public func load() async {
        await fetchMetrics(showLoading: summary == nil)
    }

    public func refresh() async {
        await fetchMetrics(showLoading: false)
    }

    private func fetchMetrics(showLoading: Bool) async {
        loadGeneration &+= 1
        let generation = loadGeneration
        let activeClient = client
        if showLoading {
            isLoading = true
        }
        errorMessage = nil

        do {
            async let loadedSummary = activeClient.classroomStorageSummary()
            async let loadedEligibility = activeClient.checkMobileOffloadEligibility()
            let (summaryValue, eligibilityValue) = try await (loadedSummary, loadedEligibility)
            guard generation == loadGeneration else { return }
            summary = summaryValue
            offloadEligibility = eligibilityValue
            isLoading = false
        } catch {
            guard generation == loadGeneration else { return }
            isLoading = false
            errorMessage = error.localizedDescription
            CubbyLog.ui.error(
                "ClassroomStorageStore failed loading metrics: \(error.localizedDescription, privacy: .private)"
            )
        }
    }

    public func offloadArchivedSemesters() async {
        await performOffload(semesterId: nil, semesterName: nil)
    }

    public func offloadSemester(id semesterId: String) async {
        let name = semesters.first(where: { $0.semesterId == semesterId })?.name
        await performOffload(semesterId: semesterId, semesterName: name)
    }

    private func performOffload(semesterId: String?, semesterName: String?) async {
        guard !isOffloading && !isClearingFaceCache else { return }
        let gen = clientGeneration
        let activeClient = client
        isOffloading = true
        offloadingSemesterId = semesterId
        errorMessage = nil
        statusMessage = nil
        defer {
            if gen == clientGeneration {
                isOffloading = false
                offloadingSemesterId = nil
            }
        }

        do {
            let result = try await activeClient.offloadArchivedSemesterPhotos(semesterId: semesterId)
            guard gen == clientGeneration else { return }
            lastOffloadResult = result
            await refresh()
            guard gen == clientGeneration else { return }
            onVaultDidMutate?()

            if result.offloadedPhotoCount == 0 {
                statusMessage = "No on-iPhone archived photos needed offloading."
            } else {
                let countLabel = "\(result.offloadedPhotoCount) photo\(result.offloadedPhotoCount == 1 ? "" : "s")"
                let bytesLabel = Self.formattedBytes(result.bytesReclaimed)
                if let semesterName {
                    statusMessage = "Offloaded \(countLabel) from \(semesterName) (\(bytesLabel) reclaimed)."
                } else {
                    statusMessage = "Offloaded \(countLabel), reclaiming \(bytesLabel)."
                }
            }
        } catch {
            guard gen == clientGeneration else { return }
            errorMessage = error.localizedDescription
            CubbyLog.ui.error(
                "ClassroomStorageStore failed offloading archived photos: \(error.localizedDescription, privacy: .private)"
            )
        }
    }

    public func clearLocalFaceCache() async {
        guard !isClearingFaceCache && !isOffloading else { return }
        let gen = clientGeneration
        let activeClient = client
        isClearingFaceCache = true
        errorMessage = nil
        statusMessage = nil
        defer {
            if gen == clientGeneration {
                isClearingFaceCache = false
            }
        }

        do {
            if let onBeforeClearFaceCache {
                await onBeforeClearFaceCache()
                guard gen == clientGeneration else { return }
            }
            let result = try await activeClient.clearLocalFaceCache()
            guard gen == clientGeneration else { return }
            lastClearFaceCacheResult = result
            await refresh()
            guard gen == clientGeneration else { return }
            onFaceCacheDidClear?()

            if result.bytesReclaimed > 0 {
                statusMessage = "Cleared local Face Cache (\(Self.formattedBytes(result.bytesReclaimed)) reclaimed)."
            } else {
                statusMessage = "Cleared local Face Cache."
            }
        } catch {
            guard gen == clientGeneration else { return }
            errorMessage = error.localizedDescription
            CubbyLog.ui.error(
                "ClassroomStorageStore failed clearing local Face Cache: \(error.localizedDescription, privacy: .private)"
            )
        }
    }
}
