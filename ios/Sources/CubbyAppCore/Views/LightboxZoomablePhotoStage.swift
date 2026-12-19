import CoreGraphics
import CubbyClient
import Foundation
import SwiftUI

// MARK: - Zoomable Photo Stage with Pixel-Locked Enlarged-Target Face Boxes

struct LightboxZoomablePhotoStage: View {
    let localFilePath: String?
    let faceBoxes: [InteractiveFaceBoxItem]
    let selectedBoxId: String?
    let isFocusedOnFace: Bool
    let onSelectBox: (String) -> Void
    let onTapEmptySpace: () -> Void
    let onZoomStateChanged: (Bool) -> Void

    @Environment(\.displayScale) private var displayScale
    @State private var loadedImage: CGImage?
    @State private var scale: CGFloat = 1.0
    @State private var lastScale: CGFloat = 1.0
    @State private var offset: CGSize = .zero
    @State private var lastOffset: CGSize = .zero
    @State private var containerSize: CGSize = .zero

    private var selectedFaceBox: InteractiveFaceBoxItem? {
        guard let selectedBoxId else { return nil }
        return faceBoxes.first(where: { $0.id == selectedBoxId })
    }

    var body: some View {
        GeometryReader { proxy in
            let size = proxy.size

            ZStack {
                Color.black
                    .contentShape(Rectangle())
                    .onTapGesture(count: 2) {
                        toggleDoubleTapZoom(containerSize: size)
                    }
                    .onTapGesture(count: 1) {
                        onTapEmptySpace()
                    }

                if let loadedImage {
                    let imageRect = LightboxZoomMath.aspectFitRect(
                        imageSize: CGSize(width: loadedImage.width, height: loadedImage.height),
                        containerSize: size
                    )

                    ZStack {
                        Image(decorative: loadedImage, scale: max(1, displayScale))
                            .resizable()
                            .aspectRatio(contentMode: .fit)
                            .frame(width: imageRect.width, height: imageRect.height)
                            .position(x: imageRect.midX, y: imageRect.midY)
                            .contentShape(Rectangle())
                            .onTapGesture(count: 2) {
                                toggleDoubleTapZoom(containerSize: size)
                            }
                            .onTapGesture(count: 1) {
                                onTapEmptySpace()
                            }

                        ForEach(faceBoxes) { item in
                            faceBoxOverlay(item: item, imageRect: imageRect)
                        }
                    }
                    .frame(width: size.width, height: size.height)
                    .scaleEffect(scale)
                    .offset(offset)
                    .gesture(magnifyGesture(imageRect: imageRect, containerSize: size))
                    .gesture(panGesture(imageRect: imageRect, containerSize: size), isEnabled: scale > 1.01)
                } else {
                    ProgressView()
                        .tint(.white.opacity(0.7))
                }
            }
            .clipped()
            .onAppear {
                containerSize = size
                applyFocusStateIfNeeded(containerSize: size)
            }
            .onChange(of: size) { _, newSize in
                containerSize = newSize
                applyFocusStateIfNeeded(containerSize: newSize)
            }
            .onChange(of: isFocusedOnFace) { _, _ in
                applyFocusStateIfNeeded(containerSize: size)
            }
            .onChange(of: selectedBoxId) { _, _ in
                if isFocusedOnFace {
                    applyFocusStateIfNeeded(containerSize: size)
                }
            }
        }
        .task(id: localFilePath) {
            scale = 1.0
            lastScale = 1.0
            offset = .zero
            lastOffset = .zero
            onZoomStateChanged(false)

            guard let path = localFilePath, !path.isEmpty else {
                loadedImage = nil
                return
            }
            let decoded = await ClassroomPhotoImageCache.shared.image(
                forPath: path,
                maxPixelSize: 2048
            )
            guard !Task.isCancelled else { return }
            loadedImage = decoded
            if isFocusedOnFace {
                applyFocusStateIfNeeded(containerSize: containerSize)
            }
        }
    }

