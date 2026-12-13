import SwiftUI
import UniformTypeIdentifiers

@Observable
final class ThumbnailPresentation {
    private(set) var image: CGImage?
    private(set) var completed: ThumbnailRequest?
    private var generation = 0

    func load(_ request: ThumbnailRequest, visible: Bool, service: ThumbnailService) async {
        generation &+= 1
        let current = generation
        image = nil
        completed = nil
        guard visible, !Task.isCancelled else { return }
        let rendered = try? await service.thumbnail(for: request)
        guard generation == current, !Task.isCancelled else { return }
        image = rendered
        completed = request
    }
}

/// Place the viewport coordinate space on the containing List or ScrollView.
/// A List can prepare cells ahead of time, including a tall cell with many group members.
struct FileThumbnail: View {
    nonisolated static let viewport = "cubby.thumbnail.viewport"

    let environment: CubbyAppEnvironment
    let path: String
    let symbol: String
    let size: CGSize
    var alwaysFit = false

    @Environment(\.displayScale) private var scale
    @State private var visible = false
    @State private var row = ThumbnailPresentation()

    nonisolated static func isVisible(frame: CGRect, viewport: CGRect) -> Bool {
        !frame.intersection(viewport).isEmpty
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
            request: visible ? request : nil,
            revision: visible ? environment.libraryStore?.previewRevision : nil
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
        .onGeometryChange(for: Bool.self) { proxy in
            guard let bounds = proxy.bounds(of: .named(Self.viewport)) ?? proxy.bounds(of: .scrollView)
            else { return false }
            return Self.isVisible(frame: CGRect(origin: .zero, size: proxy.size), viewport: bounds)
        } action: { visible = $0 }
        .task(id: load) {
            guard let request else { return }
            // A brief scroll past a cell should never reach file validation.
            if load.request != nil {
                do { try await Task.sleep(for: .milliseconds(75)) } catch { return }
            }
            await row.load(request, visible: load.request != nil, service: environment.thumbnailService)
        }
    }

    private func contentMode(_ image: CGImage, ext: String) -> ContentMode {
        guard !alwaysFit, UTType(filenameExtension: ext)?.conforms(to: .image) == true else { return .fit }
        let ratio = CGFloat(image.width) / CGFloat(image.height) * size.height / size.width
        return (0.92...1.08).contains(ratio) ? .fill : .fit
    }
}
