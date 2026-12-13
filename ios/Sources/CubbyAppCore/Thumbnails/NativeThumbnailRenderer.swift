import Foundation
import QuickLookThumbnailing

public nonisolated protocol ThumbnailRendererPort: Sendable {
    /// Return nil if no content is available, including generic icons.
    func render(url: URL, pixelSize: CGSize) async throws -> CGImage?
}

public nonisolated struct NativeThumbnailRenderer: ThumbnailRendererPort {
    public init() {}

    public func render(url: URL, pixelSize: CGSize) async throws -> CGImage? {
        try await Generation().generate(url: url, size: pixelSize)
    }

    // Keep each non-Sendable Quick Look request and its cancellation on one executor.
    private actor Generation {
        private var request: QLThumbnailGenerator.Request?

        func generate(url: URL, size: CGSize) async throws -> CGImage? {
            try Task.checkCancellation()
            let request = QLThumbnailGenerator.Request(
                fileAt: url, size: size, scale: 1, representationTypes: .thumbnail
            )
            self.request = request
            let result = await withTaskCancellationHandler {
                try? await QLThumbnailGenerator.shared.generateBestRepresentation(for: request)
            } onCancel: {
                Task { await self.cancel() }
            }
            try Task.checkCancellation()
            return result?.type == .thumbnail ? result?.cgImage : nil
        }

        private func cancel() {
            if let request { QLThumbnailGenerator.shared.cancel(request) }
        }
    }
}
