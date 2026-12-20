import CubbyClient
import Foundation
import SwiftUI

// MARK: - Pick for Parents (Student-Grouped Horizontal Rows)

extension ClassPhotoActivityDetailView {
    var pickForParentsGroupedBody: some View {
        let cov = controller.parentCoverage
        let grouped = controller.parentGroupedRows

        return ScrollViewReader { proxy in
            VStack(spacing: 0) {
                pickForParentsHeader(coverage: cov, scrollProxy: proxy)
                Divider()

                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 12) {
                        if controller.parentsUncoveredOnly && grouped.studentRows.isEmpty {
                            allStudentsCoveredCard
                        } else {
                            ForEach(grouped.studentRows) { row in
                                parentStudentRowCard(row)
                                    .id("parent-row-\(row.student.studentId)")
                            }
                        }

                        if !controller.parentsUncoveredOnly && !grouped.untaggedPhotos.isEmpty {
                            parentUntaggedPhotosCard(grouped.untaggedPhotos)
                        }

                        if !grouped.untaggedStudents.isEmpty {
                            let names = grouped.untaggedStudents.map(\.shortName).joined(separator: ", ")
                            Text(
                                "\(grouped.untaggedStudents.count) student\(grouped.untaggedStudents.count == 1 ? "" : "s") \(grouped.untaggedStudents.count == 1 ? "has" : "have") no tagged photos yet (\(names))."
                            )
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .padding(.horizontal, 6)
                            .padding(.bottom, 8)
                        }
                    }
                    .padding(.horizontal, 12)
                    .padding(.vertical, 12)
                }
                .background(CubbyTheme.groupedBackground)
            }
        }
    }

    private func pickForParentsHeader(
        coverage cov: ParentAlbumCoverageSummary,
        scrollProxy: ScrollViewProxy
    ) -> some View {
        let rosterById = Dictionary(uniqueKeysWithValues: controller.roster.map { ($0.studentId, $0) })
        let jumpStudents = controller.parentsRowOrder.compactMap { rosterById[$0] }

        return VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 8) {
                Text(
                    cov.totalTaggedCount > 0
                        ? (cov.allTaggedStudentsCovered
                            ? "All \(cov.totalTaggedCount) tagged students covered"
                            : "\(cov.coveredTaggedCount)/\(cov.totalTaggedCount) covered · \(cov.uncoveredTaggedStudentIds.count) left")
                        : "Select photos to share with parents"
                )
                .font(.caption.weight(.semibold))
                .monospacedDigit()
                .foregroundStyle(cov.allTaggedStudentsCovered ? CubbyTheme.accentEmphasis : CubbyTheme.warning)
                .lineLimit(1)

                Spacer(minLength: 4)

                if cov.totalTaggedCount > 0 {
                    Button {
                        CubbyTheme.triggerSelectionHaptic()
                        withAnimation(animationForTransitions) {
                            controller.parentsUncoveredOnly.toggle()
                        }
                    } label: {
                        Text(
                            controller.parentsUncoveredOnly
                                ? "Need only (\(cov.uncoveredTaggedStudentIds.count))"
                                : "Need only"
                        )
                        .font(.caption2.weight(.semibold))
                        .monospacedDigit()
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                        .background(
                            Capsule().fill(
                                controller.parentsUncoveredOnly
                                    ? CubbyTheme.warning
                                    : CubbyTheme.tertiaryGroupedBackground
                            )
                        )
                        .foregroundStyle(controller.parentsUncoveredOnly ? Color.white : Color.primary)
                        .frame(minHeight: 44)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(controller.parentsUncoveredOnly ? .isSelected : [])
                }
            }
            .padding(.horizontal, 14)

            if !jumpStudents.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(jumpStudents) { student in
                            let isCovered = cov.coveredStudentIds.contains(student.studentId)
                            Button {
                                CubbyTheme.triggerSelectionHaptic()
                                if controller.parentsUncoveredOnly && isCovered {
                                    controller.parentsUncoveredOnly = false
                                }
                                withAnimation(animationForTransitions) {
                                    scrollProxy.scrollTo("parent-row-\(student.studentId)", anchor: .top)
                                }
                            } label: {
                                HStack(spacing: 6) {
                                    StudentAvatarView(
                                        name: student.fullName,
                                        colorToken: student.avatarColor,
                                        localImagePath: student.avatarLocalPath,
                                        size: 20
                                    )
                                    Text(student.shortName)
                                        .font(.caption.weight(.semibold))
                                        .foregroundStyle(.primary)
                                        .lineLimit(1)
                                    Text(isCovered ? "✓" : "Need")
                                        .font(.caption2.weight(.bold))
                                        .padding(.horizontal, 6)
                                        .padding(.vertical, 2)
                                        .background(
                                            Capsule().fill(
                                                isCovered
                                                    ? CubbyTheme.emerald.opacity(0.15)
                                                    : CubbyTheme.warningTint
                                            )
                                        )
                                        .foregroundStyle(
                                            isCovered ? CubbyTheme.accentEmphasis : CubbyTheme.warning
                                        )
                                }
                                .padding(.horizontal, 9)
                                .padding(.vertical, 5)
                                .background(Capsule().fill(CubbyTheme.tertiaryGroupedBackground))
                                .overlay(
                                    Capsule().strokeBorder(
                                        isCovered ? .clear : CubbyTheme.warning.opacity(0.55),
                                        lineWidth: 1.25
                                    )
                                )
                                .frame(minHeight: 44)
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .accessibilityLabel(
                                "Jump to \(student.fullName), \(isCovered ? "covered" : "needs photo")"
                            )
                        }
                    }
                    .padding(.horizontal, 14)
                    .padding(.bottom, 4)
                }
            }
        }
        .background(CubbyTheme.secondaryGroupedBackground)
        .accessibilityIdentifier("cubby.photos.rosterStrip")
    }

    private func parentStudentRowCard(_ row: ParentAlbumStudentRow) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 10) {
                StudentAvatarView(
                    name: row.student.fullName,
                    colorToken: row.student.avatarColor,
                    localImagePath: row.student.avatarLocalPath,
                    size: 30
                )

                VStack(alignment: .leading, spacing: 1) {
                    Text(row.student.fullName)
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.primary)
                        .lineLimit(1)
                    Text("\(row.photos.count) tagged photo\(row.photos.count == 1 ? "" : "s")")
                        .font(.caption)
                        .monospacedDigit()
                        .foregroundStyle(.secondary)
                }

                Spacer(minLength: 8)

                if row.isCovered {
                    Label("\(row.pickedCount) picked", systemImage: "checkmark")
                        .font(.caption2.weight(.semibold))
                        .monospacedDigit()
                        .padding(.horizontal, 9)
                        .padding(.vertical, 4)
                        .background(Capsule().fill(CubbyTheme.emerald.opacity(0.15)))
                        .foregroundStyle(CubbyTheme.accentEmphasis)
                } else {
                    Text("Need")
                        .font(.caption2.weight(.semibold))
                        .padding(.horizontal, 9)
                        .padding(.vertical, 4)
                        .background(Capsule().fill(CubbyTheme.warningTint))
                        .foregroundStyle(CubbyTheme.warning)
                }
            }
            .padding(.horizontal, 12)
            .padding(.top, 11)

            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(spacing: 8) {
                    ForEach(Array(row.photos.enumerated()), id: \.element.id) { index, photo in
                        parentRowPhotoTile(
                            photo,
                            student: row.student,
                            index: index,
                            total: row.photos.count
                        )
                    }
                }
                .padding(.horizontal, 12)
                .padding(.bottom, 12)
            }
        }
        .background(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(CubbyTheme.secondaryGroupedBackground)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .strokeBorder(
                    row.isCovered ? .clear : CubbyTheme.warning.opacity(0.28),
                    lineWidth: 1
                )
        )
    }

    private func parentUntaggedPhotosCard(_ photos: [MobileClassroomPhoto]) -> some View {
        let pickedCount = photos.reduce(0) { $0 + (controller.parentSelection.isSelected($1.id) ? 1 : 0) }

        return VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                VStack(alignment: .leading, spacing: 1) {
                    Text("Untagged Photos")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.primary)
                    Text("\(photos.count) scene or untagged shot\(photos.count == 1 ? "" : "s")")
                        .font(.caption)
                        .monospacedDigit()
                        .foregroundStyle(.secondary)
                }

                Spacer(minLength: 8)

                if pickedCount > 0 {
                    Text("\(pickedCount) picked")
                        .font(.caption2.weight(.semibold))
                        .monospacedDigit()
                        .padding(.horizontal, 9)
                        .padding(.vertical, 4)
                        .background(Capsule().fill(CubbyTheme.emerald.opacity(0.15)))
                        .foregroundStyle(CubbyTheme.accentEmphasis)
                }
            }
            .padding(.horizontal, 12)
            .padding(.top, 11)

            ScrollView(.horizontal, showsIndicators: false) {
                LazyHStack(spacing: 8) {
                    ForEach(Array(photos.enumerated()), id: \.element.id) { index, photo in
                        parentRowPhotoTile(
                            photo,
                            student: nil,
                            index: index,
                            total: photos.count
                        )
                    }
                }
                .padding(.horizontal, 12)
                .padding(.bottom, 12)
            }
        }
        .background(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(CubbyTheme.secondaryGroupedBackground)
        )
    }

    private func parentRowPhotoTile(
        _ photo: MobileClassroomPhoto,
        student: MobileActivityRosterStudent?,
        index: Int,
        total: Int
    ) -> some View {
        let availability = store.actionAvailability(for: photo)
        let isSelected = controller.parentSelection.isSelected(photo.id)
        let isReportStarred = !photo.reportSelectedStudentIds.isEmpty
        let companionLabel = student.flatMap {
            ParentAlbumSelection.companionNamesLabel(in: photo, excluding: $0.studentId)
        }
        let tileSize: CGFloat = student == nil ? 104 : 116

        let accessibilitySummary: String = {
            var parts: [String] = []
            if let student {
                parts.append("\(student.shortName) photo \(index + 1) of \(total)")
            } else {
                parts.append("Untagged photo \(index + 1) of \(total)")
            }
            if let companionLabel {
                parts.append("group photo \(companionLabel)")
            }
            if isReportStarred {
                parts.append("starred for report")
            }
            if !availability.canPickForParents {
                parts.append(availability.placeholderTitle ?? "unavailable")
            } else {
                parts.append(isSelected ? "selected for parents" : "not selected")
            }
            return parts.joined(separator: ", ")
        }()

        return Button {
            guard availability.canPickForParents else { return }
            CubbyTheme.triggerSelectionHaptic()
            withAnimation(animationForTransitions) {
                controller.toggleParentPhoto(photo)
            }
        } label: {
            ZStack {
                if availability.fileState == .available {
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
            .frame(width: tileSize, height: tileSize)
            .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
            .overlay(alignment: .topLeading) {
                if isReportStarred {
                    Image(systemName: "star.fill")
                        .font(.caption2.weight(.bold))
                        .foregroundStyle(.yellow)
                        .padding(5)
                        .background(Circle().fill(CubbyTheme.photoOverlayScrim))
                        .padding(6)
                }
            }
            .overlay(alignment: .topTrailing) {
                if availability.canPickForParents {
                    selectionBadge(isSelected: isSelected)
                        .padding(6)
                }
            }
            .overlay(alignment: .bottomLeading) {
                if let companionLabel {
                    Text(companionLabel)
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(.white)
                        .lineLimit(1)
                        .padding(.horizontal, 7)
                        .padding(.vertical, 3)
                        .background(Capsule().fill(CubbyTheme.photoOverlayScrim))
                        .padding(6)
                }
            }
            .overlay {
                if isSelected {
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .strokeBorder(CubbyTheme.emerald, lineWidth: 3)
                }
            }
            .opacity(availability.canPickForParents ? 1.0 : 0.55)
        }
        .buttonStyle(.plain)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(accessibilitySummary)
        .accessibilityAddTraits(isSelected ? .isSelected : [])
    }

    private var allStudentsCoveredCard: some View {
        VStack(spacing: 10) {
            Image(systemName: "checkmark.circle.fill")
                .font(.title)
                .foregroundStyle(CubbyTheme.emerald)
            Text("All Tagged Students Covered")
                .font(.headline)
            Text(
                "Every student with tagged photos is included in your \(controller.parentSelection.selectedPhotoIds.count) picked photo\(controller.parentSelection.selectedPhotoIds.count == 1 ? "" : "s")."
            )
            .font(.subheadline)
            .foregroundStyle(.secondary)
            .multilineTextAlignment(.center)
            Button("Show All Student Rows") {
                CubbyTheme.triggerSelectionHaptic()
                withAnimation(animationForTransitions) {
                    controller.parentsUncoveredOnly = false
                }
            }
            .font(.subheadline.weight(.semibold))
            .buttonStyle(.bordered)
            .tint(CubbyTheme.emerald)
            .padding(.top, 4)
        }
        .frame(maxWidth: .infinity)
        .padding(20)
        .background(
            RoundedRectangle(cornerRadius: 16, style: .continuous)
                .fill(CubbyTheme.secondaryGroupedBackground)
        )
    }
}
