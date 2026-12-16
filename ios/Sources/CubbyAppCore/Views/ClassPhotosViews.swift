import CubbyClient
import Foundation
import SwiftUI
#if canImport(PhotosUI)
import PhotosUI
#endif

/// `Class → Photos` root content view (`ADR-0016`, Phase 3 Ticket 04).
///
/// - Zero **Class** name cluttering headers.
/// - Silently auto-selects the active **Semester** by date, surfacing a subtle switcher **only**
///   when >1 unarchived **Semester** exists, and a clean `+ Create Semester` prompt when 0 exist.
/// - Surfaces `Unassigned (N)` **only when `N > 0`** for batch filing/deletion.
/// - Supports quick Activity creation, basic editing (`name`, `date`, `category`), and **Set as Cover**.
struct ClassPhotosViewContent: View {
    @Bindable var store: ClassPhotosStore
    @Bindable var classStore: ClassStore
    @Bindable var environment: CubbyAppEnvironment

    @State private var isCreateSemesterSheetPresented = false
    @State private var isCreateActivitySheetPresented = false
    @State private var editingActivity: MobilePhotoActivitySummary?
    @State private var isUnassignedSheetPresented = false
    #if canImport(PhotosUI)
    @State private var quickPickerItems: [PhotosPickerItem] = []
    #endif
    @State private var importErrorMessage: String?

