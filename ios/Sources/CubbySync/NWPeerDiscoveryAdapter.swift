import CubbyClient
import Dispatch
import Foundation
import Network
import os

/// Live `PeerDiscoveryPort` adapter backed by Apple `Network.NWBrowser` (`_cubby-sync._tcp`).
///
/// Must only be started by `SyncStore` after `didBecomeActive` (`scenePhase == .active`).
/// Enforces a configurable 4–5 s `.waiting` timeout surfacing Local Network permission / school
/// Wi-Fi live QR recovery hints, and resolves `NWEndpoint.service` → routable IPv4 `(host, port)`
/// in Swift with bounded per-endpoint resolution timeouts before handing the resolved endpoint +
/// Keychain-pinned fingerprint to Rust `PeerSyncClient`.
public nonisolated struct NWPeerDiscoveryAdapter: PeerDiscoveryPort, Sendable {
    public static let defaultResolutionTimeout: Duration = .seconds(5)

    public let resolutionTimeout: Duration

    public init(resolutionTimeout: Duration = Self.defaultResolutionTimeout) {
        self.resolutionTimeout = resolutionTimeout
    }

    public func discoverPeers(
        serviceType: String,
        waitingTimeout: Duration
    ) -> AsyncStream<PeerDiscoveryEvent> {
        AsyncStream { continuation in
            let session = BrowserSession(
                serviceType: serviceType,
                waitingTimeout: waitingTimeout,
                resolutionTimeout: resolutionTimeout,
                continuation: continuation
            )
            session.start()
            continuation.onTermination = { _ in
                session.stop()
            }
        }
    }

    static func extractRoutableHostAndPort(from endpoint: NWEndpoint) -> (String, UInt16)? {
        guard case .hostPort(let host, let port) = endpoint, port.rawValue > 0 else {
            return nil
        }
        let rawHost: String
        switch host {
        case .ipv4(let addr):
            // Format directly from raw octets because `IPv4Address.debugDescription` appends
            // an interface scope suffix (e.g. `192.168.2.121%en0`), which is invalid in HTTPS URLs.
            let bytes = addr.rawValue
            guard bytes.count == 4, bytes != Data([0, 0, 0, 0]) else {
                return nil
            }
            rawHost = bytes.map(String.init).joined(separator: ".")
        case .ipv6(let addr):
            let text = "\(addr)"
            let stripped = text.split(separator: "%", maxSplits: 1).first.map(String.init) ?? text
            // Reject link-local IPv6 (`fe80::/10`), which cannot be routed without an OS scope ID.
            if stripped.isEmpty || stripped.lowercased().hasPrefix("fe80:") {
                return nil
            }
            rawHost = stripped
        case .name(let hostname, _):
            let stripped = hostname
                .trimmingCharacters(in: .whitespacesAndNewlines)
                .split(separator: "%", maxSplits: 1)
                .first
                .map(String.init) ?? ""
            guard !stripped.isEmpty else {
                return nil
            }
            rawHost = stripped
        @unknown default:
            return nil
        }
        return (rawHost, port.rawValue)
    }
}

