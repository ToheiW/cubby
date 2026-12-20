import CubbyClient
import Foundation
import SwiftUI

// MARK: - Top Horizontal Missing / Roster Strip (Normal Mode)

extension ClassPhotoActivityDetailView {
    var rosterStripHeader: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 8) {
                if let filtered = controller.filteredStudent {
                    Label("Tagged: \(filtered.shortName)", systemImage: "line.3.horizontal.decrease.circle.fill")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(CubbyTheme.accentEmphasis)
                        .lineLimit(1)
                } else if controller.photoFilter == .untagged {
                    Label("Untagged (\(controller.untaggedPhotoCount))", systemImage: "line.3.horizontal.decrease.circle.fill")
                        .font(.caption.weight(.semibold))
                        .monospacedDigit()
                        .foregroundStyle(CubbyTheme.warning)
                        .lineLimit(1)
                } else {
                    Text(
                        controller.activeActivity.missingCount > 0
                            ? "\(controller.activeActivity.missingCount) missing · \(controller.activeActivity.photographedCount)/\(controller.activeActivity.rosteredCount)"
                            : "All \(controller.activeActivity.rosteredCount) students photographed"
                    )
                    .font(.caption.weight(.semibold))
                    .monospacedDigit()
                    .foregroundStyle(
                        controller.activeActivity.missingCount > 0 ? CubbyTheme.warning : CubbyTheme.accentEmphasis
                    )
                    .lineLimit(1)
                }

                Spacer(minLength: 4)

                if controller.photoFilter != .all {
                    Button {
                        CubbyTheme.triggerSelectionHaptic()
                        withAnimation(animationForTransitions) {
                            controller.photoFilter = .all
                        }
                    } label: {
                        Text("Show All")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(CubbyTheme.accentEmphasis)
                            .frame(minHeight: 44)
                            .padding(.horizontal, 6)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                } else if !controller.allPhotos.isEmpty {
                    let canPickAny = store.canPickForParents(photos: controller.allPhotos)
                    Button {
                        enterPickForParentsMode()
                    } label: {
                        Label("Pick for Parents", systemImage: "square.and.arrow.up")
                            .font(.caption.weight(.semibold))
                            .padding(.horizontal, 10)
                            .padding(.vertical, 6)
                            .background(Capsule().fill(CubbyTheme.emerald.opacity(0.14)))
                            .foregroundStyle(CubbyTheme.accentEmphasis)
                            .frame(minHeight: 44)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .disabled(!canPickAny)
                    .opacity(canPickAny ? 1.0 : 0.45)
                    .accessibilityIdentifier("cubby.photos.pickForParentsToggle")
                }
            }
            .padding(.horizontal, 14)

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    if controller.photoFilter != .all {
                        Button {
                            CubbyTheme.triggerSelectionHaptic()
                            withAnimation(animationForTransitions) {
                                controller.photoFilter = .all
                            }
                        } label: {
                            Text("All")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(.primary)
                                .padding(.horizontal, 12)
                                .padding(.vertical, 7)
                                .background(Capsule().fill(CubbyTheme.tertiaryGroupedBackground))
                                .frame(minHeight: 44)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Show all photos")
                    }

                    if controller.untaggedPhotoCount > 0 || controller.photoFilter == .untagged {
                        untaggedFilterChip
                    }

                    ForEach(controller.roster) { student in
                        rosterChip(student)
                    }
                }
                .padding(.horizontal, 14)
                .padding(.bottom, 4)
            }

            if let hintStudent = controller.untaggedHintStudent {
                untaggedStudentInlineCue(hintStudent)
                    .padding(.horizontal, 14)
                    .padding(.bottom, 8)
                    .transition(.opacity)
            }
        }
        .background(CubbyTheme.secondaryGroupedBackground)
        .accessibilityIdentifier("cubby.photos.rosterStrip")
    }

    private var untaggedFilterChip: some View {
        let isFiltered = controller.photoFilter == .untagged

        return Button {
            CubbyTheme.triggerSelectionHaptic()
            withAnimation(animationForTransitions) {
                controller.untaggedHintStudentId = nil
                controller.photoFilter = isFiltered ? .all : .untagged
            }
        } label: {
            HStack(spacing: 6) {
                Image(systemName: "tag.slash")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(CubbyTheme.warning)
                    .accessibilityHidden(true)

                Text("Untagged")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.primary)
                    .lineLimit(1)

                Text("\(controller.untaggedPhotoCount)")
                    .font(.caption2.weight(.bold))
                    .monospacedDigit()
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(Capsule().fill(CubbyTheme.warningTint))
                    .foregroundStyle(CubbyTheme.warning)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 5)
            .background(
                Capsule().fill(
                    isFiltered
                        ? CubbyTheme.warningTint
                        : CubbyTheme.tertiaryGroupedBackground
                )
            )
            .overlay(
                Capsule().strokeBorder(
                    isFiltered ? CubbyTheme.warning : CubbyTheme.warning.opacity(0.45),
                    lineWidth: isFiltered ? 1.5 : 1
                )
            )
            .frame(minHeight: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Untagged photos, \(controller.untaggedPhotoCount)")
        .accessibilityHint("Filters to photos with no students tagged yet")
        .accessibilityAddTraits(isFiltered ? .isSelected : [])
        .accessibilityIdentifier("cubby.photos.untaggedFilterChip")
    }

    private func rosterChip(_ student: MobileActivityRosterStudent) -> some View {
        let isFiltered = controller.photoFilter == .student(student.studentId)
        let badgeTint = student.isPhotographed ? CubbyTheme.accentEmphasis : CubbyTheme.warning
        let badgeFill = student.isPhotographed ? CubbyTheme.emerald.opacity(0.15) : CubbyTheme.warningTint
        let hasManualOnly = student.photoCount > 0 && student.taggedPhotoCount == 0

        return Button {
            CubbyTheme.triggerSelectionHaptic()
            withAnimation(animationForTransitions) {
                if controller.photoFilter == .student(student.studentId) {
                    controller.photoFilter = .all
                    controller.untaggedHintStudentId = nil
                } else if student.taggedPhotoCount == 0 {
                    controller.photoFilter = .all
                    controller.untaggedHintStudentId = student.studentId
                } else {
                    controller.photoFilter = .student(student.studentId)
                    controller.untaggedHintStudentId = nil
                }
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

                if hasManualOnly {
                    Circle()
                        .fill(Color.secondary.opacity(0.55))
                        .frame(width: 5, height: 5)
                        .accessibilityHidden(true)
                }

                Text("\(student.photoCount)")
                    .font(.caption2.weight(.bold))
                    .monospacedDigit()
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(Capsule().fill(badgeFill))
                    .foregroundStyle(badgeTint)
            }
            .padding(.horizontal, 10)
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
                    isFiltered ? CubbyTheme.emerald : .clear,
                    lineWidth: 1.5
                )
            )
            .frame(minHeight: 44)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(
            "\(student.fullName), \(student.photoCount) counted in roster, \(student.taggedPhotoCount) tagged in photos"
        )
        .accessibilityHint(
            student.taggedPhotoCount > 0
                ? "Filters photos tagged with \(student.shortName)"
                : "Shows why no tagged photos appear yet"
        )
        .accessibilityAddTraits(isFiltered ? .isSelected : [])
        .accessibilityIdentifier("cubby.photos.rosterChip.\(student.studentId)")
    }

    private func untaggedStudentInlineCue(_ student: MobileActivityRosterStudent) -> some View {
        let untaggedCount = controller.untaggedPhotoCount
        let message: String = {
            if untaggedCount > 0 {
                let untaggedLabel = "\(untaggedCount) untagged photo\(untaggedCount == 1 ? "" : "s")"
                if student.photoCount > 0 {
                    return "\(student.shortName) has \(student.photoCount) counted in Roster, 0 tagged yet · \(untaggedLabel) here."
                }
                return "\(student.shortName) has 0 tagged photos yet — check \(untaggedLabel) in this Activity."
            }
            return student.photoCount > 0
                ? "\(student.shortName) has \(student.photoCount) counted in Roster, 0 tagged in photos yet."
                : "\(student.shortName) has 0 photos counted or tagged yet."
        }()

        return HStack(spacing: 8) {
            Text(message)
                .font(.caption)
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)

            Spacer(minLength: 4)

            if untaggedCount > 0 {
                Button("Check Untagged") {
                    CubbyTheme.triggerSelectionHaptic()
                    withAnimation(animationForTransitions) {
                        controller.untaggedHintStudentId = nil
                        controller.photoFilter = .untagged
                    }
                }
                .font(.caption.weight(.semibold))
                .foregroundStyle(CubbyTheme.warning)
                .padding(.horizontal, 8)
                .frame(minHeight: 36)
                .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(CubbyTheme.warningTint))
                .accessibilityIdentifier("cubby.photos.checkUntaggedFromCueButton")
            }

            Button("Roster") {
                CubbyTheme.triggerSelectionHaptic()
                controller.untaggedHintStudentId = nil
                controller.isRosterSheetPresented = true
            }
            .font(.caption.weight(.semibold))
            .foregroundStyle(CubbyTheme.accentEmphasis)
            .padding(.horizontal, 8)
            .frame(minHeight: 36)
            .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(CubbyTheme.emerald.opacity(0.14)))

            Button {
                withAnimation(animationForTransitions) {
                    controller.untaggedHintStudentId = nil
                }
            } label: {
                Image(systemName: "xmark")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .frame(minWidth: 36, minHeight: 36)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Dismiss hint")
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .fill(CubbyTheme.groupedBackground)
        )
    }
}
