import CubbyClient
import Foundation
import Observation
import os

/// In-memory photo payload staged by `PhotosPicker` (or test fixtures) prior to copying into
/// `classroom_photos/photos/` via `CubbyClient` with SHA-256 verification.
public nonisolated struct StagedPhotoPayload: Equatable, Sendable {
    public let filename: String
    public let data: Data
    public let capturedAt: String?

    public init(filename: String, data: Data, capturedAt: String? = nil) {
        self.filename = filename
        self.data = data
        self.capturedAt = capturedAt
    }
}

/// Ephemeral single-album "Pick for Parents" coverage snapshot computed purely in memory
/// (never persisted or synced to `vault.db`).
public nonisolated struct ParentAlbumCoverageSummary: Equatable, Sendable {
    /// IDs of selected photos in display order.
    public let selectedPhotoIds: [String]
    /// Rostered student IDs who appear in at least one tagged photo in this Activity.
    public let taggedStudentIds: Set<String>
    /// Student IDs covered by at least one currently selected photo (including multi-student group shots).
    public let coveredStudentIds: Set<String>
    /// Rostered student IDs who have tagged photos in this Activity but are not yet covered by any pick.
    public let uncoveredTaggedStudentIds: [String]
    /// Ready-to-share local file URLs (in grid order) for `UIActivityViewController`.
    public let shareFileURLs: [URL]

    public var selectedPhotoCount: Int { selectedPhotoIds.count }
    public var coveredTaggedCount: Int { coveredStudentIds.intersection(taggedStudentIds).count }
    public var totalTaggedCount: Int { taggedStudentIds.count }
    public var allTaggedStudentsCovered: Bool {
        totalTaggedCount > 0 && uncoveredTaggedStudentIds.isEmpty
    }

    public init(
        selectedPhotoIds: [String],
        taggedStudentIds: Set<String>,
        coveredStudentIds: Set<String>,
        uncoveredTaggedStudentIds: [String],
        shareFileURLs: [URL]
    ) {
        self.selectedPhotoIds = selectedPhotoIds
        self.taggedStudentIds = taggedStudentIds
        self.coveredStudentIds = coveredStudentIds
        self.uncoveredTaggedStudentIds = uncoveredTaggedStudentIds
        self.shareFileURLs = shareFileURLs
    }
}

/// Image-only action capabilities and calm placeholder copy derived from `MobileClassroomPhoto.fileState`.
public nonisolated struct ClassroomPhotoActionAvailability: Equatable, Sendable {
    public let fileState: MobilePhotoFileState
    public let canShare: Bool
    public let canPickForParents: Bool
    public let canSetAsCover: Bool
    public let canRunFaceAnalysis: Bool
    public let placeholderTitle: String?
    public let placeholderSystemImage: String?
    public let placeholderDetail: String?

    public init(photo: MobileClassroomPhoto) {
        self.fileState = photo.fileState
        let hasLocalImage = photo.fileState == .available
            && !photo.isMissing
            && !(photo.localFilePath?.isEmpty ?? true)
        self.canShare = hasLocalImage
        self.canPickForParents = hasLocalImage
        self.canSetAsCover = hasLocalImage
        self.canRunFaceAnalysis = hasLocalImage
        switch photo.fileState {
        case .available:
            self.placeholderTitle = nil
            self.placeholderSystemImage = nil
            self.placeholderDetail = nil
        case .offloaded:
            self.placeholderTitle = "Archived on MacBook"
            self.placeholderSystemImage = "laptopcomputer"
            self.placeholderDetail = "Stored safely on your MacBook. Unarchive this Semester on MacBook to re-download."
        case .pruned:
            self.placeholderTitle = "Archived externally"
            self.placeholderSystemImage = "archivebox"
            self.placeholderDetail = "Removed from Cubby after external archiving. Tags, roster counts, and report selections remain intact."
        }
    }
}

