import CubbyClient
import CubbyFaceCoreML
import Foundation
import os

/// Injectable on-device face inference boundary (`ADR-0019`, Ticket 07).
///
/// Production code uses `LiveCoreMLFaceInferenceExecutor` backed by the shared in-process
/// `CubbyFaceCoreML.CoreMLFaceEngine` (`YuNet.mlpackage` + `SFace.mlpackage`). Tests may inject
/// a deterministic stub for fast pause/resume/thermal/privacy verification alongside real CoreML
/// fixture integration tests.
public nonisolated protocol FaceInferenceExecutor: Sendable {
    var modelId: String { get }
    func detectAndEmbedPhoto(at imageURL: URL) async throws -> FaceInferenceOutput
    func detectAndEmbedEnrolment(at imageURL: URL) async throws -> FaceInferenceOutput
    func prefetchPhoto(at imageURL: URL) async throws -> PrefetchedFaceImage?
    func detectAndEmbedPhoto(prefetched: PrefetchedFaceImage) async throws -> FaceInferenceOutput
}

extension FaceInferenceExecutor {
    public func prefetchPhoto(at imageURL: URL) async throws -> PrefetchedFaceImage? {
        nil
    }

    public func detectAndEmbedPhoto(prefetched: PrefetchedFaceImage) async throws -> FaceInferenceOutput {
        throw FaceCoreMLError.inferenceFailed("Prefetched photo inference is not supported by this executor.")
    }
}

/// Live in-process Apple Neural Engine executor delegating to shared `CubbyFaceCoreML`.
public nonisolated final class LiveCoreMLFaceInferenceExecutor: FaceInferenceExecutor, Sendable {
    private let engine: CoreMLFaceEngine

    public var modelId: String {
        engine.modelId
    }

    public init(engine: CoreMLFaceEngine = CoreMLFaceEngine()) {
        self.engine = engine
    }

    public func detectAndEmbedPhoto(at imageURL: URL) async throws -> FaceInferenceOutput {
        try await engine.detectAndEmbedPhoto(at: imageURL)
    }

    public func detectAndEmbedEnrolment(at imageURL: URL) async throws -> FaceInferenceOutput {
        try await engine.detectAndEmbedEnrolment(at: imageURL)
    }

    public func prefetchPhoto(at imageURL: URL) async throws -> PrefetchedFaceImage? {
        try EXIFImageDecoder.decodeRGBA(at: imageURL)
    }

    public func detectAndEmbedPhoto(prefetched: PrefetchedFaceImage) async throws -> FaceInferenceOutput {
        try await engine.detectAndEmbedPhoto(prefetched: prefetched)
    }
}

/// Immutable snapshot of device battery & thermal pressure used to auto-pause background CoreML
/// analysis cleanly (`ProcessInfo.isLowPowerModeEnabled` or `thermalState >= .serious`).
public nonisolated struct DevicePowerThermalSnapshot: Equatable, Sendable {
    public let isLowPowerModeEnabled: Bool
    public let thermalState: ProcessInfo.ThermalState

    public init(
        isLowPowerModeEnabled: Bool = false,
        thermalState: ProcessInfo.ThermalState = .nominal
    ) {
        self.isLowPowerModeEnabled = isLowPowerModeEnabled
        self.thermalState = thermalState
    }

    /// True whenever Low Power Mode is enabled or thermal pressure is `.serious` / `.critical`.
    public var shouldPauseAnalysis: Bool {
        isLowPowerModeEnabled || thermalState == .serious || thermalState == .critical
    }

    /// True when thermal pressure is `.critical` (pauses even a manual Resume for hardware safety).
    public var isCriticalThermal: Bool {
        thermalState == .critical
    }

    /// Calm human-readable reason surfaced in the `Paused (battery/thermal) — Resume` strip.
    public var pauseReasonLabel: String? {
        if isLowPowerModeEnabled && (thermalState == .serious || thermalState == .critical) {
            return "battery/thermal"
        }
        if isLowPowerModeEnabled {
            return "battery"
        }
        if thermalState == .serious || thermalState == .critical {
            return "thermal"
        }
        return nil
    }
}

/// Injectable device battery/thermal monitor seam (`ProcessInfo` in production, controllable stub
/// in Swift Testing suites).
public nonisolated protocol DevicePowerThermalMonitor: Sendable {
    func currentSnapshot() -> DevicePowerThermalSnapshot
    func snapshotsStream() -> AsyncStream<DevicePowerThermalSnapshot>
}

/// Live `ProcessInfo` power & thermal monitor observing system Low Power and thermal transitions.
public nonisolated final class LiveProcessInfoPowerThermalMonitor: DevicePowerThermalMonitor, Sendable {
    public init() {}

    public func currentSnapshot() -> DevicePowerThermalSnapshot {
        let info = ProcessInfo.processInfo
        return DevicePowerThermalSnapshot(
            isLowPowerModeEnabled: info.isLowPowerModeEnabled,
            thermalState: info.thermalState
        )
    }

    public func snapshotsStream() -> AsyncStream<DevicePowerThermalSnapshot> {
        AsyncStream { continuation in
            continuation.yield(currentSnapshot())
            let center = NotificationCenter.default

            let powerToken = center.addObserver(
                forName: Notification.Name.NSProcessInfoPowerStateDidChange,
                object: nil,
                queue: nil
            ) { _ in
                let info = ProcessInfo.processInfo
                continuation.yield(
                    DevicePowerThermalSnapshot(
                        isLowPowerModeEnabled: info.isLowPowerModeEnabled,
                        thermalState: info.thermalState
                    )
                )
            }

            let thermalToken = center.addObserver(
                forName: ProcessInfo.thermalStateDidChangeNotification,
                object: nil,
                queue: nil
            ) { _ in
                let info = ProcessInfo.processInfo
                continuation.yield(
                    DevicePowerThermalSnapshot(
                        isLowPowerModeEnabled: info.isLowPowerModeEnabled,
                        thermalState: info.thermalState
                    )
                )
            }

            nonisolated(unsafe) let pToken = powerToken
            nonisolated(unsafe) let tToken = thermalToken
            continuation.onTermination = { _ in
                NotificationCenter.default.removeObserver(pToken)
                NotificationCenter.default.removeObserver(tToken)
            }
        }
    }
}

/// Pure value-type UI phase for background CoreML face analysis on a **Photo Activity**.
public nonisolated enum FaceAnalysisPhase: Equatable, Sendable {
    case idle
    case analysing(completed: Int, total: Int)
    case pausedByUser(completed: Int, total: Int)
    case pausedBySystem(reason: String, completed: Int, total: Int)
    case completed
    case failed(String)

    public var isRunning: Bool {
        if case .analysing = self { return true }
        return false
    }

    public var isPaused: Bool {
        switch self {
        case .pausedByUser, .pausedBySystem:
            return true
        default:
            return false
        }
    }
}
