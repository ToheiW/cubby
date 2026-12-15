import CoreGraphics
import CubbyClient
import Foundation
import SwiftUI

// MARK: - Off-MainActor Cropped Face Thumbnail

struct FaceCropThumbnailView: View {
    let localFilePath: String?
    let faceBox: MobileNormalizedFaceBox
    var size: CGFloat = 64

    @Environment(\.displayScale) private var displayScale
    @State private var croppedImage: CGImage?

    private struct CropKey: Equatable {
        let path: String?
        let x: Double
        let y: Double
        let w: Double
        let h: Double
    }

    private var cropKey: CropKey {
        CropKey(path: localFilePath, x: faceBox.x, y: faceBox.y, w: faceBox.w, h: faceBox.h)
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
        .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
        .task(id: cropKey) {
            guard let path = cropKey.path, !path.isEmpty else {
                croppedImage = nil
                return
            }
            let baseImage = await ClassroomPhotoImageCache.shared.image(
                forPath: path,
                maxPixelSize: 640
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
                    .frame(maxWidth: 110)

                Text("Matching faces \(completed)/\(max(1, total))")
                    .font(.caption.weight(.medium))
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
                    .lineLimit(1)

                Spacer(minLength: 4)

                Button("Pause") {
                    CubbyTheme.triggerSelectionHaptic()
                    onPause()
                }
                .font(.caption.weight(.semibold))
                .foregroundStyle(CubbyTheme.emerald)
                .accessibilityIdentifier("cubby.photos.faceAnalysisPauseButton")
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 7)
            .background(CubbyTheme.secondaryGroupedBackground)
            .accessibilityIdentifier("cubby.photos.faceAnalysisProgressBar")

        case .pausedBySystem(let reason, _, _):
            HStack(spacing: 8) {
                Image(systemName: "battery.25percent")
                    .font(.caption)
                    .foregroundStyle(.orange)

                Text("Paused (\(reason)) —")
                    .font(.caption.weight(.medium))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)

                Button("Resume") {
                    CubbyTheme.triggerSelectionHaptic()
                    onResume()
                }
                .font(.caption.weight(.semibold))
                .foregroundStyle(CubbyTheme.emerald)
                .accessibilityIdentifier("cubby.photos.faceAnalysisResumeButton")

                Spacer(minLength: 0)
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 7)
            .background(Color.orange.opacity(0.08))
            .accessibilityIdentifier("cubby.photos.faceAnalysisSystemPausedStrip")

        case .pausedByUser(let completed, let total):
            HStack(spacing: 8) {
                Image(systemName: "pause.circle")
                    .font(.caption)
                    .foregroundStyle(.secondary)

                Text("Face matching paused (\(completed)/\(max(1, total)))")
                    .font(.caption.weight(.medium))
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
                    .lineLimit(1)

                Spacer(minLength: 4)

                Button("Resume") {
                    CubbyTheme.triggerSelectionHaptic()
                    onResume()
                }
                .font(.caption.weight(.semibold))
                .foregroundStyle(CubbyTheme.emerald)
                .accessibilityIdentifier("cubby.photos.faceAnalysisResumeButton")
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 7)
            .background(CubbyTheme.secondaryGroupedBackground)
            .accessibilityIdentifier("cubby.photos.faceAnalysisUserPausedStrip")

        case .failed(let message):
            HStack(spacing: 8) {
                Image(systemName: "exclamationmark.triangle")
                    .font(.caption)
                    .foregroundStyle(.orange)
                Text(message)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                Spacer(minLength: 4)
                Button("Retry") {
                    onResume()
                }
                .font(.caption.weight(.semibold))
                .foregroundStyle(CubbyTheme.emerald)
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 7)
            .background(CubbyTheme.secondaryGroupedBackground)

        case .idle, .completed:
            EmptyView()
        }
    }
}

// MARK: - Collapsible Inline 1-Card Review Banner

struct ActivityReviewBannerView: View {
    let reviewQueue: [MobileActivityReviewQueueItem]
    let photosById: [String: MobileClassroomPhoto]
    let isExpanded: Bool
    let onToggleExpanded: () -> Void
    let onAcceptCandidate: (MobileActivityReviewQueueItem, String) -> Void
    let onTapNotListed: (MobileActivityReviewQueueItem) -> Void
    let onDismissItem: (MobileActivityReviewQueueItem) -> Void