/// Pure value-type ephemeral selection state for **"Pick for Parents"** single-album sharing.
///
/// Checking any photo (including group photos tagged with multiple students) immediately marks
/// every tagged child covered on the Activity Roster so no child is missed before opening the
/// native iOS Share Sheet (`UIActivityViewController`).
public nonisolated struct ParentAlbumSelection: Equatable, Sendable {
    public private(set) var isActive: Bool
    public private(set) var selectedPhotoIds: Set<String>

    public init(isActive: Bool = false, selectedPhotoIds: Set<String> = []) {
        self.isActive = isActive
        self.selectedPhotoIds = selectedPhotoIds
    }

    public mutating func begin() {
        isActive = true
    }

    public mutating func end() {
        isActive = false
        selectedPhotoIds.removeAll()
    }

    public mutating func toggle(photoId: String) {
        if !isActive {
            isActive = true
        }
        if selectedPhotoIds.contains(photoId) {
            selectedPhotoIds.remove(photoId)
        } else {
            selectedPhotoIds.insert(photoId)
        }
    }

    public mutating func toggle(photo: MobileClassroomPhoto) {
        guard ClassroomPhotoActionAvailability(photo: photo).canPickForParents else {
            return
        }
        toggle(photoId: photo.id)
    }

    public mutating func clearSelection() {
        selectedPhotoIds.removeAll()
    }

    /// Prunes IDs that no longer exist after a refresh/delete.
    public mutating func prune(validPhotoIds: Set<String>) {
        selectedPhotoIds.formIntersection(validPhotoIds)
    }

    /// Prunes IDs that no longer exist or are no longer available locally.
    public mutating func prune(validPhotos: [MobileClassroomPhoto]) {
        let validIds = Set(
            validPhotos
                .filter { ClassroomPhotoActionAvailability(photo: $0).canPickForParents }
                .map(\.id)
        )
        selectedPhotoIds.formIntersection(validIds)
    }

    public func isSelected(_ photoId: String) -> Bool {
        selectedPhotoIds.contains(photoId)
    }

    /// Computes live student coverage across all selected photos (including group photos).
    public func coverage(
        photos: [MobileClassroomPhoto],
        roster: [MobileActivityRosterStudent]
    ) -> ParentAlbumCoverageSummary {
        var taggedStudentIds: Set<String> = []
        var coveredStudentIds: Set<String> = []
        var orderedSelectedIds: [String] = []
        var shareURLs: [URL] = []

        for photo in photos {
            for tag in photo.tags {
                taggedStudentIds.insert(tag.studentId)
            }
            if selectedPhotoIds.contains(photo.id) {
                orderedSelectedIds.append(photo.id)
                for tag in photo.tags {
                    coveredStudentIds.insert(tag.studentId)
                }
                if let path = photo.localFilePath, !path.isEmpty, !photo.isMissing {
                    shareURLs.append(URL(fileURLWithPath: path))
                }
            }
        }

        let uncoveredTaggedStudentIds = roster
            .map(\.studentId)
            .filter { taggedStudentIds.contains($0) && !coveredStudentIds.contains($0) }

        return ParentAlbumCoverageSummary(
            selectedPhotoIds: orderedSelectedIds,
            taggedStudentIds: taggedStudentIds,
            coveredStudentIds: coveredStudentIds,
            uncoveredTaggedStudentIds: uncoveredTaggedStudentIds,
            shareFileURLs: shareURLs
        )
    }

    /// Computes a stable initial ordering of tagged student IDs for grouped Pick-for-Parents rows:
    /// uncovered tagged students first, then covered tagged students, alphabetical within each group.
    public func initialRowStudentOrder(
        photos: [MobileClassroomPhoto],
        roster: [MobileActivityRosterStudent]
    ) -> [String] {
        let cov = coverage(photos: photos, roster: roster)
        let taggedStudents = roster.filter { cov.taggedStudentIds.contains($0.studentId) }
        return taggedStudents
            .sorted { lhs, rhs in
                let lhsCovered = cov.coveredStudentIds.contains(lhs.studentId)
                let rhsCovered = cov.coveredStudentIds.contains(rhs.studentId)
                if lhsCovered != rhsCovered {
                    return !lhsCovered
                }
                return lhs.shortName.localizedCaseInsensitiveCompare(rhs.shortName) == .orderedAscending
            }
            .map(\.studentId)
    }

    /// Groups activity photos into per-student rows using a stable `rowOrder` (preventing rows from
    /// jumping under the user's thumb while picking), plus trailing untagged photos and untagged students.
    public func groupedRows(
        photos: [MobileClassroomPhoto],
        roster: [MobileActivityRosterStudent],
        rowOrder: [String],
        uncoveredOnly: Bool = false
    ) -> ParentAlbumGroupedRows {
        var photosByStudent: [String: [MobileClassroomPhoto]] = [:]
        var untaggedPhotos: [MobileClassroomPhoto] = []

        for photo in photos {
            if photo.tags.isEmpty {
                untaggedPhotos.append(photo)
            } else {
                var seenStudentIds: Set<String> = []
                for tag in photo.tags where seenStudentIds.insert(tag.studentId).inserted {
                    photosByStudent[tag.studentId, default: []].append(photo)
                }
            }
        }

        let rosterById = Dictionary(uniqueKeysWithValues: roster.map { ($0.studentId, $0) })
        var orderedIds: [String] = []
        var seenOrderIds: Set<String> = []
        for id in rowOrder where photosByStudent[id] != nil && rosterById[id] != nil {
            if seenOrderIds.insert(id).inserted {
                orderedIds.append(id)
            }
        }
        for student in roster where photosByStudent[student.studentId] != nil {
            if seenOrderIds.insert(student.studentId).inserted {
                orderedIds.append(student.studentId)
            }
        }

        let studentRows: [ParentAlbumStudentRow] = orderedIds.compactMap { studentId in
            guard let student = rosterById[studentId],
                  let studentPhotos = photosByStudent[studentId],
                  !studentPhotos.isEmpty
            else {
                return nil
            }
            let pickedCount = studentPhotos.reduce(0) { acc, photo in
                acc + (selectedPhotoIds.contains(photo.id) ? 1 : 0)
            }
            let row = ParentAlbumStudentRow(
                student: student,
                photos: studentPhotos,
                pickedCount: pickedCount
            )
            if uncoveredOnly && row.isCovered {
                return nil
            }
            return row
        }

        let untaggedStudents = roster.filter { photosByStudent[$0.studentId] == nil }
        return ParentAlbumGroupedRows(
            studentRows: studentRows,
            untaggedPhotos: untaggedPhotos,
            untaggedStudents: untaggedStudents
        )
    }

    /// Formats companion student names for a group photo inside a student's row (e.g. `"with Noah"` or `"with Noah +1"`).
    public static func companionNamesLabel(
        in photo: MobileClassroomPhoto,
        excluding studentId: String
    ) -> String? {
        var others: [String] = []
        var seen: Set<String> = [studentId]
        for tag in photo.tags where seen.insert(tag.studentId).inserted {
            others.append(tag.studentShortName)
        }
        guard let first = others.first else { return nil }
        if others.count == 1 {
            return "with \(first)"
        }
        return "with \(first) +\(others.count - 1)"
    }
}

