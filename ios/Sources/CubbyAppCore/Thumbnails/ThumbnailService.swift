import CoreGraphics
import Foundation

nonisolated struct ThumbnailRequest: Hashable, Sendable {
    let path: String
    let vaultURL: URL
    let pixelSize: CGSize
}

actor ThumbnailService {
    private let renderer: any ThumbnailRendererPort
    private let cache: ThumbnailCache
    private struct Job {
        let id = UUID()
        var consumers: [UUID: CheckedContinuation<CGImage?, Error>] = [:]
        var task: Task<Void, Never>?
    }
    private var jobs: [ThumbnailRequest: Job] = [:]
    private var pending: [ThumbnailRequest] = []
    private var active = 0

    init(renderer: any ThumbnailRendererPort, cache: ThumbnailCache = .shared) {
        self.renderer = renderer
        self.cache = cache
    }

    func thumbnail(for request: ThumbnailRequest) async throws -> CGImage? {
        let consumer = UUID()
        let image = try await withTaskCancellationHandler {
            try Task.checkCancellation()
            return try await withCheckedThrowingContinuation { continuation in
                if jobs[request] == nil { pending.append(request) }
                jobs[request, default: Job()].consumers[consumer] = continuation
                startPending()
            }
        } onCancel: {
            Task { await self.cancel(consumer, for: request) }
        }
        try Task.checkCancellation()
        return image
    }

    private func cancel(_ consumer: UUID, for request: ThumbnailRequest) {
        guard let continuation = jobs[request]?.consumers.removeValue(forKey: consumer) else { return }
        continuation.resume(throwing: CancellationError())
        guard jobs[request]?.consumers.isEmpty == true else { return }
        pending.removeAll { $0 == request }
        jobs.removeValue(forKey: request)?.task?.cancel()
    }

    private func startPending() {
        while active < 2, !pending.isEmpty {
            let request = pending.removeFirst()
            guard let id = jobs[request]?.id else { continue }
            active += 1
            jobs[request]?.task = Task {
                let result: Result<CGImage?, Error>
                do {
                    result = .success(try await load(request))
                } catch {
                    result = .failure(error)
                }
                active -= 1
                // The same file may already have new subscribers after cancellation.
                if jobs[request]?.id == id, let job = jobs.removeValue(forKey: request) {
                    for consumer in job.consumers.values { consumer.resume(with: result) }
                }
                startPending()
            }
        }
    }

    @concurrent
    private func load(_ request: ThumbnailRequest) async throws -> CGImage? {
        try Task.checkCancellation()
        let url = try QuickLookPreviewService.validateAndResolveFileURL(
            localFilePath: request.path, vaultURL: request.vaultURL
        )
        try Task.checkCancellation()
        let key = try ThumbnailCache.key(for: url, pixelSize: request.pixelSize)
        switch await cache.lookup(key) {
        case .content(let image): return image
        case .unavailable: return nil
        case nil: break
        }
        try Task.checkCancellation()
        let image = try await renderer.renderWithOfficeFallback(url: url, pixelSize: request.pixelSize)
        try Task.checkCancellation()
        try? await cache.store(image, for: key)
        return image
    }
}