    var body: some View {
        Group {
            if store.isLoading && store.photosView == nil {
                ProgressView("Loading Photos…")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(CubbyTheme.groupedBackground)
            } else if store.photosView == nil, let errorMessage = store.errorMessage {
                ContentUnavailableView {
                    Label("Couldn’t Load Photos", systemImage: "exclamationmark.triangle")
                } description: {
                    Text(errorMessage)
                } actions: {
                    Button("Try Again") {
                        Task { await store.load() }
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(CubbyTheme.emerald)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(CubbyTheme.groupedBackground)
            } else if store.hasNoSemesters {
                zeroSemesterPrompt
            } else {
                activitiesListContent
            }
        }
        .task(id: classStore.selectedClass?.id) {
            await store.syncSelectedClassId(classStore.selectedClass?.id)
            if store.photosView == nil {
                await store.load()
            }
        }
        .sheet(isPresented: $isCreateSemesterSheetPresented) {
            CreateSemesterSheet(store: store)
        }
        .sheet(isPresented: $isCreateActivitySheetPresented) {
            CreatePhotoActivitySheet(store: store)
        }
        .sheet(item: $editingActivity) { activity in
            EditPhotoActivitySheet(store: store, activity: activity)
        }
        .sheet(isPresented: $isUnassignedSheetPresented) {
            UnassignedPhotosSheet(store: store)
        }
        .alert(
            "Import Failed",
            isPresented: Binding(
                get: { importErrorMessage != nil },
                set: { if !$0 { importErrorMessage = nil } }
            )
        ) {
            Button("OK", role: .cancel) { importErrorMessage = nil }
        } message: {
            Text(importErrorMessage ?? "")
        }
    }

    private var zeroSemesterPrompt: some View {
        ScrollView {
            VStack(spacing: 18) {
                Image(systemName: "photo.on.rectangle.angled")
                    .font(.system(size: 44))
                    .foregroundStyle(CubbyTheme.emerald)
                    .padding(.top, 24)

                VStack(spacing: 8) {
                    Text("Start Photo Coverage")
                        .font(.title3.weight(.semibold))
                    Text(
                        "Create your current Semester to organize Photo Activities and track which students still need photos."
                    )
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                }
                .padding(.horizontal, 12)

                Button {
                    CubbyTheme.triggerLightImpactHaptic()
                    isCreateSemesterSheetPresented = true
                } label: {
                    Label("Create Semester", systemImage: "plus")
                        .font(.subheadline.weight(.semibold))
                        .frame(maxWidth: .infinity, minHeight: 44)
                }
                .buttonStyle(.borderedProminent)
                .tint(CubbyTheme.emerald)
                .padding(.horizontal, 16)
                .accessibilityIdentifier("cubby.photos.createSemesterButton")

                if store.hasUnassignedPhotos {
                    unassignedBanner
                        .padding(.horizontal, 16)
                }
            }
            .padding(20)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(CubbyTheme.groupedBackground)
        .accessibilityIdentifier("cubby.photos.zeroSemesterPrompt")
    }

    private var activitiesListContent: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 14) {
                controlsBar

                if store.isImporting {
                    HStack(spacing: 10) {
                        ProgressView()
                            .controlSize(.small)
                        Text("Importing photos…")
                            .font(.subheadline)
                            .foregroundStyle(.secondary)
                    }
                    .padding(.horizontal, 4)
                }

                if store.hasUnassignedPhotos {
                    unassignedBanner
                }

                if store.filteredActivities.isEmpty {
                    emptyActivitiesCard
                } else {
                    ForEach(store.filteredActivities) { activity in
                        NavigationLink {
                            ClassPhotoActivityDetailView(
                                activitySummary: activity,
                                store: store,
                                faceAnalysisStore: environment.faceAnalysisStore
                            )
                        } label: {
                            PhotoActivityRowCard(activity: activity)
                        }
                        .buttonStyle(.plain)
                        .contextMenu {
                            Button {
                                editingActivity = activity
                            } label: {
                                Label("Edit Activity & Cover", systemImage: "pencil")
                            }
                        }
                        .accessibilityIdentifier("cubby.photos.activityRow.\(activity.id)")
                    }
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 12)
        }
        .background(CubbyTheme.groupedBackground)
        .refreshable {
            await store.refresh()
        }
        .accessibilityIdentifier("cubby.photos.activitiesList")
    }

    private var controlsBar: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 10) {
                if store.hasMultipleSemesters, let active = store.selectedSemester {
                    Menu {
                        ForEach(store.semesters) { sem in
                            Button {
                                CubbyTheme.triggerSelectionHaptic()
                                Task { await store.selectSemester(id: sem.id) }
                            } label: {
                                let label = sem.archived ? "\(sem.name) (Archived)" : sem.name
                                if sem.id == active.id {
                                    Label(label, systemImage: "checkmark")
                                } else {
                                    Text(label)
                                }
                            }
                        }
                    } label: {
                        HStack(spacing: 4) {
                            Text(active.name)
                                .font(.subheadline.weight(.medium))
                                .lineLimit(1)
                            if active.archived {
                                Text("Archived")
                                    .font(.caption2.weight(.semibold))
                                    .foregroundStyle(.secondary)
                            }
                            Image(systemName: "chevron.up.chevron.down")
                                .font(.caption2.weight(.semibold))
                        }
                        .padding(.horizontal, 10)
                        .padding(.vertical, 7)
                        .background(
                            Capsule().fill(CubbyTheme.secondaryGroupedBackground)
                        )
                        .foregroundStyle(.primary)
                    }
                    .accessibilityIdentifier("cubby.photos.semesterSwitcher")
                }

                Spacer(minLength: 0)

                #if canImport(PhotosUI)
                let importBg = CubbyTheme.secondaryGroupedBackground
                let importTint = CubbyTheme.emerald
                PhotosPicker(
                    selection: $quickPickerItems,
                    maxSelectionCount: 100,
                    matching: .images,
                    photoLibrary: .shared()
                ) {
                    Label("Import", systemImage: "photo.badge.plus")
                        .font(.subheadline.weight(.medium))
                        .padding(.horizontal, 11)
                        .padding(.vertical, 7)
                        .background(Capsule().fill(importBg))
                        .foregroundStyle(importTint)
                }
                .onChange(of: quickPickerItems) { _, picked in
                    guard !picked.isEmpty else { return }
                    let batch = picked
                    quickPickerItems = []
                    Task {
                        do {
                            _ = try await ClassroomPhotosPickerImporter.importItems(
                                batch,
                                activityId: nil,
                                store: store
                            )
                            CubbyTheme.triggerSuccessHaptic()
                        } catch {
                            importErrorMessage = error.localizedDescription
                        }
                    }
                }
                .accessibilityIdentifier("cubby.photos.importUnassignedButton")
                #endif

                Button {
                    CubbyTheme.triggerLightImpactHaptic()
                    isCreateActivitySheetPresented = true
                } label: {
                    Label("Activity", systemImage: "plus")
                        .font(.subheadline.weight(.semibold))
                        .padding(.horizontal, 12)
                        .padding(.vertical, 7)
                        .background(Capsule().fill(CubbyTheme.emerald))
                        .foregroundStyle(.white)
                }
                .accessibilityIdentifier("cubby.photos.newActivityButton")
            }

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    categoryFilterPill(title: "All", category: nil)
                    ForEach(MobileActivityCategory.allOrdered, id: \.self) { category in
                        categoryFilterPill(title: category.label, category: category)
                    }
                }
            }
        }
    }

    private func categoryFilterPill(
        title: String,
        category: MobileActivityCategory?
    ) -> some View {
        let isSelected = store.categoryFilter == category
        return Button {
            CubbyTheme.triggerSelectionHaptic()
            store.categoryFilter = category
        } label: {
            Text(title)
                .font(.caption.weight(.semibold))
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
                .background(
                    Capsule().fill(
                        isSelected
                            ? CubbyTheme.emerald
                            : CubbyTheme.secondaryGroupedBackground
                    )
                )
                .foregroundStyle(isSelected ? .white : .primary)
        }
        .buttonStyle(.plain)
    }

    private var unassignedBanner: some View {
        Button {
            CubbyTheme.triggerSelectionHaptic()
            isUnassignedSheetPresented = true
        } label: {
            HStack(spacing: 12) {
                ZStack {
                    RoundedRectangle(cornerRadius: 10, style: .continuous)
                        .fill(Color.orange.opacity(0.16))
                        .frame(width: 44, height: 44)
                    Image(systemName: "tray.full.fill")
                        .font(.title3)
                        .foregroundStyle(.orange)
                }

                VStack(alignment: .leading, spacing: 2) {
                    Text("Unassigned (\(store.unassignedCount))")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.primary)
                    Text("Tap to file photos into an Activity or delete")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }

                Spacer()

                Image(systemName: "chevron.right")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
            }
            .padding(12)
            .background(
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .fill(CubbyTheme.secondaryGroupedBackground)
            )
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("cubby.photos.unassignedBanner")
    }

    private var emptyActivitiesCard: some View {
        VStack(spacing: 12) {
            Image(systemName: "camera.on.rectangle")
                .font(.system(size: 34))
                .foregroundStyle(CubbyTheme.emerald.opacity(0.8))
            Text(
                store.categoryFilter == nil
                    ? "No Photo Activities Yet"
                    : "No \(store.categoryFilter?.label ?? "") Activities"
            )
            .font(.headline)
            Text(
                "Tap + Activity after a classroom activity to track who has been photographed and import photos straight from your Camera Roll."
            )
            .font(.subheadline)
            .foregroundStyle(.secondary)
            .multilineTextAlignment(.center)
        }
        .frame(maxWidth: .infinity)
        .padding(24)
        .background(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(CubbyTheme.secondaryGroupedBackground)
        )
    }
}

