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

    init(renderer: any ThumbnailRendererPort, cache: ThumbnailCache) {
        self.renderer = renderer
        self.cache = cache
    }

    func invalidate(paths: [String]) async {
        for path in paths where !path.isEmpty {
            await cache.invalidate(path: path)
        }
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

    private func load(_ request: ThumbnailRequest) async throws -> CGImage? {
        // A sync can replace or remove the file during an OS render or disk read.
        // Retry a changed version once, then leave a continuously changing file uncached.
        for _ in 0..<2 {
            let source = try await cache.source(for: request)
            let image: CGImage?
            switch await cache.lookup(source.key) {
            case .content(let cached): image = cached
            case .unavailable: image = nil
            case nil:
                try Task.checkCancellation()
                image = try await renderer.renderWithOfficeFallback(url: source.url, pixelSize: request.pixelSize)
                guard try await cache.source(for: request).key == source.key else { continue }
                try? await cache.store(image, for: source.key)
            }
            if try await cache.source(for: request).key == source.key { return image }
        }
        return nil
    }
}
