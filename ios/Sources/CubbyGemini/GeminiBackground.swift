#if os(iOS)
import BackgroundTasks
import UIKit
import UserNotifications
#endif
import Foundation

@MainActor
protocol GeminiContinuedTaskHandle: AnyObject {
    func updateProgress(completed: Int64, total: Int64, subtitle: String)
    func setExpirationHandler(_ handler: @escaping @MainActor () -> Void)
    func complete(success: Bool)
}

@MainActor
protocol GeminiBackgroundDriver: AnyObject {
    var isApplicationActive: Bool { get }
    func submitContinuedTask(
        identifier: String,
        title: String,
        subtitle: String,
        onLaunch: @escaping @MainActor (any GeminiContinuedTaskHandle) -> Void
    ) -> Bool
    func cancelContinuedTask(identifier: String)
    func beginFallbackTask(name: String, onExpire: @escaping @MainActor () -> Void) -> (() -> Void)?
}

#if os(iOS)
@available(iOS 26, *)
@MainActor
private final class LiveContinuedTaskHandle: GeminiContinuedTaskHandle {
    private let task: BGContinuedProcessingTask

    init(task: BGContinuedProcessingTask) {
        self.task = task
    }

    func updateProgress(completed: Int64, total: Int64, subtitle: String) {
        task.progress.totalUnitCount = total
        task.progress.completedUnitCount = completed
        task.updateTitle("Cubby", subtitle: subtitle)
    }

    func setExpirationHandler(_ handler: @escaping @MainActor () -> Void) {
        task.expirationHandler = {
            Task { @MainActor in
                handler()
            }
        }
    }

    func complete(success: Bool) {
        if success {
            task.progress.completedUnitCount = task.progress.totalUnitCount
        }
        task.setTaskCompleted(success: success)
    }
}
#endif

@MainActor
private final class LiveGeminiBackgroundDriver: GeminiBackgroundDriver {
    var isApplicationActive: Bool {
        #if os(iOS)
        UIApplication.shared.applicationState == .active
        #else
        false
        #endif
    }

    func submitContinuedTask(
        identifier: String,
        title: String,
        subtitle: String,
        onLaunch: @escaping @MainActor (any GeminiContinuedTaskHandle) -> Void
    ) -> Bool {
        #if os(iOS)
        guard #available(iOS 26, *) else { return false }
        let scheduler = BGTaskScheduler.shared
        guard scheduler.register(forTaskWithIdentifier: identifier, using: .main, launchHandler: { task in
            MainActor.assumeIsolated {
                guard let work = task as? BGContinuedProcessingTask else {
                    task.setTaskCompleted(success: false)
                    return
                }
                onLaunch(LiveContinuedTaskHandle(task: work))
            }
        }) else {
            return false
        }
        let request = BGContinuedProcessingTaskRequest(identifier: identifier, title: title, subtitle: subtitle)
        request.strategy = .fail
        do {
            try scheduler.submit(request)
            return true
        } catch {
            return false
        }
        #else
        return false
        #endif
    }

    func cancelContinuedTask(identifier: String) {
        #if os(iOS)
        if #available(iOS 26, *) {
            BGTaskScheduler.shared.cancel(taskRequestWithIdentifier: identifier)
        }
        #endif
    }

    func beginFallbackTask(name: String, onExpire: @escaping @MainActor () -> Void) -> (() -> Void)? {
        #if os(iOS)
        var taskId: UIBackgroundTaskIdentifier = .invalid
        taskId = UIApplication.shared.beginBackgroundTask(withName: name) {
            MainActor.assumeIsolated {
                onExpire()
            }
        }
        guard taskId != .invalid else { return nil }
        return {
            if taskId != .invalid {
                UIApplication.shared.endBackgroundTask(taskId)
                taskId = .invalid
            }
        }
        #else
        return nil
        #endif
    }
}

@MainActor
final class GeminiBackground {
    enum Step: String {
        case thinking = "Working on your request"
        case vault = "Using Vault tools"
        case generating = "Preparing PDF"
        case checking = "Checking PDF"

        var floorCompletedUnits: Int64 {
            switch self {
            case .thinking: 5
            case .vault: 15
            case .generating: 20
            case .checking: 95
            }
        }
    }

    private(set) var step: Step?
    private(set) var completed: Int64 = 0