/// One student's horizontal photo row inside **Pick for Parents** mode.
public nonisolated struct ParentAlbumStudentRow: Identifiable, Equatable, Sendable {
    public let student: MobileActivityRosterStudent
    public let photos: [MobileClassroomPhoto]
    public let pickedCount: Int

    public var id: String { student.studentId }
    public var isCovered: Bool { pickedCount > 0 }

    public init(
        student: MobileActivityRosterStudent,
        photos: [MobileClassroomPhoto],
        pickedCount: Int
    ) {
        self.student = student
        self.photos = photos
        self.pickedCount = pickedCount
    }
}

/// Complete grouped-by-student model for **Pick for Parents** mode.
public nonisolated struct ParentAlbumGroupedRows: Equatable, Sendable {
    public let studentRows: [ParentAlbumStudentRow]
    public let untaggedPhotos: [MobileClassroomPhoto]
    public let untaggedStudents: [MobileActivityRosterStudent]

    public init(
        studentRows: [ParentAlbumStudentRow],
        untaggedPhotos: [MobileClassroomPhoto],
        untaggedStudents: [MobileActivityRosterStudent]
    ) {
        self.studentRows = studentRows
        self.untaggedPhotos = untaggedPhotos
        self.untaggedStudents = untaggedStudents
    }
}

