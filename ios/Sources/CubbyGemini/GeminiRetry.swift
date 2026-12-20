import CubbyClient
import Foundation

/// Explicit retry, transient-pause, and background PDF polling policy for Planning Chat turns.
///
/// Production uses `.live`; tests inject deterministic zero-sleep policies (or `.immediate` when
/// exercising immediate offline-draft rollback UX) without checking concrete transport types.
public nonisolated struct GeminiRetryPolicy: Sendable {
    public let retryDelays: [TimeInterval]
    public let jitterRange: ClosedRange<Double>
    public let maxRetryAfterSeconds: TimeInterval
    public let pausesOnTransientFailure: Bool
    public let maxBackgroundPDFPolls: Int
    public let pollInterval: @Sendable (Int) -> Duration
    public let sleep: @Sendable (Duration) async throws -> Void
    public let now: @Sendable () -> Date

    public init(
        retryDelays: [TimeInterval],
        jitterRange: ClosedRange<Double> = 0.85...1.15,
        maxRetryAfterSeconds: TimeInterval = 300,
        pausesOnTransientFailure: Bool = true,
        maxBackgroundPDFPolls: Int = 180,
        pollInterval: @escaping @Sendable (Int) -> Duration = { poll in
            .seconds(poll < 3 ? 5 : 10)
        },
        sleep: @escaping @Sendable (Duration) async throws -> Void = { duration in
            try await Task.sleep(for: duration)
        },
        now: @escaping @Sendable () -> Date = { Date() }
    ) {
        self.retryDelays = retryDelays
        self.jitterRange = jitterRange
        self.maxRetryAfterSeconds = maxRetryAfterSeconds
        self.pausesOnTransientFailure = pausesOnTransientFailure
        self.maxBackgroundPDFPolls = max(1, maxBackgroundPDFPolls)
        self.pollInterval = pollInterval
        self.sleep = sleep
        self.now = now
    }

    /// Production policy: exponential backoff (2, 5, 10, 20, 40s with jitter), checkpointed pause
    /// on transient exhaustion, and 5s/10s background PDF polling.
    public static let live = GeminiRetryPolicy(
        retryDelays: [2, 5, 10, 20, 40],
        jitterRange: 0.85...1.15,
        maxRetryAfterSeconds: 300,
        pausesOnTransientFailure: true,
        maxBackgroundPDFPolls: 180
    )

    /// No automatic retries and no checkpointed transient pause (surfaces offline/transient
    /// errors immediately while preserving drafts or mid-turn retry state).
    public static let immediate = GeminiRetryPolicy(
        retryDelays: [],
        jitterRange: 1.0...1.0,
        maxRetryAfterSeconds: 300,
        pausesOnTransientFailure: false,
        maxBackgroundPDFPolls: 180,
        pollInterval: { _ in .zero },
        sleep: { _ in try Task.checkCancellation() }
    )
}

nonisolated enum GeminiRetry {
    struct Delay: Error {
        let error: GeminiTransportError
        let until: Date
    }

    static func httpError(_ response: HTTPURLResponse, body: String) -> any Error {
        let error = URLSessionGeminiTransport.mapHTTPError(statusCode: response.statusCode, body: body)
        guard transient(error), let value = response.value(forHTTPHeaderField: "Retry-After") else { return error }
        if let seconds = Double(value), seconds.isFinite, seconds >= 0 {
            return Delay(error: error, until: Date().addingTimeInterval(seconds))
        }
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.dateFormat = "EEE, dd MMM yyyy HH:mm:ss z"
        guard let date = formatter.date(from: value) else { return error }
        return Delay(error: error, until: date)
    }

    static func transient(_ error: Error) -> Bool {
        if let url = error as? URLError { return transient(URLSessionGeminiTransport.mapURLError(url)) }
        switch error as? GeminiTransportError {
        case .offline, .rateLimited: return true
        case .httpStatus(let code, _): return [408, 500, 502, 503, 504].contains(code)
        default: return false
        }
    }

    @MainActor static func run<T>(
        policy: GeminiRetryPolicy = .live,
        status: (String?) -> Void,
        previousAttempts: Int = 0,
        schedule: (Int, Date) async throws -> Void = { _, _ in },
        operation: @MainActor () async throws -> T
    ) async throws -> T {
        defer { status(nil) }
        let delays = policy.retryDelays + [0]
        let startIndex = min(max(0, previousAttempts), policy.retryDelays.count)
        for (index, delay) in delays.enumerated().dropFirst(startIndex) {
            try Task.checkCancellation()
            do {
                return try await operation()
            } catch {
                let hint = error as? Delay
                let cause: any Error = hint?.error ?? error
                guard delay > 0, transient(cause) else { throw cause }
                let currentTime = policy.now()
                let jitter = policy.jitterRange.lowerBound == policy.jitterRange.upperBound
                    ? policy.jitterRange.lowerBound
                    : Double.random(in: policy.jitterRange)
                let hintedSeconds = hint.map { $0.until.timeIntervalSince(currentTime) } ?? 0
                let seconds = max(delay * jitter, hintedSeconds)
                try await schedule(index + 1, currentTime.addingTimeInterval(seconds))
                guard seconds <= policy.maxRetryAfterSeconds else { throw cause }
                status("Reconnecting in \(Int(seconds.rounded(.up))) seconds…")
                try await policy.sleep(.seconds(seconds))
                status(nil)
            }
        }
        throw CancellationError()
    }
}