private nonisolated final class BrowserSession: Sendable {
    private struct State: Sendable {
        var stopped = false
        var waitingTimer: DispatchSourceTimer?
        var activeResolutions: [String: NWConnection] = [:]
        var resolutionTimers: [String: DispatchSourceTimer] = [:]
        var resolvedPeers: [String: DiscoveredPeer] = [:]
    }

    private let queue: DispatchQueue
    private let browser: NWBrowser
    private let waitingTimeoutNanoseconds: UInt64
    private let resolutionTimeoutNanoseconds: UInt64
    private let continuation: AsyncStream<PeerDiscoveryEvent>.Continuation
    private let stateLock = OSAllocatedUnfairLock(initialState: State())

    init(
        serviceType: String,
        waitingTimeout: Duration,
        resolutionTimeout: Duration,
        continuation: AsyncStream<PeerDiscoveryEvent>.Continuation
    ) {
        self.queue = DispatchQueue(label: "com.cubby.lessonvault.nw-discovery", qos: .userInitiated)
        let descriptor = NWBrowser.Descriptor.bonjourWithTXTRecord(type: serviceType, domain: nil)
        let parameters = NWParameters()
        parameters.includePeerToPeer = true
        self.browser = NWBrowser(for: descriptor, using: parameters)
        self.waitingTimeoutNanoseconds = Self.nanoseconds(from: waitingTimeout)
        self.resolutionTimeoutNanoseconds = Self.nanoseconds(from: resolutionTimeout)
        self.continuation = continuation
    }

    func start() {
        browser.stateUpdateHandler = { [weak self] newState in
            self?.handleBrowserState(newState)
        }
        browser.browseResultsChangedHandler = { [weak self] results, changes in
            self?.handleBrowseResults(results: results, changes: changes)
        }
        CubbyLog.sync.info("Starting NWBrowser local peer discovery")
        browser.start(queue: queue)
    }

    func stop() {
        let resources = stateLock.withLock {
            state -> (DispatchSourceTimer?, [NWConnection], [DispatchSourceTimer]) in
            guard !state.stopped else { return (nil, [], []) }
            state.stopped = true
            let timer = state.waitingTimer
            state.waitingTimer = nil
            let connections = Array(state.activeResolutions.values)
            state.activeResolutions.removeAll()
            let resTimers = Array(state.resolutionTimers.values)
            state.resolutionTimers.removeAll()
            state.resolvedPeers.removeAll()
            return (timer, connections, resTimers)
        }
        resources.0?.cancel()
        for timer in resources.2 {
            timer.cancel()
        }
        for connection in resources.1 {
            connection.stateUpdateHandler = nil
            connection.cancel()
        }
        browser.stateUpdateHandler = nil
        browser.browseResultsChangedHandler = nil
        browser.cancel()
        CubbyLog.sync.info("Stopped NWBrowser local peer discovery")
    }

    private func handleBrowserState(_ newState: NWBrowser.State) {
        guard !stateLock.withLock({ $0.stopped }) else { return }

        switch newState {
        case .ready:
            cancelWaitingTimer()
            continuation.yield(.browsingStarted)

        case .waiting(let error):
            CubbyLog.sync.warning(
                "NWBrowser entered waiting state: \(error.localizedDescription, privacy: .public)"
            )
            if Self.isPermissionDenied(error) {
                cancelWaitingTimer()
                continuation.yield(.failed(.permissionDenied(error.localizedDescription)))
            } else {
                armWaitingTimerIfNeeded()
            }

        case .failed(let error):
            cancelWaitingTimer()
            CubbyLog.sync.error(
                "NWBrowser failed: \(error.localizedDescription, privacy: .public)"
            )
            if Self.isPermissionDenied(error) {
                continuation.yield(.failed(.permissionDenied(error.localizedDescription)))
            } else {
                continuation.yield(.failed(.networkUnavailable(error.localizedDescription)))
            }
            continuation.finish()

        case .cancelled:
            cancelWaitingTimer()
            continuation.finish()

        case .setup:
            break

        @unknown default:
            break
        }
    }

    private func armWaitingTimerIfNeeded() {
        let shouldStart = stateLock.withLock { state -> DispatchSourceTimer? in
            guard !state.stopped, state.waitingTimer == nil else { return nil }
            let timer = DispatchSource.makeTimerSource(queue: queue)
            timer.schedule(
                deadline: .now() + .nanoseconds(Int(min(waitingTimeoutNanoseconds, UInt64(Int.max))))
            )
            timer.setEventHandler { [weak self] in
                guard let self else { return }
                let stillActive = self.stateLock.withLock { s -> Bool in
                    s.waitingTimer = nil
                    return !s.stopped
                }
                guard stillActive else { return }
                CubbyLog.sync.warning("NWBrowser waiting timeout elapsed; surfacing recovery hint")
                self.continuation.yield(.waiting(.waitingTimeout))
            }
            state.waitingTimer = timer
            return timer
        }
        shouldStart?.resume()
    }

    private func cancelWaitingTimer() {
        let timer = stateLock.withLock { state -> DispatchSourceTimer? in
            let existing = state.waitingTimer
            state.waitingTimer = nil
            return existing
        }
        timer?.cancel()
    }

    private func handleBrowseResults(
        results: Set<NWBrowser.Result>,
        changes: Set<NWBrowser.Result.Change>
    ) {
        guard !stateLock.withLock({ $0.stopped }) else { return }

        for change in changes {
            switch change {
            case .added(let result):
                resolve(result: result)
            case .changed(old: _, new: let result, flags: _):
                resolve(result: result)
            case .removed(let result):
                let id = Self.serviceIdentifier(for: result.endpoint)
                let removed = stateLock.withLock {
                    state -> (NWConnection?, DispatchSourceTimer?) in
                    state.resolvedPeers.removeValue(forKey: id)
                    let conn = state.activeResolutions.removeValue(forKey: id)
                    let timer = state.resolutionTimers.removeValue(forKey: id)
                    return (conn, timer)
                }
                removed.1?.cancel()
                removed.0?.stateUpdateHandler = nil
                removed.0?.cancel()
                continuation.yield(.peerRemoved(id: id))
            case .identical:
                break
            @unknown default:
                break
            }
        }

        if changes.isEmpty {
            for result in results {
                resolve(result: result)
            }
        }
    }

    private func resolve(result: NWBrowser.Result) {
        let id = Self.serviceIdentifier(for: result.endpoint)
        let txt = Self.parseTXTRecord(from: result.metadata)
        let fallbackName = Self.serviceDisplayName(for: result.endpoint)
        let deviceName = txt.deviceName ?? fallbackName

        // Prefer IPv4 so Bonjour resolves to a routable LAN IPv4 address rather than an
        // unroutable scoped link-local IPv6 (`fe80::...%en0`) address.
        let parameters = NWParameters.tcp
        if let ipOptions = parameters.defaultProtocolStack.internetProtocol as? NWProtocolIP.Options {
            ipOptions.version = .v4
        }

        let connection = NWConnection(to: result.endpoint, using: parameters)
        let timeoutTimer = DispatchSource.makeTimerSource(queue: queue)
        timeoutTimer.schedule(
            deadline: .now() + .nanoseconds(Int(min(resolutionTimeoutNanoseconds, UInt64(Int.max))))
        )
        timeoutTimer.setEventHandler { [weak self, weak connection] in
            guard let self, let connection else { return }
            self.cleanupResolution(id: id, connection: connection, logReason: "resolution timed out")
        }

        let previous = stateLock.withLock {
            state -> (NWConnection?, DispatchSourceTimer?) in
            guard !state.stopped else { return (nil, nil) }
            let prevConn = state.activeResolutions[id]
            let prevTimer = state.resolutionTimers[id]
            state.activeResolutions[id] = connection
            state.resolutionTimers[id] = timeoutTimer
            return (prevConn, prevTimer)
        }
        previous.1?.cancel()
        previous.0?.stateUpdateHandler = nil
        previous.0?.cancel()

        connection.stateUpdateHandler = { [weak self, weak connection] connState in
            guard let self, let connection else { return }
            switch connState {
            case .ready:
                if let remoteEndpoint = connection.currentPath?.remoteEndpoint,
                   let (host, port) = NWPeerDiscoveryAdapter.extractRoutableHostAndPort(from: remoteEndpoint)
                {
                    let peer = DiscoveredPeer(
                        id: id,
                        deviceName: deviceName,
                        host: host,
                        port: port,
                        vaultId: txt.vaultId,
                        certFingerprint: txt.certFingerprint
                    )
                    let (shouldEmit, timer) = self.stateLock.withLock {
                        state -> (Bool, DispatchSourceTimer?) in
                        guard !state.stopped else { return (false, nil) }
                        if state.activeResolutions[id] === connection {
                            state.activeResolutions.removeValue(forKey: id)
                        }
                        let t = state.resolutionTimers.removeValue(forKey: id)
                        state.resolvedPeers[id] = peer
                        return (true, t)
                    }
                    timer?.cancel()
                    if shouldEmit {
                        CubbyLog.sync.info(
                            "Resolved nearby MacBook peer port=\(port, privacy: .public) name=\(deviceName, privacy: .private)"
                        )
                        self.continuation.yield(.peerAvailable(peer))
                    }
                } else {
                    self.cleanupResolution(
                        id: id,
                        connection: connection,
                        logReason: "resolved endpoint was not a routable host/port"
                    )
                    return
                }
                connection.stateUpdateHandler = nil
                connection.cancel()

            case .waiting(let error):
                CubbyLog.sync.warning(
                    "Bonjour endpoint resolution waiting \(id, privacy: .private): \(error.localizedDescription, privacy: .public)"
                )
                if Self.isPermissionDenied(error) {
                    self.cleanupResolution(
                        id: id,
                        connection: connection,
                        logReason: "permission denied during endpoint resolution"
                    )
                }

            case .failed(let error):
                self.cleanupResolution(
                    id: id,
                    connection: connection,
                    logReason: error.localizedDescription
                )

            case .cancelled:
                connection.stateUpdateHandler = nil

            default:
                break
            }
        }
        timeoutTimer.resume()
        connection.start(queue: queue)
    }

    private func cleanupResolution(
        id: String,
        connection: NWConnection,
        logReason: String
    ) {
        let timer = stateLock.withLock { state -> DispatchSourceTimer? in
            if state.activeResolutions[id] === connection {
                state.activeResolutions.removeValue(forKey: id)
                return state.resolutionTimers.removeValue(forKey: id)
            }
            return nil
        }
        timer?.cancel()
        connection.stateUpdateHandler = nil
        connection.cancel()
        CubbyLog.sync.warning(
            "Ended Bonjour endpoint resolution id=\(id, privacy: .private) reason=\(logReason, privacy: .public)"
        )
    }

    private static func parseTXTRecord(
        from metadata: NWBrowser.Result.Metadata
    ) -> (vaultId: String?, deviceName: String?, certFingerprint: String?) {
        guard case .bonjour(let txtRecord) = metadata else {
            return (nil, nil, nil)
        }
        let dict = txtRecord.dictionary
        let vaultId = dict["vaultId"]?.trimmingCharacters(in: .whitespacesAndNewlines)
        let deviceName = dict["deviceName"]?.trimmingCharacters(in: .whitespacesAndNewlines)
        let certFp = dict["certFp"]?.trimmingCharacters(in: .whitespacesAndNewlines)
        return (
            vaultId?.isEmpty == false ? vaultId : nil,
            deviceName?.isEmpty == false ? deviceName : nil,
            certFp?.isEmpty == false ? certFp : nil
        )
    }

    private static func serviceIdentifier(for endpoint: NWEndpoint) -> String {
        switch endpoint {
        case .service(let name, let type, let domain, _):
            return "\(name).\(type).\(domain)"
        default:
            return String(describing: endpoint)
        }
    }

    private static func serviceDisplayName(for endpoint: NWEndpoint) -> String {
        switch endpoint {
        case .service(let name, _, _, _):
            return name
        default:
            return "MacBook Cubby"
        }
    }

    private static func isPermissionDenied(_ error: NWError) -> Bool {
        switch error {
        case .dns(let dnsError):
            // kDNSServiceErr_PolicyDenied == -65570
            return dnsError == -65570
        case .posix(let code):
            return code == .EPERM || code == .EACCES
        default:
            return false
        }
    }

    private static func nanoseconds(from duration: Duration) -> UInt64 {
        let seconds = max(0, duration.components.seconds)
        let attoseconds = max(0, duration.components.attoseconds)
        let secNanos = UInt64(seconds).multipliedReportingOverflow(by: 1_000_000_000)
        let subNanos = UInt64(attoseconds / 1_000_000_000)
        if secNanos.overflow {
            return UInt64.max
        }
        return secNanos.partialValue &+ subNanos
    }
}
