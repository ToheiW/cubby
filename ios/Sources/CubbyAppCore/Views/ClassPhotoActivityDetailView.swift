import CubbyClient
import Foundation
import SwiftUI
#if canImport(PhotosUI)
import PhotosUI
#endif

/// Inside-Activity view (`ADR-0016`, Phase 3 Ticket 04):
/// - Top horizontal **Missing / Roster Strip** (kids with `0` surfaced first; tap a student to
///   filter photos; open full `Roster` sheet for `−/+` steppers and upward-only `Sync count ↑`).
/// - Multi-select `PhotosPicker` import (1–50+ photos directly into this Activity).
/// - 3-column photo grid with long-press **Set as Cover** / Move / Delete.
/// - Ephemeral **"Pick for Parents"** single-album multi-select mode live-updating student coverage
///   across group photos and opening native `UIActivityViewController` in one tap.
/// - Photo Detail sheet with manual **Photo Tag** toggles, **Set as Cover**, Move/Delete, and
///   optional **★ Report** toggle (when the Activity has a category).
struct ClassPhotoActivityDetailView: View {
    let activitySummary: MobilePhotoActivitySummary
    @Bindable var store: ClassPhotosStore

    @State private var detail: PhotoActivityDetailView?
    @State private var isLoading = false
    @State private var errorMessage: String?
    @State private var filterStudentId: String?
    @State private var parentSelection = ParentAlbumSelection()
    @State private var sharePayload: ShareBatchPayload?
    @State private var isRosterSheetPresented = false
    @State private var isEditSheetPresented = false
    @State private var inspectedPhotoId: String?
    @State private var movingPhoto: MobileClassroomPhoto?
    @State private var pendingDeletePhoto: MobileClassroomPhoto?
    @State private var toastMessage: String?
    @State private var loadGeneration: UInt64 = 0
    #if canImport(PhotosUI)
    @State private var pickerItems: [PhotosPickerItem] = []
    #endif

    private let columns = [
        GridItem(.flexible(), spacing: 3),
        GridItem(.flexible(), spacing: 3),
        GridItem(.flexible(), spacing: 3),
    ]

    private var activeActivity: MobilePhotoActivitySummary {
        detail?.activity ?? activitySummary
    }

    private var allPhotos: [MobileClassroomPhoto] {
        detail?.photos ?? []
    }

    private var roster: [MobileActivityRosterStudent] {
        detail?.roster ?? []
    }

    private var parentCoverage: ParentAlbumCoverageSummary {
        parentSelection.coverage(photos: allPhotos, roster: roster)
    }

    private var displayedRoster: [MobileActivityRosterStudent] {
        guard parentSelection.isActive else {
            return roster
        }
        let coverage = parentCoverage
        return roster.sorted { lhs, rhs in
            let lRank = parentRosterSortRank(lhs.studentId, coverage: coverage)
            let rRank = parentRosterSortRank(rhs.studentId, coverage: coverage)
            if lRank != rRank {
                return lRank < rRank
            }
            return lhs.shortName.localizedCaseInsensitiveCompare(rhs.shortName) == .orderedAscending
        }
    }

    private func parentRosterSortRank(
        _ studentId: String,
        coverage: ParentAlbumCoverageSummary
    ) -> Int {
        let isTagged = coverage.taggedStudentIds.contains(studentId)
        let isCovered = coverage.coveredStudentIds.contains(studentId)
        if isTagged && !isCovered { return 0 } // Uncovered photographed kids FIRST
        if isCovered { return 1 }              // Covered kids next
        return 2                               // Untagged kids last
    }

    private var displayedPhotos: [MobileClassroomPhoto] {
        guard let filterStudentId else {
            return allPhotos
        }
        return allPhotos.filter { photo in
            photo.tags.contains(where: { $0.studentId == filterStudentId })
        }
    }

    private var filteredStudentName: String? {
        guard let filterStudentId else { return nil }
        return roster.first(where: { $0.studentId == filterStudentId })?.shortName
    }

