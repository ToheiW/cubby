import CubbyClient
import CubbySync
import Foundation
import SwiftUI

/// Entry section inside **Settings** linking to **Classroom Storage** (`ADR-0020`, Ticket 07).
public struct ClassroomStorageSettingsSection: View {
    @Bindable public var store: ClassroomStorageStore
    @Bindable public var syncStore: SyncStore

    public init(store: ClassroomStorageStore, syncStore: SyncStore) {
        self.store = store
        self.syncStore = syncStore
    }

    public var body: some View {
        Section {
            NavigationLink {
                ClassroomStorageView(store: store, syncStore: syncStore)
            } label: {
                HStack(spacing: 12) {
                    Label("Classroom Storage", systemImage: "internaldrive")
                    Spacer()
                    if store.isLoading && store.summary == nil {
                        ProgressView()
                            .controlSize(.small)
                    } else if store.summary != nil {
                        Text(ClassroomStorageStore.formattedBytes(store.totalOnPhoneBytes))
                            .font(.subheadline)
                            .monospacedDigit()
                            .foregroundStyle(.secondary)
                    }
                }
                .frame(minHeight: 44)
            }
            .accessibilityIdentifier("cubby.settings.classroomStorageLink")
        } header: {
            Text("Storage")
        } footer: {
            Text("View on-iPhone Vault and Classroom photo storage, auto-offload archived semesters, or clear the local Face Cache.")
        }
        .task {
            await store.load()
        }
    }
}

/// **Settings → Classroom Storage** view (`ADR-0020`, Ticket 07).
///
/// Displays total on-iPhone **Vault** + **Classroom Storage** breakdown (per-**Semester** bytes,
/// offloaded/pruned counts, Unassigned, Avatars/Covers/Enrolments, Assets/Inbox, and local
/// **Face Cache**), the default-on **"Auto-offload archived semesters"** toggle, safe manual
/// **"Offload Archived Semesters"** + per-semester **Offload**, and **"Clear Local Face Cache"**.
/// Semester archiving/unarchiving and Vault-wide **Prune** intentionally remain on MacBook.
public struct ClassroomStorageView: View {
    @Bindable public var store: ClassroomStorageStore
    @Bindable public var syncStore: SyncStore

    public init(store: ClassroomStorageStore, syncStore: SyncStore) {
        self.store = store
        self.syncStore = syncStore
    }

    public var body: some View {
        Form {
            overviewSection
            offloadControlsSection
            semestersSection
            vaultBreakdownSection
            faceCacheSection
        }
        .navigationTitle("Classroom Storage")
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
        .refreshable {
            await store.refresh()
        }
        .task {
            await store.load()
        }
        .tint(CubbyTheme.emerald)
    }

    // MARK: - Overview

    @ViewBuilder
    private var overviewSection: some View {
        Section {
            if store.isLoading && store.summary == nil {
                HStack(spacing: 10) {
                    ProgressView()
                    Text("Calculating storage…")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                }
                .frame(minHeight: 44)
            } else if let summary = store.summary {
                storageMetricRow(
                    title: "Total on iPhone",
                    bytes: store.totalOnPhoneBytes,
                    emphasize: true
                )
                storageMetricRow(
                    title: "Cubby Vault",
                    bytes: summary.totalVaultBytes
                )
                storageMetricRow(
                    title: "Local Face Cache",
                    bytes: summary.faceCacheBytes
                )
            }

            if let statusMessage = store.statusMessage {
                Label(statusMessage, systemImage: "checkmark.circle.fill")
                    .font(.footnote.weight(.medium))
                    .foregroundStyle(CubbyTheme.emerald)
            }

            if let errorMessage = store.errorMessage {
                Label(errorMessage, systemImage: "exclamationmark.triangle.fill")
                    .font(.footnote)
                    .foregroundStyle(.red)
            }
        } header: {
            Text("On This iPhone")
        }
    }

    // MARK: - Auto-Offload & Safe Manual Offload