    var body: some View {
        if let first = reviewQueue.first {
            VStack(spacing: 0) {
                Button {
                    CubbyTheme.triggerSelectionHaptic()
                    onToggleExpanded()
                } label: {
                    HStack(spacing: 8) {
                        Image(systemName: "person.crop.circle.badge.questionmark")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(.orange)

                        Text("Review \(reviewQueue.count) face\(reviewQueue.count == 1 ? "" : "s")")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(.primary)

                        Spacer()

                        Image(systemName: isExpanded ? "chevron.up" : "chevron.down")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(.secondary)
                    }
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("cubby.photos.reviewBannerToggle")

                if isExpanded {
                    Divider()
                    HStack(alignment: .top, spacing: 12) {
                        FaceCropThumbnailView(
                            localFilePath: photosById[first.photoId]?.localFilePath,
                            faceBox: first.faceBox,
                            size: 64
                        )

                        VStack(alignment: .leading, spacing: 8) {
                            HStack {
                                Text("Who is this?")
                                    .font(.caption.weight(.semibold))
                                    .foregroundStyle(.secondary)
                                Spacer()
                                Text("1 of \(reviewQueue.count)")
                                    .font(.caption2.weight(.medium))
                                    .monospacedDigit()
                                    .foregroundStyle(.tertiary)
                            }

                            ScrollView(.horizontal, showsIndicators: false) {
                                HStack(spacing: 6) {
                                    ForEach(first.candidates.prefix(3), id: \.studentId) { candidate in
                                        Button {
                                            CubbyTheme.triggerSuccessHaptic()
                                            onAcceptCandidate(first, candidate.studentId)
                                        } label: {
                                            Text(candidate.studentShortName)
                                                .font(.caption.weight(.semibold))
                                                .padding(.horizontal, 10)
                                                .padding(.vertical, 6)
                                                .background(
                                                    Capsule().fill(CubbyTheme.emerald.opacity(0.16))
                                                )
                                                .foregroundStyle(CubbyTheme.emerald)
                                        }
                                        .buttonStyle(.plain)
                                        .accessibilityIdentifier(
                                            "cubby.photos.reviewCandidate.\(candidate.studentId)"
                                        )
                                    }
                                }
                            }

                            HStack(spacing: 12) {
                                Button {
                                    CubbyTheme.triggerSelectionHaptic()
                                    onTapNotListed(first)
                                } label: {
                                    Text("Not listed")
                                        .font(.caption.weight(.medium))
                                        .foregroundStyle(.primary)
                                }
                                .buttonStyle(.plain)
                                .accessibilityIdentifier("cubby.photos.reviewNotListedButton")

                                Button {
                                    CubbyTheme.triggerSelectionHaptic()
                                    onDismissItem(first)
                                } label: {
                                    Text("Dismiss")
                                        .font(.caption.weight(.medium))
                                        .foregroundStyle(.secondary)
                                }
                                .buttonStyle(.plain)
                                .accessibilityIdentifier("cubby.photos.reviewDismissButton")
                            }
                        }
                    }
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                }
            }
            .background(CubbyTheme.secondaryGroupedBackground)
            .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
            .overlay(
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .strokeBorder(Color.orange.opacity(0.28), lineWidth: 1)
            )
            .padding(.horizontal, 10)
            .padding(.vertical, 8)
            .accessibilityIdentifier("cubby.photos.reviewBanner")
        }
    }
}

// MARK: - Inline One-Tap `Name ✓` Chip + Subtle `×` Reject on Photo Grid Cards

struct PhotoCardFaceSuggestionOverlay: View {
    let suggestions: [MobileActivityFaceSuggestion]
    let onAccept: (MobileActivityFaceSuggestion) -> Void
    let onReject: (MobileActivityFaceSuggestion) -> Void