/// Grid filter for **Classroom Photos** inside a **Photo Activity**.
///
/// In `.all` mode, untagged photos are sorted to the top (preserving relative order within
/// untagged and tagged groups) so photos without a recognised face aren't missed.
public nonisolated enum ActivityPhotoFilter: Equatable, Sendable {
    case all
    case untagged
    case student(String)

    public var studentId: String? {
        if case .student(let id) = self {
            return id
        }
        return nil
    }

    public func apply(to photos: [MobileClassroomPhoto]) -> [MobileClassroomPhoto] {
        switch self {
        case .all:
            let untagged = photos.filter { $0.tags.isEmpty }
            let tagged = photos.filter { !$0.tags.isEmpty }
            return untagged + tagged
        case .untagged:
            return photos.filter { $0.tags.isEmpty }
        case .student(let studentId):
            return photos.filter { photo in
                photo.tags.contains(where: { $0.studentId == studentId })
            }
        }
    }
}

/// `@Observable` `@MainActor` store powering Tab 2's **`Class → Photos`** segment (`ADR-0016`,
/// Phase 3 Ticket 04).
///
/// Manages quiet active-**Semester** auto-selection (surfacing a switcher only when >1 unarchived
/// Semester exists), `Unassigned (N)` filing (surfaced only when `N > 0`), **Photo Activity**
/// CRUD + **Set as Cover**, multi-select `PhotosPicker` file staging, manual coverage + upward-only
/// **`Sync count ↑`**, manual **Photo Tag** toggles, and optional **`★ Report`** selections.
@Observable
public final class ClassPhotosStore {
    public private(set) var photosView: ClassPhotosView?
    public private(set) var selectedClassId: String?
    public private(set) var selectedSemesterId: String?
    public var categoryFilter: MobileActivityCategory?
    public private(set) var isLoading = false
    public private(set) var isImporting = false
    public private(set) var errorMessage: String?
    public private(set) var refreshRevision: UInt64 = 0

    public var onVaultDidMutate: (@MainActor () -> Void)?
    public var onPhotosImported: (@MainActor (_ activityId: String?, _ photos: [MobileClassroomPhoto]) -> Void)?
    public var onActivitiesUpdated: (@MainActor () -> Void)?

    private var client: CubbyClient
    private let defaultTodayOverride: String?
    private var loadGeneration: UInt64 = 0

    public init(
        client: CubbyClient,
        todayOverride: String? = nil,
        onVaultDidMutate: (@MainActor () -> Void)? = nil
    ) {
        self.client = client
        self.defaultTodayOverride = todayOverride
        self.onVaultDidMutate = onVaultDidMutate
    }

    public func attachClient(_ newClient: CubbyClient) {
        self.client = newClient
        loadGeneration &+= 1
        photosView = nil
        selectedClassId = nil
        selectedSemesterId = nil
        categoryFilter = nil
        isLoading = false
        isImporting = false
        errorMessage = nil
    }

    // MARK: - Derived Read Models

    public var activeClasses: [MobileClassSummary] {
        photosView?.activeClasses ?? []
    }

    public var selectedClass: MobileClassSummary? {
        photosView?.selectedClass
    }

    public var hasNoClasses: Bool {
        photosView != nil && activeClasses.isEmpty
    }

    public var effectiveTodayISO: String {
        photosView?.today ?? defaultTodayOverride ?? CubbyISODate.todayISO()
    }

    public var suggestedSemesterName: String {
        photosView?.suggestedSemesterName ?? "2026–27 Fall"
    }

    public var semesters: [MobileSemester] {
        photosView?.semesters ?? []
    }

    public var selectedSemester: MobileSemester? {
        photosView?.selectedSemester
    }

    public var hasNoSemesters: Bool {
        photosView != nil && semesters.isEmpty
    }

    /// True only when >1 unarchived Semester exists (controls visibility of the quiet Semester switcher).
    public var hasMultipleSemesters: Bool {
        semesters.count > 1
    }

    public var activities: [MobilePhotoActivitySummary] {
        photosView?.activities ?? []
    }

    public var filteredActivities: [MobilePhotoActivitySummary] {
        guard let filter = categoryFilter else {
            return activities
        }
        return activities.filter { $0.category == filter }
    }

    public var unassignedPhotos: [MobileClassroomPhoto] {
        photosView?.unassignedPhotos ?? []
    }

    public var unassignedCount: Int {
        Int(photosView?.unassignedCount ?? 0)
    }

    /// `Unassigned (N)` is surfaced only when `N > 0`.
    public var hasUnassignedPhotos: Bool {
        unassignedCount > 0
    }