    var body: some View {
        VStack(spacing: 0) {
            if !roster.isEmpty {
                rosterStripHeader
                Divider()
            }

            if let studentName = filteredStudentName {
                HStack(spacing: 8) {
                    Image(systemName: "line.3.horizontal.decrease.circle.fill")
                        .foregroundStyle(CubbyTheme.emerald)
                    Text("Photos tagged with \(studentName)")
                        .font(.caption.weight(.medium))
                    Spacer()
                    Button("Show All") {
                        CubbyTheme.triggerSelectionHaptic()
                        filterStudentId = nil
                    }
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(CubbyTheme.emerald)
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 8)
                .background(CubbyTheme.secondaryGroupedBackground)
                Divider()
            }

            if let toastMessage {
                HStack(spacing: 8) {
                    Image(systemName: "checkmark.circle.fill")
                        .foregroundStyle(CubbyTheme.emerald)
                    Text(toastMessage)
                        .font(.caption.weight(.medium))
                    Spacer()
                    Button {
                        self.toastMessage = nil
                    } label: {
                        Image(systemName: "xmark")
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(.secondary)
                    }
                    .buttonStyle(.plain)
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 7)
                .background(CubbyTheme.emerald.opacity(0.12))
            }

            if let errorMessage {
                Text(errorMessage)
                    .font(.footnote)
                    .foregroundStyle(.red)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 6)
            }

            if isLoading && detail == nil {
                ProgressView("Loading Activity…")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(CubbyTheme.groupedBackground)
            } else if displayedPhotos.isEmpty {
                emptyPhotosState
            } else {
                ScrollView {
                    LazyVGrid(columns: columns, spacing: 3) {
                        ForEach(displayedPhotos) { photo in
                            photoGridCell(photo)
                        }
                    }
                    .padding(.vertical, 3)
                }
                .background(CubbyTheme.groupedBackground)
                .refreshable {
                    await loadDetail()
                }
            }

            if parentSelection.isActive {
                parentAlbumBottomBar
            }
        }
        .background(CubbyTheme.groupedBackground)
        .navigationTitle(activeActivity.name)
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
        .toolbar {
            ToolbarItemGroup(placement: .primaryAction) {
                if !allPhotos.isEmpty {
                    Button {
                        CubbyTheme.triggerSelectionHaptic()
                        if parentSelection.isActive {
                            parentSelection.end()
                        } else {
                            parentSelection.begin()
                        }
                    } label: {
                        if parentSelection.isActive {
                            Text("Done")
                                .font(.subheadline.weight(.semibold))
                        } else {
                            Label("Pick for Parents", systemImage: "square.and.arrow.up.on.square")
                        }
                    }
                    .accessibilityIdentifier("cubby.photos.pickForParentsToggle")
                }

                #if canImport(PhotosUI)
                if !parentSelection.isActive {
                    PhotosPicker(
                        selection: $pickerItems,
                        maxSelectionCount: 100,
                        matching: .images,
                        photoLibrary: .shared()
                    ) {
                        Image(systemName: "plus")
                    }
                    .onChange(of: pickerItems) { _, picked in
                        guard !picked.isEmpty else { return }
                        let batch = picked
                        pickerItems = []
                        Task { await importPickedPhotos(batch) }
                    }
                    .accessibilityLabel("Import photos")
                    .accessibilityIdentifier("cubby.photos.activityImportButton")
                }
                #endif

                if !parentSelection.isActive {
                    Menu {
                        Button {
                            isEditSheetPresented = true
                        } label: {
                            Label("Edit Activity & Cover", systemImage: "pencil")
                        }
                        Button {
                            isRosterSheetPresented = true
                        } label: {
                            Label(
                                "Roster (\(activeActivity.photographedCount)/\(activeActivity.rosteredCount))",
                                systemImage: "person.2"
                            )
                        }
                    } label: {
                        Image(systemName: "ellipsis.circle")
                    }
                    .accessibilityIdentifier("cubby.photos.activityMoreMenu")
                }
            }
        }
        .task(id: "\(activitySummary.id)-\(store.refreshRevision)") {
            await loadDetail()
        }
        .sheet(isPresented: $isRosterSheetPresented) {
            if let current = detail {
                ActivityRosterSheet(
                    detail: current,
                    store: store,
                    onUpdated: { updatedDetail in
                        detail = updatedDetail
                    }
                )
            }
        }
        .sheet(isPresented: $isEditSheetPresented) {
            EditPhotoActivitySheet(store: store, activity: activeActivity) { _ in
                Task { await loadDetail() }
            }
        }
        .sheet(
            item: Binding(
                get: { inspectedPhotoId.map(IdentifiablePhotoID.init) },
                set: { inspectedPhotoId = $0?.id }
            )
        ) { item in
            if let current = detail,
               let photo = current.photos.first(where: { $0.id == item.id })
            {
                ClassPhotoDetailSheet(
                    photo: photo,
                    detail: current,
                    store: store,
                    onChanged: {
                        Task { await loadDetail() }
                    },
                    onDeleted: {
                        inspectedPhotoId = nil
                        Task { await loadDetail() }
                    }
                )
            }
        }
        .sheet(item: $movingPhoto) { photo in
            MovePhotoPickerSheet(
                photo: photo,
                activities: detail?.availableActivities ?? [],
                currentActivityId: activeActivity.id,
                onSelectDestination: { destId in
                    Task { await movePhoto(photo, to: destId) }
                }
            )
        }
        .confirmationDialog(
            "Delete photo?",
            isPresented: Binding(
                get: { pendingDeletePhoto != nil },
                set: { if !$0 { pendingDeletePhoto = nil } }
            ),
            titleVisibility: .visible
        ) {
            Button("Delete Photo", role: .destructive) {
                if let target = pendingDeletePhoto {
                    pendingDeletePhoto = nil
                    Task { await deletePhoto(target) }
                }
            }
        }
        .cubbyNativePhotoShareSheet(payload: $sharePayload) { completed in
            if completed {
                CubbyTheme.triggerSuccessHaptic()
            }
        }
    }

    // MARK: - Top Horizontal Missing / Roster Strip

    private var rosterStripHeader: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                if parentSelection.isActive {
                    let cov = parentCoverage
                    Text(
                        cov.totalTaggedCount > 0
                            ? "Pick for Parents · \(cov.coveredTaggedCount)/\(cov.totalTaggedCount) kids covered"
                            : "Pick for Parents · Select photos to share"
                    )
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(cov.allTaggedStudentsCovered ? CubbyTheme.emerald : .orange)
                } else {
                    Text(
                        activeActivity.missingCount > 0
                            ? "\(activeActivity.missingCount) missing · \(activeActivity.photographedCount)/\(activeActivity.rosteredCount) photographed"
                            : "All \(activeActivity.rosteredCount) students photographed"
                    )
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(
                        activeActivity.missingCount > 0 ? .orange : CubbyTheme.emerald
                    )
                }

                Spacer()

                if !parentSelection.isActive {
                    Button {
                        CubbyTheme.triggerSelectionHaptic()
                        isRosterSheetPresented = true
                    } label: {
                        Label("Roster", systemImage: "list.bullet.clipboard")
                            .font(.caption.weight(.semibold))
                    }
                    .foregroundStyle(CubbyTheme.emerald)
                    .accessibilityIdentifier("cubby.photos.openRosterSheetButton")
                }
            }
            .padding(.horizontal, 14)
            .padding(.top, 8)

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    ForEach(displayedRoster) { student in
                        rosterChip(student)
                    }
                }
                .padding(.horizontal, 14)
                .padding(.bottom, 9)
            }
        }
        .background(CubbyTheme.secondaryGroupedBackground)
        .accessibilityIdentifier("cubby.photos.rosterStrip")
    }

    private func rosterChip(_ student: MobileActivityRosterStudent) -> some View {
        let isFiltered = filterStudentId == student.studentId
        let cov = parentCoverage
        let isCoveredInAlbum = cov.coveredStudentIds.contains(student.studentId)
        let isUncoveredTagged = cov.taggedStudentIds.contains(student.studentId) && !isCoveredInAlbum

        let badgeText: String
        let badgeTint: Color
        if parentSelection.isActive {
            if isCoveredInAlbum {
                badgeText = "✓"
                badgeTint = CubbyTheme.emerald
            } else if isUncoveredTagged {
                badgeText = "Need"
                badgeTint = .orange
            } else {
                badgeText = "–"
                badgeTint = .secondary
            }
        } else {
            badgeText = "\(student.photoCount)"
            badgeTint = student.isPhotographed ? CubbyTheme.emerald : .orange
        }

        return Button {
            CubbyTheme.triggerSelectionHaptic()
            if filterStudentId == student.studentId {
                filterStudentId = nil
            } else {
                filterStudentId = student.studentId
            }
        } label: {
            HStack(spacing: 6) {
                StudentAvatarView(
                    name: student.fullName,
                    colorToken: student.avatarColor,
                    localImagePath: student.avatarLocalPath,
                    size: 24
                )

                Text(student.shortName)
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.primary)
                    .lineLimit(1)

                Text(badgeText)
                    .font(.caption2.weight(.bold))
                    .monospacedDigit()
                    .padding(.horizontal, 5)
                    .padding(.vertical, 2)
                    .background(Capsule().fill(badgeTint.opacity(0.18)))
                    .foregroundStyle(badgeTint)
            }
            .padding(.horizontal, 9)
            .padding(.vertical, 5)
            .background(
                Capsule().fill(
                    isFiltered
                        ? CubbyTheme.emerald.opacity(0.18)
                        : CubbyTheme.tertiaryGroupedBackground
                )
            )
            .overlay(
                Capsule().strokeBorder(
                    isFiltered
                        ? CubbyTheme.emerald
                        : (parentSelection.isActive && isUncoveredTagged ? Color.orange.opacity(0.6) : .clear),
                    lineWidth: 1.5
                )
            )
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("cubby.photos.rosterChip.\(student.studentId)")
    }

    // MARK: - Photo Grid Cell

    private func photoGridCell(_ photo: MobileClassroomPhoto) -> some View {
        let isSelectedForParents = parentSelection.isSelected(photo.id)
        let isReportStarred = !photo.reportSelectedStudentIds.isEmpty

        return Button {
            if parentSelection.isActive {
                CubbyTheme.triggerSelectionHaptic()
                parentSelection.toggle(photoId: photo.id)
            } else {
                inspectedPhotoId = photo.id
            }
        } label: {
            Color.clear
                .aspectRatio(1, contentMode: .fit)
                .overlay {
                    ClassroomPhotoThumbnailView(
                        localFilePath: photo.localFilePath,
                        maxPixelSize: 280
                    )
                }
                .clipped()
                .overlay(alignment: .topTrailing) {
                    if parentSelection.isActive {
                        Image(systemName: isSelectedForParents ? "checkmark.circle.fill" : "circle")
                            .font(.title3)
                            .foregroundStyle(isSelectedForParents ? CubbyTheme.emerald : .white)
                            .shadow(radius: 2)
                            .padding(6)
                    } else if isReportStarred {
                        Image(systemName: "star.fill")
                            .font(.caption.weight(.bold))
                            .foregroundStyle(.yellow)
                            .shadow(radius: 2)
                            .padding(6)
                    }
                }
                .overlay(alignment: .bottomLeading) {
                    if !photo.tags.isEmpty {
                        let label = photo.tags.count == 1
                            ? photo.tags[0].studentShortName
                            : "\(photo.tags[0].studentShortName) +\(photo.tags.count - 1)"
                        Text(label)
                            .font(.caption2.weight(.semibold))
                            .lineLimit(1)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(.ultraThinMaterial, in: Capsule())
                            .padding(5)
                    }
                }
                .overlay {
                    if parentSelection.isActive && isSelectedForParents {
                        Rectangle()
                            .strokeBorder(CubbyTheme.emerald, lineWidth: 3)
                    }
                }
        }
        .buttonStyle(.plain)
        .contextMenu {
            if !parentSelection.isActive {
                Button {
                    Task { await setAsCover(photo) }
                } label: {
                    Label("Set as Cover", systemImage: "photo.artframe")
                }

                Button {
                    movingPhoto = photo
                } label: {
                    Label("Move to Activity…", systemImage: "folder")
                }

                Button(role: .destructive) {
                    pendingDeletePhoto = photo
                } label: {
                    Label("Delete Photo", systemImage: "trash")
                }
            }
        }
        .accessibilityIdentifier("cubby.photos.gridCell.\(photo.id)")
    }

    // MARK: - Ephemeral "Pick for Parents" Share Bar

    private var parentAlbumBottomBar: some View {
        let cov = parentCoverage
        return VStack(spacing: 0) {
            Divider()
            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("\(cov.selectedPhotoCount) photo\(cov.selectedPhotoCount == 1 ? "" : "s") selected")
                        .font(.subheadline.weight(.semibold))
                    if cov.totalTaggedCount > 0 {
                        let missing = cov.uncoveredTaggedStudentIds.count
                        Text(
                            missing == 0
                                ? "All \(cov.totalTaggedCount) tagged kids covered"
                                : "\(cov.coveredTaggedCount)/\(cov.totalTaggedCount) kids covered · \(missing) left"
                        )
                        .font(.caption)
                        .foregroundStyle(missing == 0 ? CubbyTheme.emerald : .orange)
                    }
                }

                Spacer()

                if cov.selectedPhotoCount > 0 {
                    Button("Clear") {
                        CubbyTheme.triggerSelectionHaptic()
                        parentSelection.clearSelection()
                    }
                    .font(.subheadline)
                }

                Button {
                    let urls = cov.shareFileURLs
                    guard !urls.isEmpty else { return }
                    CubbyTheme.triggerLightImpactHaptic()
                    sharePayload = ShareBatchPayload(urls: urls)
                } label: {
                    Label("Share", systemImage: "square.and.arrow.up")
                        .font(.subheadline.weight(.semibold))
                }
                .buttonStyle(.borderedProminent)
                .tint(CubbyTheme.emerald)
                .disabled(cov.shareFileURLs.isEmpty)
                .accessibilityIdentifier("cubby.photos.parentShareButton")
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 10)
            .background(CubbyTheme.secondaryGroupedBackground)
        }
    }

    private var emptyPhotosState: some View {
        VStack(spacing: 12) {
            Image(systemName: filterStudentId == nil ? "photo.badge.plus" : "person.crop.rectangle")
                .font(.system(size: 38))
                .foregroundStyle(CubbyTheme.emerald.opacity(0.8))
            Text(
                filterStudentId == nil
                    ? "No Photos Yet"
                    : "No Photos Tagged with \(filteredStudentName ?? "Student")"
            )
            .font(.headline)
            Text(
                filterStudentId == nil
                    ? "Tap + to import 1–50+ photos directly from your Camera Roll."
                    : "Tap Show All to see every photo in this Activity."
            )
            .font(.subheadline)
            .foregroundStyle(.secondary)
            .multilineTextAlignment(.center)
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(CubbyTheme.groupedBackground)
    }

    // MARK: - Actions

    private func loadDetail() async {
        loadGeneration &+= 1
        let generation = loadGeneration
        isLoading = detail == nil
        errorMessage = nil
        do {
            let loaded = try await store.loadActivityDetail(activityId: activitySummary.id)
            guard generation == loadGeneration && !Task.isCancelled else { return }
            detail = loaded
            parentSelection.prune(validPhotoIds: Set(loaded.photos.map(\.id)))
            isLoading = false
        } catch is CancellationError {
            if generation == loadGeneration {
                isLoading = false
            }
        } catch {
            guard generation == loadGeneration && !Task.isCancelled else { return }
            errorMessage = error.localizedDescription
            isLoading = false
        }
    }

    #if canImport(PhotosUI)
    private func importPickedPhotos(_ items: [PhotosPickerItem]) async {
        errorMessage = nil
        do {
            let imported = try await ClassroomPhotosPickerImporter.importItems(
                items,
                activityId: activitySummary.id,
                store: store
            )
            if !imported.isEmpty {
                CubbyTheme.triggerSuccessHaptic()
                toastMessage = "Imported \(imported.count) photo\(imported.count == 1 ? "" : "s")"
                await loadDetail()
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }
    #endif

    private func setAsCover(_ photo: MobileClassroomPhoto) async {
        errorMessage = nil
        do {
            _ = try await store.setActivityCover(activityId: activeActivity.id, fromPhotoId: photo.id)
            CubbyTheme.triggerSuccessHaptic()
            toastMessage = "Updated Activity cover"
            await loadDetail()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func movePhoto(_ photo: MobileClassroomPhoto, to destinationActivityId: String?) async {
        errorMessage = nil
        do {
            _ = try await store.movePhotos(photoIds: [photo.id], toActivityId: destinationActivityId)
            CubbyTheme.triggerSuccessHaptic()
            toastMessage = destinationActivityId == nil ? "Moved to Unassigned" : "Moved photo"
            await loadDetail()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func deletePhoto(_ photo: MobileClassroomPhoto) async {
        errorMessage = nil
        do {
            _ = try await store.deletePhotos(photoIds: [photo.id])
            CubbyTheme.triggerSuccessHaptic()
            await loadDetail()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}

// MARK: - Full Activity Roster Sheet (−/+ Steppers & Upward-Only Sync count ↑)

private struct ActivityRosterSheet: View {
    @State var detail: PhotoActivityDetailView
    let store: ClassPhotosStore
    let onUpdated: (PhotoActivityDetailView) -> Void
    @Environment(\.dismiss) private var dismiss

    @State private var statusBanner: String?
    @State private var errorMessage: String?
    @State private var isSyncing = false

    private var canSyncUpward: Bool {
        detail.roster.contains(where: { $0.taggedPhotoCount > $0.photoCount })
    }

    var body: some View {
        NavigationStack {
            List {
                if let statusBanner {
                    Section {
                        Text(statusBanner)
                            .font(.footnote.weight(.medium))
                            .foregroundStyle(CubbyTheme.emerald)
                    }
                }

                if let errorMessage {
                    Section {
                        Text(errorMessage)
                            .font(.footnote)
                            .foregroundStyle(.red)
                    }
                }

                Section {
                    ForEach(detail.roster) { student in
                        HStack(spacing: 12) {
                            StudentAvatarView(
                                name: student.fullName,
                                colorToken: student.avatarColor,
                                localImagePath: student.avatarLocalPath,
                                size: 36
                            )

                            VStack(alignment: .leading, spacing: 2) {
                                Text(student.fullName)
                                    .font(.body.weight(.medium))
                                Text("Tagged: \(student.taggedPhotoCount)")
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }

                            Spacer()

                            HStack(spacing: 8) {
                                Button {
                                    guard student.photoCount > 0 else { return }
                                    Task {
                                        await updateCount(
                                            studentId: student.studentId,
                                            newCount: student.photoCount - 1
                                        )
                                    }
                                } label: {
                                    Image(systemName: "minus.circle.fill")
                                        .font(.title3)
                                        .foregroundStyle(student.photoCount > 0 ? Color.secondary : Color.secondary.opacity(0.3))
                                }
                                .buttonStyle(.plain)
                                .disabled(student.photoCount == 0)

                                Text("\(student.photoCount)")
                                    .font(.body.weight(.semibold))
                                    .monospacedDigit()
                                    .frame(minWidth: 24)
                                    .foregroundStyle(student.isPhotographed ? CubbyTheme.emerald : .orange)

                                Button {
                                    Task {
                                        await updateCount(
                                            studentId: student.studentId,
                                            newCount: student.photoCount + 1
                                        )
                                    }
                                } label: {
                                    Image(systemName: "plus.circle.fill")
                                        .font(.title3)
                                        .foregroundStyle(CubbyTheme.emerald)
                                }
                                .buttonStyle(.plain)
                            }
                        }
                        .padding(.vertical, 2)
                    }
                } header: {
                    Text("\(detail.activity.photographedCount)/\(detail.activity.rosteredCount) Photographed")
                } footer: {
                    Text("Sync count ↑ raises manual counts up to tagged counts without ever lowering a count. Roster snapshot edits stay on MacBook.")
                }
            }
            #if os(iOS)
            .listStyle(.insetGrouped)
            #endif
            .navigationTitle("Activity Roster")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Done") { dismiss() }
                }
                ToolbarItem(placement: .primaryAction) {
                    Button {
                        Task { await syncCountsUpward() }
                    } label: {
                        if isSyncing {
                            ProgressView()
                                .controlSize(.small)
                        } else {
                            Text("Sync count ↑")
                                .font(.subheadline.weight(.semibold))
                        }
                    }
                    .disabled(!canSyncUpward || isSyncing)
                    .accessibilityIdentifier("cubby.photos.syncCountUpButton")
                }
            }
        }
    }

    private func updateCount(studentId: String, newCount: UInt32) async {
        errorMessage = nil
        do {
            let updated = try await store.setStudentPhotoCount(
                activityId: detail.activity.id,
                studentId: studentId,
                photoCount: newCount
            )
            detail = updated
            onUpdated(updated)
            CubbyTheme.triggerSelectionHaptic()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func syncCountsUpward() async {
        isSyncing = true
        errorMessage = nil
        defer { isSyncing = false }
        do {
            let res = try await store.syncTagCounts(activityId: detail.activity.id)
            detail = res.detail
            onUpdated(res.detail)
            statusBanner = res.updatedStudentCount == 0
                ? "All counts already up to date."
                : "Raised counts for \(res.updatedStudentCount) student\(res.updatedStudentCount == 1 ? "" : "s")."
            CubbyTheme.triggerSuccessHaptic()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}

// MARK: - Photo Detail Sheet (Tags, Set as Cover, Move/Delete, Optional ★ Report)

private struct ClassPhotoDetailSheet: View {
    @State var photo: MobileClassroomPhoto
    let detail: PhotoActivityDetailView
    let store: ClassPhotosStore
    let onChanged: () -> Void
    let onDeleted: () -> Void
    @Environment(\.dismiss) private var dismiss

    @State private var errorMessage: String?
    @State private var statusMessage: String?
    @State private var isMoveSheetPresented = false
    @State private var isConfirmingDelete = false
    @State private var pendingFourthConfirm: FourthPhotoConfirmRequest?
    @State private var sharePayload: ShareBatchPayload?

    private struct FourthPhotoConfirmRequest: Identifiable {
        let id = UUID()
        let studentId: String
        let studentName: String
        let currentCount: UInt32
    }

    private var taggedStudentIds: Set<String> {
        Set(photo.tags.map(\.studentId))
    }

    private var reportSelectedIds: Set<String> {
        Set(photo.reportSelectedStudentIds)
    }

    private var taggedRosterStudents: [MobileActivityRosterStudent] {
        detail.roster.filter { taggedStudentIds.contains($0.studentId) }
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    ClassroomPhotoThumbnailView(
                        localFilePath: photo.localFilePath,
                        maxPixelSize: 1200,
                        contentMode: .fit
                    )
                    .frame(maxWidth: .infinity)
                    .frame(minHeight: 240, maxHeight: 380)
                    .background(Color.black.opacity(0.05))
                    .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))

                    if let statusMessage {
                        Text(statusMessage)
                            .font(.caption.weight(.medium))
                            .foregroundStyle(CubbyTheme.emerald)
                    }
                    if let errorMessage {
                        Text(errorMessage)
                            .font(.footnote)
                            .foregroundStyle(.red)
                    }

                    // Action buttons row
                    HStack(spacing: 10) {
                        Button {
                            Task { await setAsCover() }
                        } label: {
                            Label("Set as Cover", systemImage: "photo.artframe")
                                .font(.caption.weight(.semibold))
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.bordered)

                        Button {
                            isMoveSheetPresented = true
                        } label: {
                            Label("Move", systemImage: "folder")
                                .font(.caption.weight(.semibold))
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.bordered)

                        if let path = photo.localFilePath, !photo.isMissing {
                            Button {
                                sharePayload = ShareBatchPayload(urls: [URL(fileURLWithPath: path)])
                            } label: {
                                Label("Share", systemImage: "square.and.arrow.up")
                                    .font(.caption.weight(.semibold))
                                    .frame(maxWidth: .infinity)
                            }
                            .buttonStyle(.bordered)
                        }
                    }

                    // Manual Photo Tag toggles
                    VStack(alignment: .leading, spacing: 10) {
                        Text("Tagged Students")
                            .font(.headline)
                        Text("Tagging never changes manual photo counts automatically.")
                            .font(.caption)
                            .foregroundStyle(.secondary)

                        LazyVGrid(
                            columns: [GridItem(.adaptive(minimum: 110), spacing: 8)],
                            spacing: 8
                        ) {
                            ForEach(detail.roster) { student in
                                let isTagged = taggedStudentIds.contains(student.studentId)
                                Button {
                                    Task { await toggleTag(student: student, currentlyTagged: isTagged) }
                                } label: {
                                    HStack(spacing: 6) {
                                        Image(systemName: isTagged ? "checkmark.circle.fill" : "circle")
                                            .font(.caption)
                                            .foregroundStyle(isTagged ? .white : .secondary)
                                        Text(student.shortName)
                                            .font(.subheadline.weight(.medium))
                                            .lineLimit(1)
                                    }
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .padding(.horizontal, 10)
                                    .padding(.vertical, 8)
                                    .background(
                                        RoundedRectangle(cornerRadius: 10, style: .continuous)
                                            .fill(
                                                isTagged
                                                    ? CubbyTheme.emerald
                                                    : CubbyTheme.secondaryGroupedBackground
                                            )
                                    )
                                    .foregroundStyle(isTagged ? .white : .primary)
                                }
                                .buttonStyle(.plain)
                                .accessibilityIdentifier("cubby.photos.tagToggle.\(student.studentId)")
                            }
                        }
                    }

                    // Optional ★ Semester Report toggle (only when Activity has a category)
                    if let category = detail.activity.category {
                        VStack(alignment: .leading, spacing: 10) {
                            HStack(spacing: 6) {
                                Image(systemName: "star.fill")
                                    .foregroundStyle(.yellow)
                                Text("Semester Report (\(category.label))")
                                    .font(.headline)
                            }

                            if taggedRosterStudents.isEmpty {
                                Text("Tag a student above to star this photo for their semester photo report.")
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            } else {
                                ForEach(taggedRosterStudents) { student in
                                    let isStarred = reportSelectedIds.contains(student.studentId)
                                    HStack {
                                        Text(student.fullName)
                                            .font(.subheadline.weight(.medium))
                                        Spacer()
                                        Button {
                                            Task {
                                                await toggleReportStar(
                                                    student: student,
                                                    currentlyStarred: isStarred
                                                )
                                            }
                                        } label: {
                                            Label(
                                                isStarred ? "Selected" : "★ Report",
                                                systemImage: isStarred ? "star.fill" : "star"
                                            )
                                            .font(.caption.weight(.semibold))
                                        }
                                        .buttonStyle(.bordered)
                                        .tint(isStarred ? .orange : CubbyTheme.emerald)
                                        .accessibilityIdentifier("cubby.photos.reportStar.\(student.studentId)")
                                    }
                                    .padding(10)
                                    .background(
                                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                                            .fill(CubbyTheme.secondaryGroupedBackground)
                                    )
                                }
                            }
                        }
                    }

                    Button(role: .destructive) {
                        isConfirmingDelete = true
                    } label: {
                        Label("Delete Photo", systemImage: "trash")
                            .frame(maxWidth: .infinity, minHeight: 40)
                    }
                    .buttonStyle(.bordered)
                    .padding(.top, 8)
                }
                .padding(16)
            }
            .background(CubbyTheme.groupedBackground)
            .navigationTitle(photo.originalFilename)
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Done") { dismiss() }
                }
            }
            .sheet(isPresented: $isMoveSheetPresented) {
                MovePhotoPickerSheet(
                    photo: photo,
                    activities: detail.availableActivities,
                    currentActivityId: detail.activity.id,
                    onSelectDestination: { destId in
                        Task { await movePhoto(to: destId) }
                    }
                )
            }
            .confirmationDialog(
                "Delete this photo?",
                isPresented: $isConfirmingDelete,
                titleVisibility: .visible
            ) {
                Button("Delete Photo", role: .destructive) {
                    Task { await deletePhoto() }
                }
            }
            .alert(
                "Add 4th Photo?",
                isPresented: Binding(
                    get: { pendingFourthConfirm != nil },
                    set: { if !$0 { pendingFourthConfirm = nil } }
                ),
                presenting: pendingFourthConfirm
            ) { req in
                Button("Add Photo") {
                    Task {
                        await confirmFourthReportPhoto(studentId: req.studentId)
                    }
                }
                Button("Cancel", role: .cancel) {}
            } message: { req in
                Text(
                    "\(req.studentName) already has \(req.currentCount) photos selected in \(detail.activity.name). Add a 4th photo?"
                )
            }
            .cubbyNativePhotoShareSheet(payload: $sharePayload)
        }
    }

    private func toggleTag(student: MobileActivityRosterStudent, currentlyTagged: Bool) async {
        errorMessage = nil
        do {
            let updated = try await store.setPhotoTag(
                photoId: photo.id,
                studentId: student.studentId,
                tagged: !currentlyTagged
            )
            photo = updated
            CubbyTheme.triggerSelectionHaptic()
            onChanged()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func toggleReportStar(student: MobileActivityRosterStudent, currentlyStarred: Bool) async {
        errorMessage = nil
        do {
            if currentlyStarred {
                _ = try await store.deselectPhotoForReport(
                    studentId: student.studentId,
                    photoId: photo.id
                )
                var nextIds = photo.reportSelectedStudentIds
                nextIds.removeAll(where: { $0 == student.studentId })
                photo = copyPhoto(photo, reportSelectedStudentIds: nextIds)
                CubbyTheme.triggerSelectionHaptic()
                onChanged()
            } else {
                let outcome = try await store.selectPhotoForReport(
                    studentId: student.studentId,
                    photoId: photo.id,
                    confirmFourthPhoto: false
                )
                switch outcome {
                case .selected, .alreadySelected:
                    var nextIds = photo.reportSelectedStudentIds
                    if !nextIds.contains(student.studentId) {
                        nextIds.append(student.studentId)
                    }
                    photo = copyPhoto(photo, reportSelectedStudentIds: nextIds)
                    CubbyTheme.triggerSuccessHaptic()
                    onChanged()
                case .needsFourthPhotoConfirmation(_, let currentCount):
                    pendingFourthConfirm = FourthPhotoConfirmRequest(
                        studentId: student.studentId,
                        studentName: student.shortName,
                        currentCount: currentCount
                    )
                }
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func confirmFourthReportPhoto(studentId: String) async {
        errorMessage = nil
        do {
            _ = try await store.selectPhotoForReport(
                studentId: studentId,
                photoId: photo.id,
                confirmFourthPhoto: true
            )
            var nextIds = photo.reportSelectedStudentIds
            if !nextIds.contains(studentId) {
                nextIds.append(studentId)
            }
            photo = copyPhoto(photo, reportSelectedStudentIds: nextIds)
            CubbyTheme.triggerSuccessHaptic()
            onChanged()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func setAsCover() async {
        errorMessage = nil
        do {
            _ = try await store.setActivityCover(activityId: detail.activity.id, fromPhotoId: photo.id)
            statusMessage = "Set as Activity cover"
            CubbyTheme.triggerSuccessHaptic()
            onChanged()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func movePhoto(to destinationActivityId: String?) async {
        errorMessage = nil
        do {
            _ = try await store.movePhotos(photoIds: [photo.id], toActivityId: destinationActivityId)
            CubbyTheme.triggerSuccessHaptic()
            onDeleted()
            dismiss()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func deletePhoto() async {
        errorMessage = nil
        do {
            _ = try await store.deletePhotos(photoIds: [photo.id])
            CubbyTheme.triggerSuccessHaptic()
            onDeleted()
            dismiss()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func copyPhoto(
        _ base: MobileClassroomPhoto,
        reportSelectedStudentIds: [String]
    ) -> MobileClassroomPhoto {
        MobileClassroomPhoto(
            id: base.id,
            activityId: base.activityId,
            localFilePath: base.localFilePath,
            isMissing: base.isMissing,
            originalFilename: base.originalFilename,
            sizeBytes: base.sizeBytes,
            capturedAt: base.capturedAt,
            createdAt: base.createdAt,
            updatedAt: base.updatedAt,
            tags: base.tags,
            reportSelectedStudentIds: reportSelectedStudentIds
        )
    }
}

private struct MovePhotoPickerSheet: View {
    let photo: MobileClassroomPhoto
    let activities: [MobilePhotoActivityRef]
    let currentActivityId: String
    let onSelectDestination: (String?) -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            List {
                Section("Move to Activity") {
                    ForEach(activities.filter { $0.id != currentActivityId }) { act in
                        Button {
                            onSelectDestination(act.id)
                            dismiss()
                        } label: {
                            HStack {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(act.name)
                                        .foregroundStyle(.primary)
                                    Text(CubbyISODate.readableDateLabel(from: act.activityDate))
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }
                                Spacer()
                                if let cat = act.category {
                                    Text(cat.label)
                                        .font(.caption2.weight(.semibold))
                                        .foregroundStyle(CubbyTheme.color(for: cat.colorToken))
                                }
                            }
                        }
                    }
                }

                Section {
                    Button {
                        onSelectDestination(nil)
                        dismiss()
                    } label: {
                        Label("Move to Unassigned", systemImage: "tray")
                            .foregroundStyle(.orange)
                    }
                }
            }
            .navigationTitle("Move Photo")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
            }
        }
    }
}

private struct IdentifiablePhotoID: Identifiable {
    let id: String
}