    var body: some View {
        if let primary = suggestions.first {
            HStack(spacing: 4) {
                HStack(spacing: 0) {
                    Button {
                        CubbyTheme.triggerSuccessHaptic()
                        onAccept(primary)
                    } label: {
                        Text("\(primary.studentShortName) ✓")
                            .font(.caption2.weight(.bold))
                            .lineLimit(1)
                            .padding(.leading, 7)
                            .padding(.trailing, 5)
                            .padding(.vertical, 4)
                            .foregroundStyle(.white)
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("cubby.photos.acceptChip.\(primary.photoId).\(primary.studentId)")

                    Rectangle()
                        .fill(Color.white.opacity(0.32))
                        .frame(width: 1, height: 12)

                    Button {
                        CubbyTheme.triggerSelectionHaptic()
                        onReject(primary)
                    } label: {
                        Image(systemName: "xmark")
                            .font(.system(size: 9, weight: .bold))
                            .padding(.horizontal, 6)
                            .padding(.vertical, 4)
                            .foregroundStyle(.white.opacity(0.9))
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Reject suggestion \(primary.studentShortName)")
                    .accessibilityIdentifier("cubby.photos.rejectChip.\(primary.photoId).\(primary.studentId)")
                }
                .background(Capsule().fill(CubbyTheme.emerald.opacity(0.94)))
                .shadow(color: .black.opacity(0.22), radius: 2, y: 1)

                if suggestions.count > 1 {
                    Text("+\(suggestions.count - 1)")
                        .font(.caption2.weight(.bold))
                        .monospacedDigit()
                        .padding(.horizontal, 5)
                        .padding(.vertical, 3)
                        .background(.ultraThinMaterial, in: Capsule())
                }
            }
            .padding(5)
        }
    }
}

// MARK: - Interactive Photo Detail Face Bounding Boxes

enum InteractiveFaceBoxItem: Identifiable, Equatable {
    case confirmedTag(MobilePhotoTag, MobileNormalizedFaceBox)
    case suggestion(MobileActivityFaceSuggestion)
    case review(MobileActivityReviewQueueItem)

    var id: String {
        switch self {
        case .confirmedTag(let tag, _):
            return "tag:\(tag.studentId)"
        case .suggestion(let s):
            return "suggestion:\(s.faceId):\(s.studentId)"
        case .review(let r):
            return "review:\(r.faceId)"
        }
    }

    var faceBox: MobileNormalizedFaceBox {
        switch self {
        case .confirmedTag(_, let box):
            return box
        case .suggestion(let s):
            return s.faceBox
        case .review(let r):
            return r.faceBox
        }
    }

    var badgeText: String {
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

    var isDashed: Bool {
        switch self {
        case .confirmedTag:
            return false
        case .suggestion, .review:
            return true
        }
    }
}

struct InteractiveFaceBoxesPhotoView: View {
    let localFilePath: String?
    let faceBoxes: [InteractiveFaceBoxItem]
    @Binding var selectedBoxId: String?

    @Environment(\.displayScale) private var displayScale
    @State private var loadedImage: CGImage?

    var body: some View {
        GeometryReader { proxy in
            ZStack {
                Color.black.opacity(0.05)

                if let loadedImage {
                    let imageRect = Self.aspectFitRect(
                        imageSize: CGSize(width: loadedImage.width, height: loadedImage.height),
                        containerSize: proxy.size
                    )

                    Image(decorative: loadedImage, scale: max(1, displayScale))
                        .resizable()
                        .aspectRatio(contentMode: .fit)
                        .frame(width: imageRect.width, height: imageRect.height)
                        .position(x: imageRect.midX, y: imageRect.midY)

                    ForEach(faceBoxes) { item in
                        let isSelected = selectedBoxId == item.id
                        let rect = CGRect(
                            x: imageRect.minX + CGFloat(item.faceBox.x) * imageRect.width,
                            y: imageRect.minY + CGFloat(item.faceBox.y) * imageRect.height,
                            width: max(22, CGFloat(item.faceBox.w) * imageRect.width),
                            height: max(22, CGFloat(item.faceBox.h) * imageRect.height)
                        )
                        Button {
                            CubbyTheme.triggerSelectionHaptic()
                            selectedBoxId = isSelected ? nil : item.id
                        } label: {
                            ZStack(alignment: .bottomLeading) {
                                RoundedRectangle(cornerRadius: 6, style: .continuous)
                                    .stroke(
                                        item.accentColor,
                                        style: StrokeStyle(
                                            lineWidth: isSelected ? 3 : 2,
                                            dash: item.isDashed ? [5, 3] : []
                                        )
                                    )
                                    .background(
                                        RoundedRectangle(cornerRadius: 6, style: .continuous)
                                            .fill(item.accentColor.opacity(isSelected ? 0.18 : 0.05))
                                    )

                                Text(item.badgeText)
                                    .font(.caption2.weight(.bold))
                                    .lineLimit(1)
                                    .padding(.horizontal, 6)
                                    .padding(.vertical, 2)
                                    .background(Capsule().fill(item.accentColor))
                                    .foregroundStyle(.white)
                                    .offset(y: 12)
                            }
                            .frame(width: rect.width, height: rect.height)
                        }
                        .buttonStyle(.plain)
                        .position(x: rect.midX, y: rect.midY)
                        .accessibilityIdentifier("cubby.photos.detailFaceBox.\(item.id)")
                    }
                } else {
                    Image(systemName: "photo")
                        .font(.largeTitle)
                        .foregroundStyle(.secondary.opacity(0.6))
                }
            }
        }
        .frame(maxWidth: .infinity)
        .frame(minHeight: 240, maxHeight: 380)
        .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
        .task(id: localFilePath) {
            guard let path = localFilePath, !path.isEmpty else {
                loadedImage = nil
                return
            }
            let decoded = await ClassroomPhotoImageCache.shared.image(
                forPath: path,
                maxPixelSize: 1200
            )
            guard !Task.isCancelled else { return }
            loadedImage = decoded
        }
    }

    static func aspectFitRect(imageSize: CGSize, containerSize: CGSize) -> CGRect {
        guard imageSize.width > 0, imageSize.height > 0,
              containerSize.width > 0, containerSize.height > 0
        else {
            return CGRect(origin: .zero, size: containerSize)
        }
        let scale = min(containerSize.width / imageSize.width, containerSize.height / imageSize.height)
        let width = imageSize.width * scale
        let height = imageSize.height * scale
        let x = (containerSize.width - width) * 0.5
        let y = (containerSize.height - height) * 0.5
        return CGRect(x: x, y: y, width: width, height: height)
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
                                    size: 30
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