private struct PhotoActivityRowCard: View {
    let activity: MobilePhotoActivitySummary

    private var thumbnailPath: String? {
        activity.coverLocalPath ?? activity.fallbackPhotoLocalPath
    }

    var body: some View {
        HStack(spacing: 12) {
            ClassroomPhotoThumbnailView(
                localFilePath: thumbnailPath,
                maxPixelSize: 160,
                placeholderSymbol: "photo.on.rectangle"
            )
            .frame(width: 68, height: 68)
            .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))

            VStack(alignment: .leading, spacing: 5) {
                HStack(spacing: 6) {
                    Text(activity.name)
                        .font(.body.weight(.semibold))
                        .foregroundStyle(.primary)
                        .lineLimit(1)

                    Spacer(minLength: 4)

                    if let category = activity.category {
                        Text(category.label)
                            .font(.caption2.weight(.semibold))
                            .padding(.horizontal, 7)
                            .padding(.vertical, 2)
                            .background(
                                Capsule().fill(CubbyTheme.color(for: category.colorToken).opacity(0.16))
                            )
                            .foregroundStyle(CubbyTheme.color(for: category.colorToken))
                    }
                }

                Text(CubbyISODate.readableDateLabel(from: activity.activityDate))
                    .font(.caption)
                    .foregroundStyle(.secondary)

                HStack(spacing: 8) {
                    Label("\(activity.photoCount)", systemImage: "photo")
                        .font(.caption.weight(.medium))
                        .foregroundStyle(.secondary)

                    Text("·")
                        .foregroundStyle(.secondary)

                    Text("\(activity.photographedCount)/\(activity.rosteredCount) kids")
                        .font(.caption.weight(.medium))
                        .monospacedDigit()
                        .foregroundStyle(
                            activity.missingCount == 0 && activity.rosteredCount > 0
                                ? CubbyTheme.emerald
                                : .secondary
                        )

                    if activity.missingCount > 0 {
                        Text("\(activity.missingCount) missing")
                            .font(.caption2.weight(.semibold))
                            .monospacedDigit()
                            .padding(.horizontal, 7)
                            .padding(.vertical, 2)
                            .background(Capsule().fill(Color.orange.opacity(0.16)))
                            .foregroundStyle(.orange)
                    }
                }
            }