    @ViewBuilder
    private var offloadControlsSection: some View {
        Section {
            Toggle(
                "Auto-offload archived semesters",
                isOn: $syncStore.autoOffloadArchivedSemesters
            )
            .frame(minHeight: 44)
            .accessibilityIdentifier("cubby.storage.autoOffloadToggle")

            Button {
                CubbyTheme.triggerLightImpactHaptic()
                Task { await store.offloadArchivedSemesters() }
            } label: {
                HStack {
                    if store.isOffloading && store.offloadingSemesterId == nil {
                        ProgressView()
                            .controlSize(.small)
                    } else {
                        Image(systemName: "laptopcomputer.and.arrow.down")
                    }
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Offload Archived Semesters")
                            .font(.body.weight(.medium))
                        if store.reclaimableArchivedPhotoCount > 0 {
                            Text(
                                "Reclaim \(ClassroomStorageStore.formattedBytes(store.reclaimableArchivedBytes)) (\(store.reclaimableArchivedPhotoCount) photo\(store.reclaimableArchivedPhotoCount == 1 ? "" : "s"))"
                            )
                            .font(.caption)
                            .monospacedDigit()
                            .foregroundStyle(.secondary)
                        }
                    }
                    Spacer()
                }
                .frame(minHeight: 44)
            }
            .disabled(!store.canOffloadAllArchivedSemesters)
            .accessibilityIdentifier("cubby.storage.offloadAllButton")

            if let disabledReason = store.offloadDisabledReason {
                Label(disabledReason, systemImage: "info.circle")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .accessibilityIdentifier("cubby.storage.offloadDisabledReason")
            }
        } header: {
            Text("Archived Photo Offload")
        } footer: {
            Text(
                "Archived photos remain safely in your MacBook Vault and are automatically skipped or cleared on iPhone after verified sync. If you unarchive a Semester on MacBook, its photos re-download automatically on next sync."
            )
        }
    }

    // MARK: - Per-Semester Breakdown

    @ViewBuilder
    private var semestersSection: some View {
        Section {
            if store.semesters.isEmpty {
                Text("No Semesters yet.")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            } else {
                ForEach(store.semesters) { semester in
                    semesterRow(semester)
                }
            }
        } header: {
            Text("Semesters")
        } footer: {
            Text("Archive or unarchive Semesters and run Export & Prune on your MacBook.")
        }
    }

    private func semesterRow(_ semester: MobileSemesterStorageSummary) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                Text(semester.name)
                    .font(.body.weight(.semibold))
                    .foregroundStyle(.primary)

                Text(semester.archived ? "Archived" : "Active")
                    .font(.caption2.weight(.semibold))
                    .padding(.horizontal, 7)
                    .padding(.vertical, 2)
                    .background(
                        Capsule().fill(
                            semester.archived
                                ? Color.secondary.opacity(0.16)
                                : CubbyTheme.emerald.opacity(0.16)
                        )
                    )
                    .foregroundStyle(semester.archived ? .secondary : CubbyTheme.emerald)

                Spacer()

                Text(ClassroomStorageStore.formattedBytes(semester.onDiskBytes))
                    .font(.subheadline.weight(.medium))
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
            }

            HStack(spacing: 8) {
                Text("\(semester.onDiskPhotoCount) on iPhone")
                if semester.offloadedPhotoCount > 0 {
                    Text("· \(semester.offloadedPhotoCount) on MacBook")
                }
                if semester.prunedPhotoCount > 0 {
                    Text("· \(semester.prunedPhotoCount) archived externally")
                }
                if semester.activityCount > 0 {
                    Text("· \(semester.activityCount) activit\(semester.activityCount == 1 ? "y" : "ies")")
                }
            }
            .font(.caption)
            .monospacedDigit()
            .foregroundStyle(.secondary)

            if semester.archived && semester.onDiskPhotoCount > 0 {
                Button {
                    CubbyTheme.triggerLightImpactHaptic()
                    Task { await store.offloadSemester(id: semester.semesterId) }
                } label: {
                    HStack(spacing: 6) {
                        if store.offloadingSemesterId == semester.semesterId {
                            ProgressView()
                                .controlSize(.small)
                        } else {
                            Image(systemName: "arrow.down.circle")
                        }
                        Text(
                            "Offload (\(ClassroomStorageStore.formattedBytes(semester.onDiskBytes)))"
                        )
                        .font(.subheadline.weight(.medium))
                    }
                    .frame(minHeight: 36)
                }
                .disabled(!store.canOffloadSemester(semester))
                .accessibilityIdentifier("cubby.storage.offloadSemester.\(semester.semesterId)")
            }
        }
        .padding(.vertical, 4)
    }

    // MARK: - Classroom & Vault Breakdown

    @ViewBuilder
    private var vaultBreakdownSection: some View {
        if let summary = store.summary {
            Section("Classroom & Vault Breakdown") {
                storageMetricRow(
                    title: "Unassigned Photos (\(summary.unassignedPhotoCount))",
                    bytes: summary.unassignedBytes
                )
                storageMetricRow(
                    title: "Student Avatars",
                    bytes: summary.avatarsBytes
                )
                storageMetricRow(
                    title: "Activity Covers",
                    bytes: summary.coversBytes
                )
                storageMetricRow(
                    title: "Enrolment Portraits",
                    bytes: summary.enrolmentsBytes
                )
                storageMetricRow(
                    title: "Curriculum Assets",
                    bytes: summary.assetsBytes
                )
                storageMetricRow(
                    title: "Inbox Staging",
                    bytes: summary.inboxBytes
                )
                storageMetricRow(
                    title: "Vault Database",
                    bytes: summary.vaultDbBytes
                )
            }
        }
    }

    // MARK: - Device-Local Face Cache

    @ViewBuilder
    private var faceCacheSection: some View {
        Section {
            if let summary = store.summary {
                storageMetricRow(
                    title: "Face Cache Size",
                    bytes: summary.faceCacheBytes
                )
            }

            Button(role: .destructive) {
                CubbyTheme.triggerSelectionHaptic()
                Task { await store.clearLocalFaceCache() }
            } label: {
                HStack(spacing: 8) {
                    if store.isClearingFaceCache {
                        ProgressView()
                            .controlSize(.small)
                    } else {
                        Image(systemName: "trash")
                    }
                    Text(store.isClearingFaceCache ? "Clearing Face Cache…" : "Clear Local Face Cache")
                        .font(.body.weight(.medium))
                }
                .frame(minHeight: 44)
            }
            .disabled(store.isClearingFaceCache || store.isOffloading)
            .accessibilityIdentifier("cubby.storage.clearFaceCacheButton")
        } header: {
            Text("Local Face Cache")
        } footer: {
            Text(
                "Removes cached face embeddings stored only on this iPhone to reclaim space. Your Vault, student face consent, and Reference Galleries are unaffected and re-compute on demand."
            )
        }
    }

    private func storageMetricRow(
        title: String,
        bytes: UInt64,
        emphasize: Bool = false
    ) -> some View {
        HStack {
            Text(title)
                .font(emphasize ? .body.weight(.semibold) : .body)
            Spacer()
            Text(ClassroomStorageStore.formattedBytes(bytes))
                .font(emphasize ? .body.weight(.semibold) : .subheadline)
                .monospacedDigit()
                .foregroundStyle(emphasize ? .primary : .secondary)
        }
    }
}