    public nonisolated func actionAvailability(
        for photo: MobileClassroomPhoto
    ) -> ClassroomPhotoActionAvailability {
        ClassroomPhotoActionAvailability(photo: photo)
    }

    public nonisolated func canPickForParents(photos: [MobileClassroomPhoto]) -> Bool {
        photos.contains { actionAvailability(for: $0).canPickForParents }
    }

    public nonisolated func canRunFaceAnalysis(photos: [MobileClassroomPhoto]) -> Bool {
        photos.contains { actionAvailability(for: $0).canRunFaceAnalysis }
    }

    // MARK: - Loading, Silent Semester Resolution & Class Sync

    public func load() async {
        await loadClassPhotos(
            requestedClassId: selectedClassId,
            requestedSemesterId: selectedSemesterId,
            showLoading: photosView == nil
        )
    }

    public func refresh() async {
        await loadClassPhotos(
            requestedClassId: selectedClassId,
            requestedSemesterId: selectedSemesterId,
            showLoading: false
        )
    }

    public func syncSelectedClassId(_ classId: String?) async {
        guard classId != selectedClassId else { return }
        selectedClassId = classId
        await loadClassPhotos(
            requestedClassId: classId,
            requestedSemesterId: selectedSemesterId,
            showLoading: photosView == nil
        )
    }

    public func selectSemester(id: String) async {
        guard id != selectedSemesterId else { return }
        selectedSemesterId = id
        await loadClassPhotos(
            requestedClassId: selectedClassId,
            requestedSemesterId: id,
            showLoading: true
        )
    }

    private func loadClassPhotos(
        requestedClassId: String?,
        requestedSemesterId: String?,
        showLoading: Bool
    ) async {
        loadGeneration &+= 1
        let generation = loadGeneration
        if showLoading {
            isLoading = true
        }
        errorMessage = nil

        do {
            let view = try await client.classPhotos(
                classId: requestedClassId,
                semesterId: requestedSemesterId,
                todayOverride: defaultTodayOverride
            )
            guard generation == loadGeneration else { return }
            photosView = view
            selectedClassId = view.selectedClass?.id
            selectedSemesterId = view.selectedSemester?.id
            refreshRevision &+= 1
            isLoading = false
            onActivitiesUpdated?()
        } catch {
            guard generation == loadGeneration else { return }
            isLoading = false
            errorMessage = error.localizedDescription
            CubbyLog.ui.error(
                "ClassPhotosStore failed loading Class photos: \(error.localizedDescription, privacy: .private)"
            )
        }
    }

    // MARK: - Minimal Zero-Semester Creation

    @discardableResult
    public func createSemester(
        name: String,
        startDate: String? = nil,
        endDate: String? = nil
    ) async throws -> MobileSemester {
        let created = try await client.createSemester(
            CreateMobileSemesterInput(
                name: name,
                startDate: startDate?.trimmingCharacters(in: .whitespacesAndNewlines).nilIfEmpty,
                endDate: endDate?.trimmingCharacters(in: .whitespacesAndNewlines).nilIfEmpty
            )
        )
        selectedSemesterId = created.id
        await refresh()
        onVaultDidMutate?()
        return created
    }

    // MARK: - Photo Activity CRUD & Set as Cover

    @discardableResult
    public func createPhotoActivity(
        name: String,
        activityDate: String? = nil,
        category: MobileActivityCategory? = nil,
        description: String? = nil
    ) async throws -> MobilePhotoActivitySummary {
        guard let classId = selectedClass?.id else {
            throw CubbyFfiError.Validation(message: "No active Class is selected.")
        }
        guard let semesterId = selectedSemester?.id else {
            throw CubbyFfiError.Validation(message: "Create a Semester before adding a Photo Activity.")
        }
        let date = activityDate?.trimmingCharacters(in: .whitespacesAndNewlines).nilIfEmpty
            ?? effectiveTodayISO
        let created = try await client.createPhotoActivity(
            CreateMobilePhotoActivityInput(
                classId: classId,
                semesterId: semesterId,
                name: name,
                activityDate: date,
                description: description?.trimmingCharacters(in: .whitespacesAndNewlines).nilIfEmpty,
                category: category
            )
        )
        await refresh()
        onVaultDidMutate?()
        return created
    }