            Image(systemName: "chevron.right")
                .font(.caption.weight(.semibold))
                .foregroundStyle(.tertiary)
        }
        .padding(12)
        .background(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(CubbyTheme.secondaryGroupedBackground)
        )
    }
}

// MARK: - Sheets: Create Semester, Create/Edit Activity, Unassigned Filing

struct CreateSemesterSheet: View {
    let store: ClassPhotosStore
    @Environment(\.dismiss) private var dismiss

    @State private var name: String
    @State private var includeDates = false
    @State private var startDate = Date()
    @State private var endDate = Calendar.current.date(byAdding: .month, value: 5, to: Date()) ?? Date()
    @State private var isSaving = false
    @State private var errorMessage: String?

    init(store: ClassPhotosStore) {
        self.store = store
        self._name = State(initialValue: store.suggestedSemesterName)
    }

    var body: some View {
        NavigationStack {
            Form {
                Section("Semester") {
                    TextField("Semester name (e.g. 2026–27 Fall)", text: $name)
                        .accessibilityIdentifier("cubby.photos.semesterNameField")
                }

                Section {
                    Toggle("Set start & end dates", isOn: $includeDates)
                    if includeDates {
                        DatePicker("Start", selection: $startDate, displayedComponents: .date)
                        DatePicker("End", selection: $endDate, displayedComponents: .date)
                    }
                } footer: {
                    Text("Dates let Cubby automatically select your active Semester silently.")
                }

                if let errorMessage {
                    Section {
                        Text(errorMessage)
                            .font(.footnote)
                            .foregroundStyle(.red)
                    }
                }
            }
            .navigationTitle("New Semester")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Create") {
                        Task { await submit() }
                    }
                    .disabled(name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || isSaving)
                }
            }
        }
    }

    private func submit() async {
        isSaving = true
        errorMessage = nil
        defer { isSaving = false }
        do {
            let startISO = includeDates ? CubbyISODate.todayISO(now: startDate) : nil
            let endISO = includeDates ? CubbyISODate.todayISO(now: endDate) : nil
            _ = try await store.createSemester(name: name, startDate: startISO, endDate: endISO)
            CubbyTheme.triggerSuccessHaptic()
            dismiss()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}

struct CreatePhotoActivitySheet: View {
    let store: ClassPhotosStore
    var onCreated: ((MobilePhotoActivitySummary) -> Void)?
    @Environment(\.dismiss) private var dismiss

    @State private var name = ""
    @State private var activityDate: Date
    @State private var category: MobileActivityCategory?
    @State private var isSaving = false
    @State private var errorMessage: String?

    init(
        store: ClassPhotosStore,
        onCreated: ((MobilePhotoActivitySummary) -> Void)? = nil
    ) {
        self.store = store
        self.onCreated = onCreated
        let defaultDate = CubbyISODate.date(from: store.effectiveTodayISO) ?? Date()
        self._activityDate = State(initialValue: defaultDate)
    }

    var body: some View {
        NavigationStack {
            Form {
                Section("Photo Activity") {
                    TextField("Activity name (e.g. Leaf Rubbings)", text: $name)
                        .accessibilityIdentifier("cubby.photos.activityNameField")
                    DatePicker("Date", selection: $activityDate, displayedComponents: .date)
                    Picker("Category", selection: $category) {
                        Text("None").tag(Optional<MobileActivityCategory>.none)
                        ForEach(MobileActivityCategory.allOrdered, id: \.self) { cat in
                            Text(cat.label).tag(Optional(cat))
                        }
                    }
                }

                if let errorMessage {
                    Section {
                        Text(errorMessage)
                            .font(.footnote)
                            .foregroundStyle(.red)
                    }
                }
            }
            .navigationTitle("New Photo Activity")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Create") {
                        Task { await submit() }
                    }
                    .disabled(name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || isSaving)
                }
            }
        }
    }

    private func submit() async {
        isSaving = true
        errorMessage = nil
        defer { isSaving = false }
        do {
            let created = try await store.createPhotoActivity(
                name: name,
                activityDate: CubbyISODate.todayISO(now: activityDate),
                category: category
            )
            CubbyTheme.triggerSuccessHaptic()
            onCreated?(created)
            dismiss()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}

struct EditPhotoActivitySheet: View {
    let store: ClassPhotosStore
    let activity: MobilePhotoActivitySummary
    var onSaved: ((MobilePhotoActivitySummary) -> Void)?
    @Environment(\.dismiss) private var dismiss

    @State private var name: String
    @State private var activityDate: Date
    @State private var category: MobileActivityCategory?
    @State private var coverLocalPath: String?
    #if canImport(PhotosUI)
    @State private var coverPickerItem: PhotosPickerItem?
    #endif
    @State private var isSaving = false
    @State private var isUpdatingCover = false
    @State private var errorMessage: String?

    init(
        store: ClassPhotosStore,
        activity: MobilePhotoActivitySummary,
        onSaved: ((MobilePhotoActivitySummary) -> Void)? = nil
    ) {
        self.store = store
        self.activity = activity
        self.onSaved = onSaved
        self._name = State(initialValue: activity.name)
        self._activityDate = State(
            initialValue: CubbyISODate.date(from: activity.activityDate) ?? Date()
        )
        self._category = State(initialValue: activity.category)
        self._coverLocalPath = State(initialValue: activity.coverLocalPath)
    }

    var body: some View {
        NavigationStack {
            Form {
                Section("Details") {
                    TextField("Activity name", text: $name)
                    DatePicker("Date", selection: $activityDate, displayedComponents: .date)
                    Picker("Category", selection: $category) {
                        Text("None").tag(Optional<MobileActivityCategory>.none)
                        ForEach(MobileActivityCategory.allOrdered, id: \.self) { cat in
                            Text(cat.label).tag(Optional(cat))
                        }
                    }
                }

                Section {
                    HStack(spacing: 14) {
                        ClassroomPhotoThumbnailView(
                            localFilePath: coverLocalPath ?? activity.fallbackPhotoLocalPath,
                            maxPixelSize: 180,
                            placeholderSymbol: "photo.on.rectangle"
                        )
                        .frame(width: 72, height: 72)
                        .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))

                        VStack(alignment: .leading, spacing: 8) {
                            #if canImport(PhotosUI)
                            let coverTitle = coverLocalPath == nil ? "Choose Cover Photo" : "Change Cover Photo"
                            PhotosPicker(
                                selection: $coverPickerItem,
                                matching: .images,
                                photoLibrary: .shared()
                            ) {
                                Label(coverTitle, systemImage: "photo")
                                    .font(.subheadline.weight(.medium))
                            }
                            .disabled(isUpdatingCover)
                            .onChange(of: coverPickerItem) { _, picked in
                                guard let picked else { return }
                                coverPickerItem = nil
                                Task { await applyPickedCover(picked) }
                            }
                            #endif

                            if coverLocalPath != nil {
                                Button(role: .destructive) {
                                    Task { await clearCover() }
                                } label: {
                                    Text("Remove Cover")
                                        .font(.caption.weight(.medium))
                                }
                                .disabled(isUpdatingCover)
                            }
                        }

                        if isUpdatingCover {
                            Spacer()
                            ProgressView()
                                .controlSize(.small)
                        }
                    }
                    .padding(.vertical, 4)
                } header: {
                    Text("Cover Photo")
                } footer: {
                    Text("You can also long-press any photo inside an Activity to set it as the Cover. Delete Activity and Roster snapshot edits live on MacBook.")
                }

                if let errorMessage {
                    Section {
                        Text(errorMessage)
                            .font(.footnote)
                            .foregroundStyle(.red)
                    }
                }
            }
            .navigationTitle("Edit Activity")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") {
                        Task { await save() }
                    }
                    .disabled(name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || isSaving)
                }
            }
        }
    }

    private func save() async {
        isSaving = true
        errorMessage = nil
        defer { isSaving = false }
        do {
            let updated = try await store.updatePhotoActivity(
                id: activity.id,
                name: name,
                activityDate: CubbyISODate.todayISO(now: activityDate),
                category: category,
                clearCategory: category == nil && activity.category != nil
            )
            CubbyTheme.triggerSuccessHaptic()
            onSaved?(updated)
            dismiss()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    #if canImport(PhotosUI)
    private func applyPickedCover(_ item: PhotosPickerItem) async {
        isUpdatingCover = true
        errorMessage = nil
        defer { isUpdatingCover = false }
        do {
            guard let staged = try await ClassroomPhotosPickerImporter.stageSingleCover(item) else {
                return
            }
            let updated: MobilePhotoActivitySummary
            do {
                updated = try await store.setActivityCover(
                    activityId: activity.id,
                    fromFileURL: staged.fileURL
                )
            } catch {
                await ClassroomPhotosPickerImporter.cleanupStagedCover(staged)
                throw error
            }
            await ClassroomPhotosPickerImporter.cleanupStagedCover(staged)
            coverLocalPath = updated.coverLocalPath
            onSaved?(updated)
            CubbyTheme.triggerSuccessHaptic()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
    #endif

    private func clearCover() async {
        isUpdatingCover = true
        errorMessage = nil
        defer { isUpdatingCover = false }
        do {
            let updated = try await store.clearActivityCover(activityId: activity.id)
            coverLocalPath = nil
            onSaved?(updated)
            CubbyTheme.triggerSelectionHaptic()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}

struct UnassignedPhotosSheet: View {
    @Bindable var store: ClassPhotosStore
    @Environment(\.dismiss) private var dismiss

    @State private var selectedIds: Set<String> = []
    @State private var isCreateActivityPresented = false
    @State private var isConfirmingDelete = false
    @State private var errorMessage: String?
    #if canImport(PhotosUI)
    @State private var pickerItems: [PhotosPickerItem] = []
    #endif

    private let columns = [
        GridItem(.flexible(), spacing: 4),
        GridItem(.flexible(), spacing: 4),
        GridItem(.flexible(), spacing: 4),
    ]

    var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                if store.unassignedPhotos.isEmpty {
                    ContentUnavailableView(
                        "All Filed",
                        systemImage: "checkmark.circle",
                        description: Text("No unassigned classroom photos remaining.")
                    )
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    ScrollView {
                        LazyVGrid(columns: columns, spacing: 4) {
                            ForEach(store.unassignedPhotos) { photo in
                                let isSelected = selectedIds.contains(photo.id)
                                Button {
                                    CubbyTheme.triggerSelectionHaptic()
                                    if isSelected {
                                        selectedIds.remove(photo.id)
                                    } else {
                                        selectedIds.insert(photo.id)
                                    }
                                } label: {
                                    Color.clear
                                        .aspectRatio(1, contentMode: .fit)
                                        .overlay {
                                            if photo.fileState == .available {
                                                ClassroomPhotoThumbnailView(
                                                    localFilePath: photo.localFilePath,
                                                    maxPixelSize: 280
                                                )
                                            } else {
                                                ClassroomPhotoUnavailablePlaceholderView(
                                                    photo: photo,
                                                    style: .tile
                                                )
                                            }
                                        }
                                        .clipped()
                                        .overlay(alignment: .topTrailing) {
                                            Image(systemName: isSelected ? "checkmark.circle.fill" : "circle")
                                                .font(.title3)
                                                .foregroundStyle(isSelected ? CubbyTheme.emerald : .white)
                                                .shadow(radius: 2)
                                                .padding(6)
                                        }
                                        .overlay {
                                            if isSelected {
                                                Rectangle()
                                                    .strokeBorder(CubbyTheme.emerald, lineWidth: 3)
                                            }
                                        }
                                }
                                .buttonStyle(.plain)
                            }
                        }
                        .padding(4)
                    }

                    if !selectedIds.isEmpty {
                        Divider()
                        HStack(spacing: 12) {
                            Menu {
                                ForEach(store.activities) { activity in
                                    Button(activity.name) {
                                        Task { await moveSelected(to: activity.id) }
                                    }
                                }
                                Divider()
                                Button {
                                    isCreateActivityPresented = true
                                } label: {
                                    Label("New Activity…", systemImage: "plus")
                                }
                            } label: {
                                Label("Move \(selectedIds.count) to Activity", systemImage: "folder")
                                    .font(.subheadline.weight(.semibold))
                                    .frame(maxWidth: .infinity, minHeight: 40)
                            }
                            .buttonStyle(.borderedProminent)
                            .tint(CubbyTheme.emerald)

                            Button(role: .destructive) {
                                isConfirmingDelete = true
                            } label: {
                                Image(systemName: "trash")
                                    .frame(minWidth: 44, minHeight: 40)
                            }
                            .buttonStyle(.bordered)
                        }
                        .padding(.horizontal, 16)
                        .padding(.vertical, 10)
                        .background(CubbyTheme.secondaryGroupedBackground)
                    }
                }

                if let errorMessage {
                    Text(errorMessage)
                        .font(.footnote)
                        .foregroundStyle(.red)
                        .padding(8)
                }
            }
            .background(CubbyTheme.groupedBackground)
            .navigationTitle("Unassigned (\(store.unassignedCount))")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Done") { dismiss() }
                }
                ToolbarItem(placement: .primaryAction) {
                    HStack(spacing: 12) {
                        if !store.unassignedPhotos.isEmpty {
                            Button(selectedIds.count == store.unassignedPhotos.count ? "Deselect" : "Select All") {
                                if selectedIds.count == store.unassignedPhotos.count {
                                    selectedIds.removeAll()
                                } else {
                                    selectedIds = Set(store.unassignedPhotos.map(\.id))
                                }
                            }
                        }
                        #if canImport(PhotosUI)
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
                            Task {
                                do {
                                    _ = try await ClassroomPhotosPickerImporter.importItems(
                                        batch,
                                        activityId: nil,
                                        store: store
                                    )
                                } catch {
                                    errorMessage = error.localizedDescription
                                }
                            }
                        }
                        #endif
                    }
                }
            }
            .sheet(isPresented: $isCreateActivityPresented) {
                CreatePhotoActivitySheet(store: store) { created in
                    Task { await moveSelected(to: created.id) }
                }
            }
            .confirmationDialog(
                "Delete \(selectedIds.count) photo\(selectedIds.count == 1 ? "" : "s")?",
                isPresented: $isConfirmingDelete,
                titleVisibility: .visible
            ) {
                Button("Delete", role: .destructive) {
                    Task { await deleteSelected() }
                }
            }
        }
    }

    private func moveSelected(to activityId: String) async {
        let ids = Array(selectedIds)
        errorMessage = nil
        do {
            let result = try await store.movePhotos(photoIds: ids, toActivityId: activityId)
            let remainingIds = Set(store.unassignedPhotos.map(\.id))
            selectedIds = selectedIds.intersection(remainingIds)
            if result.movedCount > 0 {
                CubbyTheme.triggerSuccessHaptic()
            }
            if result.skippedDuplicateCount > 0 {
                if result.movedCount > 0 {
                    errorMessage =
                        "Moved \(result.movedCount) photo\(result.movedCount == 1 ? "" : "s"). Skipped \(result.skippedDuplicateCount) duplicate\(result.skippedDuplicateCount == 1 ? "" : "s") already in that Activity."
                } else {
                    errorMessage = result.skippedDuplicateCount == 1
                        ? "That photo is already in the selected Activity."
                        : "Those \(result.skippedDuplicateCount) photos are already in the selected Activity."
                }
            }
            if store.unassignedPhotos.isEmpty {
                dismiss()
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func deleteSelected() async {
        let ids = Array(selectedIds)
        errorMessage = nil
        do {
            _ = try await store.deletePhotos(photoIds: ids)
            selectedIds.removeAll()
            CubbyTheme.triggerSuccessHaptic()
            if store.unassignedPhotos.isEmpty {
                dismiss()
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}