    private let driver: any GeminiBackgroundDriver
    private let bundleIdentifierProvider: () -> String?
    private let heartbeatInterval: Duration

    private var identifier: String?
    private var running: (any GeminiContinuedTaskHandle)?
    private var endFallback: (() -> Void)?
    private var expire: (() -> Void)?
    private var heartbeatTask: Task<Void, Never>?
    private var endedOutcomes: [String: Bool] = [:]

    init(
        driver: any GeminiBackgroundDriver = LiveGeminiBackgroundDriver(),
        bundleIdentifierProvider: @escaping () -> String? = { Bundle.main.bundleIdentifier },
        heartbeatInterval: Duration = .seconds(5)
    ) {
        self.driver = driver
        self.bundleIdentifierProvider = bundleIdentifierProvider
        self.heartbeatInterval = heartbeatInterval
    }

    func begin(expiration: @escaping () -> Void) {
        guard step == nil else { return }
        step = .thinking
        completed = 1
        expire = expiration
        startHeartbeat()

        if driver.isApplicationActive, let bundle = bundleIdentifierProvider(), !bundle.isEmpty {
            let id = bundle + ".gemini." + UUID().uuidString
            identifier = id
            let submitted = driver.submitContinuedTask(
                identifier: id,
                title: "Cubby",
                subtitle: Step.thinking.rawValue
            ) { [weak self] work in
                guard let self else {
                    work.complete(success: true)
                    return
                }
                guard self.identifier == id else {
                    // The turn already ended before BGTaskScheduler delivered launchHandler.
                    let outcome = self.endedOutcomes.removeValue(forKey: id) ?? true
                    work.complete(success: outcome)
                    return
                }
                self.running = work
                self.reportProgress()
                work.setExpirationHandler { [weak self] in
                    guard let self, self.identifier == id else { return }
                    self.expire?()
                    self.end(success: false)
                }
            }
            if submitted {
                return
            }
            identifier = nil
        }

        endFallback = driver.beginFallbackTask(name: "Cubby Gemini turn") { [weak self] in
            self?.expire?()
            self?.end(success: false)
        }
    }

    func advance(to step: Step) {
        guard self.step != nil else { return }
        self.step = step
        completed = max(completed + 1, step.floorCompletedUnits)
        reportProgress()
    }

    /// Reports steady forward progress during long-running waits (such as PDF generation polling)
    /// so iOS `BGContinuedProcessingTask` does not treat the task as stalled and mark it failed.
    func heartbeat() {
        guard step != nil else { return }
        completed += 1
        reportProgress()
    }

    private var totalUnits: Int64 {
        max(100, completed + 5)
    }

    private func reportProgress() {
        guard let work = running, let step else { return }
        work.updateProgress(completed: completed, total: totalUnits, subtitle: step.rawValue)
    }

    private func startHeartbeat() {
        heartbeatTask?.cancel()
        heartbeatTask = Task { [weak self] in
            while !Task.isCancelled {
                guard let interval = self?.heartbeatInterval else { return }
                do { try await Task.sleep(for: interval) } catch { return }
                guard let self, self.step != nil else { return }
                self.heartbeat()
            }
        }
    }

    func end(success: Bool) {
        guard step != nil else { return }
        step = nil
        heartbeatTask?.cancel()
        heartbeatTask = nil

        if let work = running {
            work.complete(success: success)
            running = nil
        } else if let identifier {
            endedOutcomes[identifier] = success
            if endedOutcomes.count > 16 {
                endedOutcomes.removeAll()
                endedOutcomes[identifier] = success
            }
            driver.cancelContinuedTask(identifier: identifier)
        }
        identifier = nil
        expire = nil
        if let endFallback {
            endFallback()
            self.endFallback = nil
        }
    }

    static func enableAlerts() async -> Bool {
        #if os(iOS)
        return (try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound])) == true
        #else
        return false
        #endif
    }

    static func notify() {
        #if os(iOS)
        guard UIApplication.shared.applicationState != .active,
              UserDefaults.standard.bool(forKey: "geminiPDFAlerts") else { return }
        let content = UNMutableNotificationContent()
        content.title = "Cubby"
        content.body = "Your PDF is ready."
        content.sound = .default
        let request = UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil)
        Task { try? await UNUserNotificationCenter.current().add(request) }
        #endif
    }
}