    @discardableResult
    public func updatePhotoActivity(
        id: String,
        name: String? = nil,
        activityDate: String? = nil,
        category: MobileActivityCategory? = nil,
        clearCategory: Bool = false
    ) async throws -> MobilePhotoActivitySummary {
        let updated = try await client.updatePhotoActivity(
            UpdateMobilePhotoActivityInput(
                id: id,
                name: name,
                activityDate: activityDate,
                category: clearCategory ? nil : category,
                clearCategory: clearCategory
            )
        )
        await refresh()
        onVaultDidMutate?()
        return updated
    }

    @discardableResult
    public func setActivityCover(
        activityId: String,
        fromPhotoId photoId: String
    ) async throws -> MobilePhotoActivitySummary {
        let updated = try await client.setPhotoActivityCover(
            activityId: activityId,
            fromPhotoId: photoId
        )
        await refresh()
        onVaultDidMutate?()
        return updated
    }

    @discardableResult
    public func setActivityCover(
        activityId: String,
        fromFileURL fileURL: URL
    ) async throws -> MobilePhotoActivitySummary {
        let updated = try await client.setPhotoActivityCover(
            activityId: activityId,
            fromFilePath: fileURL.path
        )
        await refresh()
        onVaultDidMutate?()
        return updated
    }

    @discardableResult
    public func setActivityCover(
        activityId: String,
        filename: String,
        data: Data
    ) async throws -> MobilePhotoActivitySummary {
        let updated = try await client.setPhotoActivityCover(
            activityId: activityId,
            filename: filename,
            bytes: data
        )
        await refresh()
        onVaultDidMutate?()
        return updated
    }

    @discardableResult
    public func clearActivityCover(activityId: String) async throws -> MobilePhotoActivitySummary {
        let updated = try await client.clearPhotoActivityCover(activityId: activityId)
        await refresh()
        onVaultDidMutate?()
        return updated
    }

    // MARK: - Activity Detail, Import Staging, Unassigned Filing & Coverage

    public func loadActivityDetail(activityId: String) async throws -> PhotoActivityDetailView {
        try await client.photoActivityDetail(activityId: activityId)
    }

    /// Imports already-staged local files (e.g. from `PhotosPicker` `FileRepresentation`) into
    /// `classroom_photos/photos/` for `activityId` (or `nil` for **Unassigned**).
    @discardableResult
    public func importStagedPhotoFiles(
        activityId: String?,
        fileURLs: [URL],
        capturedAtByPath: [String: String] = [:]
    ) async throws -> [MobileClassroomPhoto] {
        guard !fileURLs.isEmpty else { return [] }
        isImporting = true
        defer { isImporting = false }

        let inputs = fileURLs.map { url in
            ImportMobileClassroomPhotoInput(
                sourcePath: url.path,
                capturedAt: capturedAtByPath[url.path]
            )
        }
        let imported = try await client.importClassroomPhotos(
            activityId: activityId,
            files: inputs
        )
        await refresh()
        if !imported.isEmpty {
            onPhotosImported?(activityId, imported)
        }
        onVaultDidMutate?()
        return imported
    }

    /// Stages in-memory `StagedPhotoPayload` items into an isolated temporary directory, copies
    /// and SHA-256-verifies them into `classroom_photos/photos/`, and cleans up the staging dir.
    @discardableResult
    public func stageAndImportPhotos(
        activityId: String?,
        payloads: [StagedPhotoPayload]
    ) async throws -> [MobileClassroomPhoto] {
        guard !payloads.isEmpty else { return [] }
        isImporting = true
        defer { isImporting = false }

        let (stageDir, inputs) = try await CubbyBlockingExecutor.run {
            let dir = FileManager.default.temporaryDirectory
                .appendingPathComponent("cubby-photo-import-\(UUID().uuidString)", isDirectory: true)
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)

            do {
                var stagedInputs: [ImportMobileClassroomPhotoInput] = []
                stagedInputs.reserveCapacity(payloads.count)

                for (idx, payload) in payloads.enumerated() {
                    let safeName = Self.sanitizedStagingFilename(payload.filename, index: idx)
                    let itemDir = dir.appendingPathComponent("item-\(idx)", isDirectory: true)
                    try FileManager.default.createDirectory(at: itemDir, withIntermediateDirectories: true)
                    let destURL = itemDir.appendingPathComponent(safeName)
                    try payload.data.write(to: destURL, options: .atomic)
                    stagedInputs.append(
                        ImportMobileClassroomPhotoInput(
                            sourcePath: destURL.path,
                            capturedAt: payload.capturedAt
                        )
                    )
                }
                return (dir, stagedInputs)
            } catch {
                try? FileManager.default.removeItem(at: dir)
                throw error
            }
        }

