import Dispatch
import Foundation

/// Runs synchronous blocking I/O or FFI helpers on a dedicated GCD queue bridged via
/// `withCheckedThrowingContinuation`, keeping `MainActor` and Swift's cooperative thread pool
/// completely free of blocking calls.
public enum CubbyBlockingExecutor: Sendable {
    private static let ioQueue = DispatchQueue(
        label: "com.cubby.lessonvault.blocking-io",
        qos: .userInitiated,
        attributes: .concurrent
    )

    public static func run<T: Sendable>(
        _ operation: @escaping @Sendable () throws -> T
    ) async throws -> T {
        try await withCheckedThrowingContinuation { continuation in
            ioQueue.async {
                do {
                    continuation.resume(returning: try operation())
                } catch {
                    continuation.resume(throwing: error)
                }
            }
        }
    }
}
