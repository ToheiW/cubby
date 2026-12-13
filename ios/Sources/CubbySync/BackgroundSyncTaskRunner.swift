import CubbyClient
import Foundation
import os
#if canImport(UIKit)
import UIKit
#endif

/// Thin OS port wrapping `UIApplication.beginBackgroundTask(withName:expirationHandler:)` so
/// active sync and initial bootstrap transfers survive brief iOS backgrounding and cancel Rust's
/// `CubbySyncCancellation` cleanly if iOS expires background execution time (`ADR-0016`).
public protocol BackgroundSyncTaskRunner: Sendable {
    @MainActor
    func runWithBackgroundExpiration<T: Sendable>(
        name: String,
        cancellation: CubbySyncCancellation,
        operation: @MainActor () async throws -> T
    ) async throws -> T
}

/// Live iOS background task runner (`UIApplication.shared.beginBackgroundTask`).
///
/// Ends the background task **synchronously** inside `expirationHandler` (preventing RunningBoard
/// `0x8BADF00D` watchdog kills) and handles early expiration before `beginBackgroundTask` returns.
public struct UIKitBackgroundSyncTaskRunner: BackgroundSyncTaskRunner {
    public init() {}

    #if canImport(UIKit)
    private struct BackgroundTaskState: Sendable {
        var identifier: UIBackgroundTaskIdentifier = .invalid
        var expiredBeforeAssignment = false
    }
    #endif

    @MainActor
    public func runWithBackgroundExpiration<T: Sendable>(
        name: String,
        cancellation: CubbySyncCancellation,
        operation: @MainActor () async throws -> T
    ) async throws -> T {
        #if canImport(UIKit)
        let application = UIApplication.shared
        let stateLock = OSAllocatedUnfairLock(initialState: BackgroundTaskState())

        let endSynchronously: @Sendable (UIBackgroundTaskIdentifier) -> Void = { identifier in
            guard identifier != .invalid else { return }
            if Thread.isMainThread {
                MainActor.assumeIsolated {
                    UIApplication.shared.endBackgroundTask(identifier)
                }
            } else {
                DispatchQueue.main.sync {
                    MainActor.assumeIsolated {
                        UIApplication.shared.endBackgroundTask(identifier)
                    }
                }
            }
        }

        let taskId = application.beginBackgroundTask(withName: name) {
            CubbyLog.sync.warning(
                "iOS background task expired name=\(name, privacy: .public); cancelling active sync"
            )
            cancellation.cancel()
            let idToEnd = stateLock.withLock { state -> UIBackgroundTaskIdentifier in
                if state.identifier == .invalid {
                    state.expiredBeforeAssignment = true
                    return .invalid
                }
                let existing = state.identifier
                state.identifier = .invalid
                return existing
            }
            endSynchronously(idToEnd)
        }

        let expiredEarly = stateLock.withLock { state -> Bool in
            if state.expiredBeforeAssignment {
                return true
            }
            state.identifier = taskId
            return false
        }

        if expiredEarly {
            cancellation.cancel()
            endSynchronously(taskId)
        }

        defer {
            let idToEnd = stateLock.withLock { state -> UIBackgroundTaskIdentifier in
                let existing = state.identifier
                state.identifier = .invalid
                return existing
            }
            endSynchronously(idToEnd)
        }

        return try await operation()
        #else
        return try await operation()
        #endif
    }
}