        let imported: [MobileClassroomPhoto]
        do {
            imported = try await client.importClassroomPhotos(
                activityId: activityId,
                files: inputs
            )
        } catch {
            try? await CubbyBlockingExecutor.run {
                try? FileManager.default.removeItem(at: stageDir)
            }
            throw error
        }
        try? await CubbyBlockingExecutor.run {
            try? FileManager.default.removeItem(at: stageDir)
        }

        await refresh()
        if !imported.isEmpty {
            onPhotosImported?(activityId, imported)
        }
        onVaultDidMutate?()
        return imported
    }

    @discardableResult
    public func movePhotos(
        photoIds: [String],
        toActivityId destinationActivityId: String?
    ) async throws -> MobileMoveClassroomPhotosResult {
        guard !photoIds.isEmpty else {
            return MobileMoveClassroomPhotosResult(
                movedCount: 0,
                skippedDuplicateCount: 0,
                retainedTagCount: 0,
                demotedTagCount: 0,
                removedTagCount: 0,
                droppedSelectionCount: 0
            )
        }
        let result = try await client.moveClassroomPhotos(
            photoIds: photoIds,
            toActivityId: destinationActivityId
        )
        await refresh()
        onVaultDidMutate?()
        return result
    }

    @discardableResult
    public func deletePhotos(photoIds: [String]) async throws -> UInt32 {
        guard !photoIds.isEmpty else { return 0 }
        let deleted = try await client.deleteClassroomPhotos(photoIds: photoIds)
        await refresh()
        onVaultDidMutate?()
        return deleted
    }

    @discardableResult
    public func setStudentPhotoCount(
        activityId: String,
        studentId: String,
        photoCount: UInt32
    ) async throws -> PhotoActivityDetailView {
        let updated = try await client.setActivityStudentPhotoCount(
            activityId: activityId,
            studentId: studentId,
            photoCount: photoCount
        )
        await refresh()
        onVaultDidMutate?()
        return updated
    }

    @discardableResult
    public func syncTagCounts(activityId: String) async throws -> MobileSyncTagCountsResult {
        let result = try await client.syncActivityTagCounts(activityId: activityId)
        await refresh()
        onVaultDidMutate?()
        return result
    }

    @discardableResult
    public func setPhotoTag(
        photoId: String,
        studentId: String,
        tagged: Bool
    ) async throws -> MobileClassroomPhoto {
        let updated = try await client.setClassroomPhotoTag(
            photoId: photoId,
            studentId: studentId,
            tagged: tagged
        )
        await refresh()
        onVaultDidMutate?()
        return updated
    }

    @discardableResult
    public func selectPhotoForReport(
        studentId: String,
        photoId: String,
        confirmFourthPhoto: Bool = false
    ) async throws -> MobileSelectPhotoForReportOutcome {
        let outcome = try await client.selectPhotoForReport(
            studentId: studentId,
            photoId: photoId,
            confirmFourthPhoto: confirmFourthPhoto
        )
        await refresh()
        onVaultDidMutate?()
        return outcome
    }

    @discardableResult
    public func deselectPhotoForReport(
        studentId: String,
        photoId: String
    ) async throws -> MobileDeselectPhotoForReportResult {
        let result = try await client.deselectPhotoForReport(
            studentId: studentId,
            photoId: photoId
        )
        await refresh()
        onVaultDidMutate?()
        return result
    }

    // MARK: - Private Helpers

    private nonisolated static func sanitizedStagingFilename(_ raw: String, index: Int) -> String {
        let leaf = (raw as NSString).lastPathComponent
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .replacingOccurrences(of: "/", with: "_")
            .replacingOccurrences(of: "\\", with: "_")
            .replacingOccurrences(of: "\0", with: "")
        if leaf.isEmpty || leaf == "." || leaf == ".." {
            return "photo-\(index + 1).jpg"
        }
        return leaf
    }
}

private extension String {
    var nilIfEmpty: String? {
        isEmpty ? nil : self
    }
}
