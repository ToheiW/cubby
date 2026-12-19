import CoreGraphics
import CubbyClient
import Foundation
import SwiftUI

// MARK: - Slide-Up Tags & Actions Inspector Sheet

struct LightboxTagsAndActionsSheet: View {
    let photo: MobileClassroomPhoto
    let detail: PhotoActivityDetailView
    let store: ClassPhotosStore
    let onToggleManualTag: (MobileActivityRosterStudent, Bool) async -> Void
    let onToggleReportStar: (MobileActivityRosterStudent, Bool) async -> Void
    let onSetAsCover: () async -> Void
    let onTapMove: () -> Void
    let onTapShare: () -> Void
    let onTapDelete: () -> Void

    @Environment(\.dismiss) private var dismiss

    private var taggedStudentIds: Set<String> {
        Set(photo.tags.map(\.studentId))
    }

    private var reportSelectedIds: Set<String> {
        Set(photo.reportSelectedStudentIds)
    }

    private var taggedRosterStudents: [MobileActivityRosterStudent] {
        detail.roster.filter { taggedStudentIds.contains($0.studentId) }
    }

    private var availability: ClassroomPhotoActionAvailability {
        store.actionAvailability(for: photo)
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    // Quick Actions Row
                    HStack(spacing: 10) {
                        Button {
                            Task {
                                await onSetAsCover()
                                dismiss()
                            }
                        } label: {
                            Label("Cover", systemImage: "photo.artframe")
                                .font(.subheadline.weight(.semibold))
                                .frame(maxWidth: .infinity, minHeight: 44)
                        }
                        .buttonStyle(.bordered)
                        .disabled(!availability.canSetAsCover)
                        .accessibilityIdentifier("cubby.photos.detailSetAsCoverButton")

                        Button {
                            onTapMove()
                        } label: {
                            Label("Move", systemImage: "folder")
                                .font(.subheadline.weight(.semibold))
                                .frame(maxWidth: .infinity, minHeight: 44)
                        }
                        .buttonStyle(.bordered)

                        Button {
                            onTapShare()
                        } label: {
                            Label("Share", systemImage: "square.and.arrow.up")
                                .font(.subheadline.weight(.semibold))
                                .frame(maxWidth: .infinity, minHeight: 44)
                        }
                        .buttonStyle(.bordered)
                        .disabled(!availability.canShare)
                        .accessibilityIdentifier("cubby.photos.detailShareButton")
                    }

                    // Manual Photo Tag toggles
                    VStack(alignment: .leading, spacing: 10) {
                        Text("Tagged Students")
                            .font(.headline)
                        Text("Tagging never changes manual photo counts automatically.")
                            .font(.caption)
                            .foregroundStyle(.secondary)

                        LazyVGrid(
                            columns: [GridItem(.adaptive(minimum: 120), spacing: 8)],
                            spacing: 8
                        ) {
                            ForEach(detail.roster) { student in
                                let isTagged = taggedStudentIds.contains(student.studentId)
                                Button {
                                    Task { await onToggleManualTag(student, isTagged) }
                                } label: {
                                    HStack(spacing: 8) {
                                        Image(systemName: isTagged ? "checkmark.circle.fill" : "circle")
                                            .font(.subheadline)
                                            .foregroundStyle(isTagged ? .white : .secondary)
                                        Text(student.shortName)
                                            .font(.subheadline.weight(.medium))
                                            .lineLimit(1)
                                    }
                                    .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                                    .padding(.horizontal, 12)
                                    .background(
                                        RoundedRectangle(cornerRadius: 12, style: .continuous)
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

                    // Optional ★ Semester Report toggle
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
                                                await onToggleReportStar(student, isStarred)
                                            }
                                        } label: {
                                            Label(
                                                isStarred ? "Selected" : "★ Report",
                                                systemImage: isStarred ? "star.fill" : "star"
                                            )
                                            .font(.subheadline.weight(.semibold))
                                            .frame(minHeight: 36)
                                        }
                                        .buttonStyle(.bordered)
                                        .tint(isStarred ? .orange : CubbyTheme.emerald)
                                        .accessibilityIdentifier("cubby.photos.reportStar.\(student.studentId)")
                                    }
                                    .padding(12)
                                    .background(
                                        RoundedRectangle(cornerRadius: 12, style: .continuous)
                                            .fill(CubbyTheme.secondaryGroupedBackground)
                                    )
                                }
                            }
                        }
                    }

                    Button(role: .destructive) {
                        onTapDelete()
                    } label: {
                        Label("Delete Photo", systemImage: "trash")
                            .font(.subheadline.weight(.semibold))
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.bordered)
                    .padding(.top, 4)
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
        }
    }
}
