import CubbyClient
import SwiftUI
import UniformTypeIdentifiers

extension MobileAssetSummary {
    var thumbnailPath: String? {
        isMissing || kind == .audio ? nil : localFilePath
    }
}

@Observable
final class ThumbnailPresentation {
    private(set) var image: CGImage?
    private(set) var completed: ThumbnailRequest?
    private var generation = 0

    func load(_ request: ThumbnailRequest, nearViewport: Bool, service: ThumbnailService) async {
        generation &+= 1
        let current = generation
        // Keep the same file on screen while its source is revalidated.
        if completed != request {
            image = nil
            completed = nil
        }
        guard nearViewport, !Task.isCancelled else { return }
        let rendered = try? await service.thumbnail(for: request)
        guard generation == current, !Task.isCancelled else { return }
        image = rendered
        completed = request
    }
}

private extension EnvironmentValues {
    @Entry var thumbnailBounds: CGRect = .zero
}

// List hosts rows separately on iOS. Named coordinate spaces can be unavailable
// inside those hosts, so compare both frames in global coordinates.
private struct ThumbnailViewport: ViewModifier {
    @State private var bounds = CGRect.zero

    func body(content: Content) -> some View {
        content
            .environment(\.thumbnailBounds, bounds)
            .onGeometryChange(for: CGRect.self) { proxy in
                let frame = proxy.frame(in: .global)
                let insets = proxy.safeAreaInsets
                return CGRect(x: frame.minX, y: frame.minY + insets.top, width: frame.width,
                              height: max(0, frame.height - insets.top - insets.bottom))
            } action: { bounds = $0 }
    }
}

extension View {
    func thumbnailViewport() -> some View { modifier(ThumbnailViewport()) }
}

struct FileThumbnail: View {
    @Environment(\.thumbnailBounds) private var bounds

    let environment: CubbyAppEnvironment
    let path: String
    let symbol: String
    let size: CGSize
    var alwaysFit = false

    @Environment(\.displayScale) private var scale
    @State private var nearViewport = false
    @State private var row = ThumbnailPresentation()

    nonisolated static func isNearViewport(frame: CGRect, viewport: CGRect) -> Bool {
        guard !viewport.isEmpty, !frame.isEmpty else { return false }
        // Preload two thumbnail heights on either side, capped for large detail previews.
        let margin = min(frame.height * 2, 200)
        return !frame.intersection(viewport.insetBy(dx: 0, dy: -margin)).isEmpty
    }

    private struct Load: Equatable {
        let request: ThumbnailRequest?
        let revision: UInt64?
    }

    var body: some View {
        let request = environment.client.map {
            ThumbnailRequest(
                path: path, vaultURL: $0.vaultURL,
                pixelSize: CGSize(width: ceil(size.width * scale), height: ceil(size.height * scale))
            )
        }
        let load = Load(
            request: nearViewport ? request : nil,
            revision: nearViewport ? environment.libraryStore?.previewRevision : nil
        )
        let shape = RoundedRectangle(cornerRadius: 6)
        let ext = (path as NSString).pathExtension
        let finished = request != nil && request == row.completed
        ZStack {
            Color.secondary.opacity(0.09)
            if finished, let image = row.image {
                Image(decorative: image, scale: scale)
                    .resizable()
                    .aspectRatio(contentMode: contentMode(image, ext: ext))
                    .frame(width: size.width, height: size.height)
            } else {
                VStack(spacing: 3) {
                    Image(systemName: symbol)
                        .font(.title3)
                        .foregroundStyle(CubbyTheme.emerald)
                    if finished {
                        Text(ext.isEmpty ? "FILE" : ext.uppercased())
                            .font(.caption2.bold())
                            .lineLimit(1)
                            .minimumScaleFactor(0.6)
                            .padding(.horizontal, 4)
                            .background(.quaternary, in: Capsule())
                    }
                }
            }
        }
        .frame(width: size.width, height: size.height)
        .clipShape(shape)
        .overlay(shape.strokeBorder(.secondary.opacity(0.35), lineWidth: 0.75))
        .contentShape(Rectangle())
        .accessibilityHidden(true)
        .onGeometryChange(for: Bool.self) { [bounds] proxy in
            Self.isNearViewport(frame: proxy.frame(in: .global), viewport: bounds)
        } action: { nearViewport = $0 }
        .task(id: load) {
            guard let request else { return }
            await row.load(request, nearViewport: load.request != nil, service: environment.thumbnailService)
        }
    }

    private func contentMode(_ image: CGImage, ext: String) -> ContentMode {
        guard !alwaysFit, UTType(filenameExtension: ext)?.conforms(to: .image) == true else { return .fit }
        let ratio = CGFloat(image.width) / CGFloat(image.height) * size.height / size.width
        return (0.92...1.08).contains(ratio) ? .fill : .fit
    }
}
