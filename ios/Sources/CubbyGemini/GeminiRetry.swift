import CubbyClient
import Foundation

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
        status: (String?) -> Void,
        previousAttempts: Int = 0,
        schedule: (Int, Date) async throws -> Void = { _, _ in },
        operation: @MainActor () async throws -> T
    ) async throws -> T {
        defer { status(nil) }
        for (index, delay) in [2, 5, 10, 20, 40, 0].enumerated().dropFirst(min(previousAttempts, 5)) {
            try Task.checkCancellation()
            do { return try await operation() }
            catch {
                let hint = error as? Delay
                let cause: any Error = hint?.error ?? error
                guard delay > 0, transient(cause) else { throw cause }
                let seconds = max(Double(delay) * Double.random(in: 0.85...1.15), hint?.until.timeIntervalSinceNow ?? 0)
                try await schedule(index + 1, Date().addingTimeInterval(seconds))
                guard seconds <= 300 else { throw cause }
                status("Reconnecting in \(Int(seconds.rounded(.up))) seconds…")
                try await Task.sleep(for: .seconds(seconds))
                status(nil)
            }
        }
        throw CancellationError()
    }
}