    @ViewBuilder
    private func faceBoxOverlay(item: InteractiveFaceBoxItem, imageRect: CGRect) -> some View {
        let isSelected = (selectedBoxId == item.id)
        let visualWidth = max(24, CGFloat(item.faceBox.w) * imageRect.width)
        let visualHeight = max(24, CGFloat(item.faceBox.h) * imageRect.height)
        let centerX = imageRect.minX + (CGFloat(item.faceBox.x) + CGFloat(item.faceBox.w) * 0.5) * imageRect.width
        let centerY = imageRect.minY + (CGFloat(item.faceBox.y) + CGFloat(item.faceBox.h) * 0.5) * imageRect.height

        // Keep label legible even when zoomed in without blowing up to giant text.
        let inverseScale = 1.0 / max(1.0, min(scale, 2.5))

        Button {
            onSelectBox(item.id)
        } label: {
            ZStack {
                ZStack(alignment: .bottomLeading) {
                    RoundedRectangle(cornerRadius: 7, style: .continuous)
                        .stroke(
                            item.accentColor,
                            style: StrokeStyle(
                                lineWidth: (isSelected ? 3.0 : 2.0) * inverseScale,
                                dash: item.isDashed ? [6 * inverseScale, 3 * inverseScale] : []
                            )
                        )
                        .background(
                            RoundedRectangle(cornerRadius: 7, style: .continuous)
                                .fill(item.accentColor.opacity(isSelected ? 0.20 : 0.05))
                        )
                        .overlay {
                            if isSelected {
                                RoundedRectangle(cornerRadius: 7, style: .continuous)
                                    .stroke(.white.opacity(0.9), lineWidth: 1.2 * inverseScale)
                                    .padding(-2 * inverseScale)
                            }
                        }

                    Text(item.badgeText)
                        .font(.caption2.weight(.bold))
                        .lineLimit(1)
                        .padding(.horizontal, 7)
                        .padding(.vertical, 3)
                        .background(Capsule().fill(item.accentColor))
                        .foregroundStyle(.white)
                        .shadow(color: .black.opacity(0.45), radius: 2, y: 1)
                        .scaleEffect(inverseScale, anchor: .topLeading)
                        .offset(y: 16 * inverseScale)
                }
                .frame(width: visualWidth, height: visualHeight)
            }
            // Enforce ≥44×44pt touch target regardless of how small the face box is visually.
            .frame(minWidth: max(44, visualWidth), minHeight: max(44, visualHeight))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .position(x: centerX, y: centerY)
        .accessibilityIdentifier("cubby.photos.detailFaceBox.\(item.id)")
    }

    private func magnifyGesture(imageRect: CGRect, containerSize: CGSize) -> some Gesture {
        MagnifyGesture()
            .onChanged { value in
                let proposed = lastScale * value.magnification
                scale = min(LightboxZoomMath.maxScale, max(LightboxZoomMath.minScale, proposed))
                offset = LightboxZoomMath.clampedOffset(
                    offset,
                    scale: scale,
                    fittedSize: imageRect.size,
                    containerSize: containerSize
                )
                onZoomStateChanged(scale > 1.01)
            }
            .onEnded { _ in
                if scale < 1.06 {
                    withAnimation(.spring(response: 0.25, dampingFraction: 0.85)) {
                        scale = 1.0
                        lastScale = 1.0
                        offset = .zero
                        lastOffset = .zero
                    }
                    onZoomStateChanged(false)
                } else {
                    lastScale = scale
                    offset = LightboxZoomMath.clampedOffset(
                        offset,
                        scale: scale,
                        fittedSize: imageRect.size,
                        containerSize: containerSize
                    )
                    lastOffset = offset
                    onZoomStateChanged(true)
                }
            }
    }

    private func panGesture(imageRect: CGRect, containerSize: CGSize) -> some Gesture {
        DragGesture(minimumDistance: 4)
            .onChanged { value in
                let proposed = CGSize(
                    width: lastOffset.width + value.translation.width,
                    height: lastOffset.height + value.translation.height
                )
                offset = LightboxZoomMath.clampedOffset(
                    proposed,
                    scale: scale,
                    fittedSize: imageRect.size,
                    containerSize: containerSize
                )
            }
            .onEnded { _ in
                lastOffset = offset
            }
    }

    private func toggleDoubleTapZoom(containerSize: CGSize) {
        withAnimation(.spring(response: 0.28, dampingFraction: 0.85)) {
            if scale > 1.05 {
                scale = 1.0
                lastScale = 1.0
                offset = .zero
                lastOffset = .zero
                onZoomStateChanged(false)
            } else {
                scale = LightboxZoomMath.doubleTapScale
                lastScale = scale
                offset = .zero
                lastOffset = .zero
                onZoomStateChanged(true)
            }
        }
    }

    private func applyFocusStateIfNeeded(containerSize: CGSize) {
        guard containerSize.width > 0, containerSize.height > 0 else { return }
        if isFocusedOnFace, let loadedImage, let selectedFaceBox {
            let fitted = LightboxZoomMath.aspectFitRect(
                imageSize: CGSize(width: loadedImage.width, height: loadedImage.height),
                containerSize: containerSize
            )
            let transform = LightboxZoomMath.focusTransform(
                for: selectedFaceBox.faceBox,
                fittedRect: fitted,
                containerSize: containerSize
            )
            withAnimation(.spring(response: 0.30, dampingFraction: 0.86)) {
                scale = transform.scale
                lastScale = transform.scale
                offset = transform.offset
                lastOffset = transform.offset
            }
            onZoomStateChanged(true)
        } else if !isFocusedOnFace && scale > 1.01 {
            withAnimation(.spring(response: 0.28, dampingFraction: 0.86)) {
                scale = 1.0
                lastScale = 1.0
                offset = .zero
                lastOffset = .zero
            }
            onZoomStateChanged(false)
        }
    }
}
