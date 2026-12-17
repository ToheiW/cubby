import CoreGraphics
import CubbyClient
import Foundation
import SwiftUI

// MARK: - Off-MainActor Cropped Face Thumbnail

struct FaceCropThumbnailView: View {
    let localFilePath: String?
    let faceBox: MobileNormalizedFaceBox
    var size: CGFloat = 64
    var cornerRadius: CGFloat = 12
    var maxPixelSize: Int = 640

    @Environment(\.displayScale) private var displayScale
    @State private var croppedImage: CGImage?

    private struct CropKey: Equatable {
        let path: String?
        let x: Double
        let y: Double
        let w: Double
        let h: Double
        let maxPixelSize: Int
    }

    private var cropKey: CropKey {
        CropKey(
            path: localFilePath,
            x: faceBox.x,
            y: faceBox.y,
            w: faceBox.w,
            h: faceBox.h,
            maxPixelSize: maxPixelSize
        )
    }

    var body: some View {
        Group {
            if let croppedImage {
                Image(decorative: croppedImage, scale: max(1, displayScale))
                    .resizable()
                    .scaledToFill()
            } else {
                Rectangle()
                    .fill(CubbyTheme.tertiaryGroupedBackground)
                    .overlay {
                        Image(systemName: "person.crop.square")
                            .font(.title3)
                            .foregroundStyle(.secondary.opacity(0.7))
                    }
            }
        }
        .frame(width: size, height: size)
        .clipShape(RoundedRectangle(cornerRadius: cornerRadius, style: .continuous))
        .task(id: cropKey) {
            guard let path = cropKey.path, !path.isEmpty else {
                croppedImage = nil
                return
            }
            let baseImage = await ClassroomPhotoImageCache.shared.image(
                forPath: path,
                maxPixelSize: cropKey.maxPixelSize
            )
            guard !Task.isCancelled, let baseImage else {
                croppedImage = nil
                return
            }
            let cropRect = Self.paddedPixelRect(
                faceBox: faceBox,
                imageWidth: baseImage.width,
                imageHeight: baseImage.height
            )
            croppedImage = baseImage.cropping(to: cropRect) ?? baseImage
        }
    }

    static func paddedPixelRect(
        faceBox: MobileNormalizedFaceBox,
        imageWidth: Int,
        imageHeight: Int
    ) -> CGRect {
        let imgW = Double(max(1, imageWidth))
        let imgH = Double(max(1, imageHeight))
        let padX = faceBox.w * 0.28
        let padY = faceBox.h * 0.28
        let x1 = max(0.0, faceBox.x - padX) * imgW
        let y1 = max(0.0, faceBox.y - padY) * imgH
        let x2 = min(1.0, faceBox.x + faceBox.w + padX) * imgW
        let y2 = min(1.0, faceBox.y + faceBox.h + padY) * imgH
        let w = max(1.0, x2 - x1)
        let h = max(1.0, y2 - y1)
        return CGRect(x: floor(x1), y: floor(y1), width: ceil(w), height: ceil(h))
    }
}

// MARK: - Subtle Pause / Resume & Battery/Thermal Progress Strip

struct ActivityFaceProgressBarView: View {
    let phase: FaceAnalysisPhase
    let onPause: () -> Void
    let onResume: () -> Void

