import CubbyClient
import Foundation
import SwiftUI

// MARK: - Redesigned Activity Roster Sheet (Grouped Sections, 44pt Optimistic Steppers, Inline Sync Counts)

struct ActivityRosterSheet: View {
    @State var detail: PhotoActivityDetailView
    let store: ClassPhotosStore
    let onUpdated: (PhotoActivityDetailView) -> Void
    @Environment(\.dismiss) private var dismiss

    @State private var optimisticCounts: [String: UInt32] = [:]
    @State private var pendingSaveTasks: [String: Task<Void, Never>] = [:]
    @State private var statusBanner: String?
    @State private var errorMessage: String?
    @State private var isSyncing = false

    private func effectiveCount(for student: MobileActivityRosterStudent) -> UInt32 {
        optimisticCounts[student.studentId] ?? student.photoCount
    }

    private var syncableStudentCount: Int {
        detail.roster.reduce(0) { acc, student in
            acc + (student.taggedPhotoCount > effectiveCount(for: student) ? 1 : 0)
        }
    }

    private var canSyncUpward: Bool {
        syncableStudentCount > 0
    }

    private var needsPhotosStudents: [MobileActivityRosterStudent] {
        detail.roster.filter { effectiveCount(for: $0) == 0 }
    }

    private var photographedStudents: [MobileActivityRosterStudent] {
        detail.roster.filter { effectiveCount(for: $0) > 0 }
    }

    var body: some View {
        NavigationStack {
            List {
                if let statusBanner {
                    Section {
                        HStack(spacing: 8) {
                            Image(systemName: "checkmark.circle.fill")
                                .foregroundStyle(CubbyTheme.emerald)
                                .accessibilityHidden(true)
                            Text(statusBanner)
                                .font(.footnote.weight(.medium))
                                .foregroundStyle(CubbyTheme.accentEmphasis)
                            Spacer()
                            Button {
                                self.statusBanner = nil
                            } label: {
                                Image(systemName: "xmark")
                                    .font(.caption.weight(.semibold))
                                    .foregroundStyle(.secondary)
                                    .frame(minWidth: 36, minHeight: 36)
                                    .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .accessibilityLabel("Dismiss status")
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

                if canSyncUpward {
                    Section {
                        Button {
                            Task { await syncCountsUpward() }
                        } label: {
                            HStack(spacing: 12) {
                                if isSyncing {
                                    ProgressView()
                                        .controlSize(.small)
                                } else {
                                    Image(systemName: "arrow.up.circle.fill")
                                        .font(.title3)
                                        .foregroundStyle(CubbyTheme.accentEmphasis)
                                        .accessibilityHidden(true)
                                }

                                VStack(alignment: .leading, spacing: 2) {
                                    Text("Sync Counts")
                                        .font(.subheadline.weight(.semibold))
                                        .foregroundStyle(CubbyTheme.accentEmphasis)
                                    Text(
                                        "Raise \(syncableStudentCount) student\(syncableStudentCount == 1 ? "" : "s") to match tagged photos"
                                    )
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                                }

                                Spacer()

                                Text("Apply")
                                    .font(.subheadline.weight(.semibold))
                                    .foregroundStyle(CubbyTheme.accentEmphasis)
                            }
                            .frame(minHeight: 44)
                        }
                        .disabled(isSyncing)
                        .accessibilityIdentifier("cubby.photos.syncCountUpButton")
                    }
                }

                if !needsPhotosStudents.isEmpty {
                    Section {
                        ForEach(needsPhotosStudents) { student in
                            rosterStudentRow(student)
                        }
                    } header: {
                        Text("Needs Photos (\(needsPhotosStudents.count))")
                            .foregroundStyle(CubbyTheme.warning)
                    }
                }

                if !photographedStudents.isEmpty {
                    Section {
                        ForEach(photographedStudents) { student in
                            rosterStudentRow(student)
                        }
                    } header: {
                        Text("Photographed (\(photographedStudents.count))")
                    }
                }

                Section {
                    EmptyView()
                } footer: {
                    Text(
                        "Manual counts track who was photographed even before tagging. Sync Counts only raises counts up to tagged totals. Adding or removing students from this Activity happens on MacBook."
                    )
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
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                        .font(.subheadline.weight(.semibold))
                }
            }
        }
    }

    private func rosterStudentRow(_ student: MobileActivityRosterStudent) -> some View {
        let count = effectiveCount(for: student)
        let isPhotographed = count > 0

        return HStack(spacing: 10) {
            StudentAvatarView(
                name: student.fullName,
                colorToken: student.avatarColor,
                localImagePath: student.avatarLocalPath,
                size: 36
            )

            VStack(alignment: .leading, spacing: 2) {
                Text(student.fullName)
                    .font(.body.weight(.medium))
                Text("Tagged in \(student.taggedPhotoCount) photo\(student.taggedPhotoCount == 1 ? "" : "s")")
                    .font(.caption)
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
            }

            Spacer(minLength: 4)

            HStack(spacing: 2) {
                Button {
                    guard count > 0 else { return }
                    enqueueCountChange(studentId: student.studentId, newCount: count - 1)
                } label: {
                    Image(systemName: "minus.circle.fill")
                        .font(.title3)
                        .foregroundStyle(count > 0 ? Color.secondary : Color.secondary.opacity(0.3))
                        .frame(minWidth: 44, minHeight: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .disabled(count == 0)
                .accessibilityLabel("Decrease \(student.shortName) photo count")

                Text("\(count)")
                    .font(.body.weight(.semibold))
                    .monospacedDigit()
                    .frame(minWidth: 26)
                    .foregroundStyle(isPhotographed ? CubbyTheme.accentEmphasis : CubbyTheme.warning)
                    .accessibilityLabel("\(count) photos")

                Button {
                    enqueueCountChange(studentId: student.studentId, newCount: count + 1)
                } label: {
                    Image(systemName: "plus.circle.fill")
                        .font(.title3)
                        .foregroundStyle(CubbyTheme.emerald)
                        .frame(minWidth: 44, minHeight: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Increase \(student.shortName) photo count")
            }
        }
        .padding(.vertical, 2)
    }

    /// Applies an immediate optimistic count update and coalesces rapid taps for the same student
    /// so sequential clicks never race or drop increments.
    private func enqueueCountChange(studentId: String, newCount: UInt32) {
        errorMessage = nil
        optimisticCounts[studentId] = newCount
        CubbyTheme.triggerSelectionHaptic()

        pendingSaveTasks[studentId]?.cancel()
        pendingSaveTasks[studentId] = Task {
            do {
                let updated = try await store.setStudentPhotoCount(
                    activityId: detail.activity.id,
                    studentId: studentId,
                    photoCount: newCount
                )
                guard !Task.isCancelled else { return }
                detail = updated
                if optimisticCounts[studentId] == newCount {
                    optimisticCounts.removeValue(forKey: studentId)
                }
                onUpdated(updated)
            } catch is CancellationError {
                return
            } catch {
                guard !Task.isCancelled else { return }
                optimisticCounts.removeValue(forKey: studentId)
                errorMessage = error.localizedDescription
            }
        }
    }

    private func syncCountsUpward() async {
        isSyncing = true
        errorMessage = nil
        defer { isSyncing = false }
        do {
            let res = try await store.syncTagCounts(activityId: detail.activity.id)
            optimisticCounts.removeAll()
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