    var body: some View {
        switch phase {
        case .analysing(let completed, let total):
            HStack(spacing: 10) {
                ProgressView(value: Double(completed), total: Double(max(1, total)))
                    .tint(CubbyTheme.emerald)
                    .frame(maxWidth: 96)

                Text("Matching faces \(completed)/\(max(1, total))")
                    .font(.caption.weight(.medium))
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
                    .lineLimit(2)

                Spacer(minLength: 4)

                Button {
                    CubbyTheme.triggerSelectionHaptic()
                    onPause()
                } label: {
                    Text("Pause")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(CubbyTheme.accentEmphasis)
                        .frame(minWidth: 44, minHeight: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("cubby.photos.faceAnalysisPauseButton")
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 2)
            .background(CubbyTheme.secondaryGroupedBackground)
            .accessibilityIdentifier("cubby.photos.faceAnalysisProgressBar")

        case .pausedBySystem(let reason, _, _):
            HStack(spacing: 8) {
                Image(systemName: "battery.25percent")
                    .font(.caption)
                    .foregroundStyle(CubbyTheme.warning)
                    .accessibilityHidden(true)

                Text("Paused (\(reason))")
                    .font(.caption.weight(.medium))
                    .foregroundStyle(.secondary)
                    .lineLimit(2)

                Spacer(minLength: 4)

                Button {
                    CubbyTheme.triggerSelectionHaptic()
                    onResume()
                } label: {
                    Text("Resume")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(CubbyTheme.accentEmphasis)
                        .frame(minWidth: 44, minHeight: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("cubby.photos.faceAnalysisResumeButton")
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 2)
            .background(CubbyTheme.warningTint)
            .accessibilityIdentifier("cubby.photos.faceAnalysisSystemPausedStrip")

        case .pausedByUser(let completed, let total):
            HStack(spacing: 8) {
                Image(systemName: "pause.circle")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .accessibilityHidden(true)

                Text("Face matching paused (\(completed)/\(max(1, total)))")
                    .font(.caption.weight(.medium))
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
                    .lineLimit(2)

                Spacer(minLength: 4)

                Button {
                    CubbyTheme.triggerSelectionHaptic()
                    onResume()
                } label: {
                    Text("Resume")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(CubbyTheme.accentEmphasis)
                        .frame(minWidth: 44, minHeight: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("cubby.photos.faceAnalysisResumeButton")
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 2)
            .background(CubbyTheme.secondaryGroupedBackground)
            .accessibilityIdentifier("cubby.photos.faceAnalysisUserPausedStrip")

        case .failed(let message):
            HStack(spacing: 8) {
                Image(systemName: "exclamationmark.triangle")
                    .font(.caption)
                    .foregroundStyle(CubbyTheme.warning)
                    .accessibilityHidden(true)
                Text(message)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
                Spacer(minLength: 4)
                Button {
                    onResume()
                } label: {
                    Text("Retry")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(CubbyTheme.accentEmphasis)
                        .frame(minWidth: 44, minHeight: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 2)
            .background(CubbyTheme.secondaryGroupedBackground)

        case .idle, .completed:
            EmptyView()
        }
    }
}

// MARK: - Compact Fullscreen Face Review Launcher Banner

struct ActivityFaceReviewLauncherBanner: View {
    let suggestionCount: Int
    let reviewCount: Int
    let onLaunchReview: () -> Void

    @ScaledMetric(relativeTo: .subheadline) private var badgeSize: CGFloat = 34

    private var totalCount: Int {
        suggestionCount + reviewCount
    }

    private var subtitleText: String {
        switch (suggestionCount, reviewCount) {
        case (let s, 0) where s > 0:
            return "\(s) suggested match\(s == 1 ? "" : "es") · Tap to confirm"
        case (0, let r) where r > 0:
            return "\(r) face\(r == 1 ? "" : "s") to identify · Tap to review"
        default:
            return "\(suggestionCount) suggested · \(reviewCount) to identify"
        }
    }

    private var accentColor: Color {
        suggestionCount > 0 ? CubbyTheme.accentEmphasis : CubbyTheme.warning
    }

    private var badgeFill: Color {
        suggestionCount > 0 ? CubbyTheme.emerald : CubbyTheme.warning
    }

    var body: some View {
        if totalCount > 0 {
            Button {
                CubbyTheme.triggerSelectionHaptic()
                onLaunchReview()
            } label: {
                HStack(spacing: 12) {
                    Text("\(totalCount)")
                        .font(.subheadline.weight(.bold))
                        .monospacedDigit()
                        .foregroundStyle(.white)
                        .padding(.horizontal, 8)
                        .frame(minWidth: badgeSize, minHeight: badgeSize)
                        .background(Capsule().fill(badgeFill))

                    VStack(alignment: .leading, spacing: 2) {
                        Text("Review \(totalCount) face\(totalCount == 1 ? "" : "s")")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(.primary)
                        Text(subtitleText)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .lineLimit(2)
                    }

                    Spacer(minLength: 8)

                    HStack(spacing: 4) {
                        Text("Review")
                            .font(.subheadline.weight(.semibold))
                        Image(systemName: "chevron.right")
                            .font(.caption.weight(.bold))
                    }
                    .foregroundStyle(accentColor)
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 12)
                .frame(minHeight: 54)
                .background(CubbyTheme.secondaryGroupedBackground)
                .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                        .strokeBorder(accentColor.opacity(0.32), lineWidth: 1)
                )
                .contentShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
            }
            .buttonStyle(.plain)
            .padding(.horizontal, 10)
            .padding(.vertical, 8)
            .accessibilityIdentifier("cubby.photos.reviewBanner")
        }
    }
}

// MARK: - Compact Fullscreen Untagged Photo Review Launcher Banner

struct ActivityUntaggedReviewLauncherBanner: View {
    let untaggedCount: Int
    let missingStudentCount: Int
    let onLaunchReview: () -> Void

    @ScaledMetric(relativeTo: .subheadline) private var badgeSize: CGFloat = 34

    private var subtitleText: String {
        if missingStudentCount > 0 {
            return "\(missingStudentCount) student\(missingStudentCount == 1 ? "" : "s") still missing · Tap to tag"
        }
        return "No face detected · Tap to tag manually"
    }

    var body: some View {
        if untaggedCount > 0 {
            Button {
                CubbyTheme.triggerSelectionHaptic()
                onLaunchReview()
            } label: {
                HStack(spacing: 12) {
                    Text("\(untaggedCount)")
                        .font(.subheadline.weight(.bold))
                        .monospacedDigit()
                        .foregroundStyle(.white)
                        .padding(.horizontal, 8)
                        .frame(minWidth: badgeSize, minHeight: badgeSize)
                        .background(Capsule().fill(CubbyTheme.warning))

                    VStack(alignment: .leading, spacing: 2) {
                        Text("Tag \(untaggedCount) untagged photo\(untaggedCount == 1 ? "" : "s")")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(.primary)
                        Text(subtitleText)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                            .lineLimit(2)
                    }

                    Spacer(minLength: 8)

                    HStack(spacing: 4) {
                        Text("Review")
                            .font(.subheadline.weight(.semibold))
                        Image(systemName: "chevron.right")
                            .font(.caption.weight(.bold))
                    }
                    .foregroundStyle(CubbyTheme.warning)
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 12)
                .frame(minHeight: 54)
                .background(CubbyTheme.secondaryGroupedBackground)
                .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                        .strokeBorder(CubbyTheme.warning.opacity(0.32), lineWidth: 1)
                )
                .contentShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
            }
            .buttonStyle(.plain)
            .padding(.horizontal, 10)
            .padding(.vertical, 8)
            .accessibilityIdentifier("cubby.photos.untaggedReviewBanner")
        }
    }
}

// MARK: - Clean Non-Interactive Pending Face Badge on Photo Grid Cards

struct PhotoCardPendingFaceBadge: View {
    let suggestionCount: Int
    let reviewCount: Int

    private var totalCount: Int {
        suggestionCount + reviewCount
    }

    private var dotColor: Color {
        suggestionCount > 0 ? CubbyTheme.emerald : CubbyTheme.warning
    }

    var body: some View {
        if totalCount > 0 {
            HStack(spacing: 4) {
                Circle()
                    .fill(dotColor)
                    .frame(width: 6, height: 6)
                Image(systemName: "face.smiling")
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(.white)
                Text("\(totalCount)")
                    .font(.caption2.weight(.bold))
                    .monospacedDigit()
                    .foregroundStyle(.white)
            }
            .padding(.horizontal, 7)
            .padding(.vertical, 4)
            .background(Capsule().fill(CubbyTheme.photoOverlayScrim))
            .shadow(color: .black.opacity(0.25), radius: 2, y: 1)
            .padding(5)
            .allowsHitTesting(false)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("\(totalCount) face\(totalCount == 1 ? "" : "s") to review")
            .accessibilityIdentifier("cubby.photos.pendingFaceBadge")
        }
    }
}

// MARK: - Interactive Face Bounding Box Item

public nonisolated enum InteractiveFaceBoxItem: Identifiable, Equatable, Sendable {
    case confirmedTag(MobilePhotoTag, MobileNormalizedFaceBox)
    case suggestion(MobileActivityFaceSuggestion)
    case review(MobileActivityReviewQueueItem)

    public var id: String {
        switch self {
        case .confirmedTag(let tag, _):
            return "tag:\(tag.studentId)"
        case .suggestion(let s):
            return "suggestion:\(s.faceId):\(s.studentId)"
        case .review(let r):
            return "review:\(r.faceId)"
        }
    }

    public var isPending: Bool {
        switch self {
        case .confirmedTag:
            return false
        case .suggestion, .review:
            return true
        }
    }

    public var faceBox: MobileNormalizedFaceBox {
        switch self {
        case .confirmedTag(_, let box):
            return box
        case .suggestion(let s):
            return s.faceBox
        case .review(let r):
            return r.faceBox
        }
    }

    public var badgeText: String {
        switch self {
        case .confirmedTag(let tag, _):
            return tag.studentShortName
        case .suggestion(let s):
            return "\(s.studentShortName) ✓"
        case .review(let r):
            if let top = r.candidates.first {
                return "\(top.studentShortName)?"
            }
            return "?"
        }
    }

    @MainActor
    var accentColor: Color {
        switch self {
        case .confirmedTag:
            return CubbyTheme.emerald
        case .suggestion:
            return CubbyTheme.emerald
        case .review:
            return .orange
        }
    }

    public var isDashed: Bool {
        switch self {
        case .confirmedTag:
            return false
        case .suggestion, .review:
            return true
        }
    }
}

// MARK: - "Not Listed" Manual Roster Picker Sheet

struct NotListedStudentPickerSheet: View {
    let item: MobileActivityReviewQueueItem
    let roster: [MobileActivityRosterStudent]
    let alreadyTaggedStudentIds: Set<String>
    let onResolve: (String?) -> Void
    @Environment(\.dismiss) private var dismiss

    private var candidateIds: Set<String> {
        Set(item.candidates.map(\.studentId))
    }

    private var eligibleRoster: [MobileActivityRosterStudent] {
        roster.filter { !alreadyTaggedStudentIds.contains($0.studentId) }
    }

    var body: some View {
        NavigationStack {
            List {
                Section {
                    ForEach(eligibleRoster) { student in
                        Button {
                            CubbyTheme.triggerSuccessHaptic()
                            onResolve(student.studentId)
                            dismiss()
                        } label: {
                            HStack(spacing: 10) {
                                StudentAvatarView(
                                    name: student.fullName,
                                    colorToken: student.avatarColor,
                                    localImagePath: student.avatarLocalPath,
                                    size: 32
                                )
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(student.fullName)
                                        .foregroundStyle(.primary)
                                    if candidateIds.contains(student.studentId) {
                                        Text("Suggested")
                                            .font(.caption2)
                                            .foregroundStyle(.secondary)
                                    }
                                }
                                Spacer()
                            }
                            .frame(minHeight: 40)
                        }
                    }
                } header: {
                    Text("Pick Student from Roster")
                } footer: {
                    Text("Picking a student rejects the suggested names for this face without changing manual photo counts.")
                }

                Section {
                    Button(role: .destructive) {
                        CubbyTheme.triggerSelectionHaptic()
                        onResolve(nil)
                        dismiss()
                    } label: {
                        Label("Reject Suggestions Without Tagging", systemImage: "xmark.circle")
                            .frame(minHeight: 40)
                    }
                }
            }
            .navigationTitle("Not Listed")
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
