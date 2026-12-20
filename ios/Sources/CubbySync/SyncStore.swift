import CubbyClient
import Foundation
import Observation
import os

/// `@Observable` `@MainActor` coordinator owning iPhone local-network discovery, pinned-TLS QR
/// pairing, bidirectional sync state transitions, background expiration handling, and Unpair &
/// Switch Vault (`ADR-0015`, `ADR-0016`, Ticket 08).
///
/// Never queries `vault.db` directly from Swift: all Vault metadata and unsynced edit counts come
/// exclusively from `CubbyClient.syncStatus(peerDeviceId:)`.
@Observable
public final class SyncStore {
    public typealias VaultResetHandler = @MainActor () async throws -> CubbyClient

    public private(set) var state: SyncState = .idle
    public private(set) var discoveredPeers: [DiscoveredPeer] = []
    public private(set) var nearbyPeer: DiscoveredPeer?
    public private(set) var pairedCredentials: PairedMacCredentials?
    public private(set) var pendingUnsyncedEditCount: UInt32 = 0
    public private(set) var lastSyncedAt: Date?
    public private(set) var lastCompletion: SyncCompletionNotice?
    public private(set) var lastFaceCacheReconcile: MobileFaceCacheReconcileResult?
    public private(set) var oversizedInboxBanner: OversizedInboxBanner?
    public private(set) var discoveryGuidance: DiscoveryGuidance?
    public private(set) var unpairState: UnpairConfirmationState = .idle
    public private(set) var isGeminiAPIKeyConfigured: Bool = false

    /// *"Auto-sync when Mac is nearby"* — strictly **off by default** (`ADR-0015`).
    public var autoSyncWhenNearby: Bool {
        didSet {
            guard autoSyncWhenNearby != oldValue else { return }
            preferences.setAutoSyncWhenNearby(autoSyncWhenNearby)
            CubbyLog.sync.info(
                "Updated autoSyncWhenNearby=\(self.autoSyncWhenNearby, privacy: .public)"
            )
            if autoSyncWhenNearby {
                triggerAutoSyncIfEligible()
            }
        }
    }

    /// *"Auto-offload archived semesters"* — **on by default** (`ADR-0020`).
    public var autoOffloadArchivedSemesters: Bool {
        didSet {
            guard autoOffloadArchivedSemesters != oldValue else { return }
            preferences.setAutoOffloadArchivedSemesters(autoOffloadArchivedSemesters)
            CubbyLog.sync.info(
                "Updated autoOffloadArchivedSemesters=\(self.autoOffloadArchivedSemesters, privacy: .public)"
            )
        }
    }

    /// Invoked after a sync or initial bootstrap completes so Ticket 10's open tabs live-refresh.
    public var onVaultDidSync: (@MainActor () -> Void)?

    /// Invoked after *"Unpair & Switch Vault"* replaces the local private Vault cleanly.
    public var onVaultDidReset: (@MainActor () -> Void)?

    public private(set) var client: CubbyClient
    public let keychainStore: any KeychainStore
    public let peerDiscovery: any PeerDiscoveryPort
    public let backgroundTaskRunner: any BackgroundSyncTaskRunner
    public let peerGateway: any SyncPeerGateway
    public let preferences: SyncPreferencesStore
    public let discoveryWaitingTimeout: Duration
    public let completionNoticeDuration: Duration
    public let provisionedPrinterStore: ProvisionedPrinterStore?
    public let officePdfCacheStore: OfficePdfCacheStore?
    public let faceCachePath: String?

    private let resetLocalVaultHandler: VaultResetHandler
    private var discoveryTask: Task<Void, Never>?
    private var activeTransferTask: Task<Void, Never>?
    private var activeCancellation: CubbySyncCancellation?
    private var completionDismissTask: Task<Void, Never>?
    private var hasAutoSyncedCurrentNearbySession = false

    public var isPaired: Bool {
        pairedCredentials != nil
    }

    public var isPairedMacNearby: Bool {
        guard let pairedCredentials, let nearbyPeer else { return false }
        return Self.peerMatchesPairedCredentials(nearbyPeer, credentials: pairedCredentials)
    }

    public init(
        client: CubbyClient,
        keychainStore: any KeychainStore = SecurityKeychainStore(),
        peerDiscovery: any PeerDiscoveryPort = NWPeerDiscoveryAdapter(),
        backgroundTaskRunner: any BackgroundSyncTaskRunner = UIKitBackgroundSyncTaskRunner(),
        peerGateway: any SyncPeerGateway = LiveSyncPeerGateway(),
        preferences: SyncPreferencesStore = SyncPreferencesStore(),
        discoveryWaitingTimeout: Duration = CubbyDiscoveryConstants.defaultWaitingTimeout,
        completionNoticeDuration: Duration = .seconds(4),
        provisionedPrinterStore: ProvisionedPrinterStore? = nil,
        officePdfCacheStore: OfficePdfCacheStore? = nil,
        faceCachePath: String? = nil,
        resetLocalVault: @escaping VaultResetHandler
    ) {
        self.client = client
        self.keychainStore = keychainStore
        self.peerDiscovery = peerDiscovery
        self.backgroundTaskRunner = backgroundTaskRunner
        self.peerGateway = peerGateway
        self.preferences = preferences
        self.discoveryWaitingTimeout = discoveryWaitingTimeout
        self.completionNoticeDuration = completionNoticeDuration
        self.provisionedPrinterStore = provisionedPrinterStore
        self.officePdfCacheStore = officePdfCacheStore
        self.faceCachePath = faceCachePath
        self.resetLocalVaultHandler = resetLocalVault
        self.autoSyncWhenNearby = preferences.autoSyncWhenNearby
        self.autoOffloadArchivedSemesters = preferences.autoOffloadArchivedSemesters
        self.lastSyncedAt = preferences.lastSyncedAt
        self.pairedCredentials = try? keychainStore.readPairedMacCredentials()
        self.isGeminiAPIKeyConfigured = ((try? keychainStore.readGeminiAPIKey()) ?? nil)?.isEmpty == false
    }

    /// Replaces the active `CubbyClient` reference (e.g. if the host app reopened the Vault).
    public func attachClient(_ newClient: CubbyClient) {
        self.client = newClient
    }

    /// Refreshes paired credentials, Gemini key status, and live unsynced local edit count from
    /// the real Rust Vault via `CubbyClient.syncStatus(peerDeviceId:)`.
    public func refreshLocalState() async {
        refreshKeychainMetadata()
        recomputeNearbyPeer()
        do {
            try await refreshVaultSyncStatusOrThrow()
        } catch {
            CubbyLog.sync.error(
                "Failed refreshing sync status from CubbyClient: \(error.localizedDescription, privacy: .public)"
            )
        }
    }

    private func refreshKeychainMetadata() {
        do {
            pairedCredentials = try keychainStore.readPairedMacCredentials()
        } catch {
            CubbyLog.sync.error(
                "Failed reading paired credentials from Keychain: \(error.localizedDescription, privacy: .public)"
            )
        }

        do {
            let apiKey = try keychainStore.readGeminiAPIKey()
            isGeminiAPIKeyConfigured =
                (apiKey?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty == false)
        } catch {
            CubbyLog.sync.error(
                "Failed checking Gemini API key in Keychain: \(error.localizedDescription, privacy: .public)"
            )
        }
    }

    private func refreshVaultSyncStatusOrThrow() async throws {
        let status = try await client.syncStatus(peerDeviceId: pairedCredentials?.peerDeviceId)
        pendingUnsyncedEditCount = status.pendingUnsyncedEditCount
        if let iso = status.lastSyncedAt, let parsed = Self.parseISO8601Date(iso) {
            lastSyncedAt = parsed
            preferences.setLastSyncedAt(parsed)
        }
    }

    // MARK: - Local Network Discovery Lifecycle (`didBecomeActive` gated)

    /// Starts `NWBrowser` discovery strictly after the app enters active foreground
    /// (`didBecomeActive` / `scenePhase == .active`).
    public func startBrowsingAfterBecomeActive() {
        guard discoveryTask == nil else { return }
        discoveryGuidance = nil
        if !state.isActiveTransfer {
            state = .browsing
        }

        let stream = peerDiscovery.discoverPeers(
            serviceType: CubbyDiscoveryConstants.bonjourServiceType,
            waitingTimeout: discoveryWaitingTimeout
        )

        discoveryTask = Task { [weak self] in
            for await event in stream {
                guard let self, !Task.isCancelled else { break }
                self.handleDiscoveryEvent(event)
            }
        }
    }

    /// Stops local network discovery when leaving active foreground (any in-flight sync transfer
    /// continues under `BackgroundSyncTaskRunner` until completion or background expiration).
    public func stopBrowsing() {
        discoveryTask?.cancel()
        discoveryTask = nil
        discoveredPeers.removeAll()
        nearbyPeer = nil
        hasAutoSyncedCurrentNearbySession = false
        if case .browsing = state {
            state = .idle
        }
    }

    private func handleDiscoveryEvent(_ event: PeerDiscoveryEvent) {
        switch event {
        case .browsingStarted:
            if !state.isActiveTransfer {
                state = .browsing
            }

        case .peerAvailable(let peer):
            discoveryGuidance = nil
            if let index = discoveredPeers.firstIndex(where: { $0.id == peer.id }) {
                discoveredPeers[index] = peer
            } else {
                discoveredPeers.append(peer)
            }
            recomputeNearbyPeer()
            if case .failed(let failure) = state,
               failure.kind == .discoveryTimeout || failure.kind == .permissionDenied
            {
                state = .browsing
            }
            triggerAutoSyncIfEligible()

        case .peerRemoved(let id):
            discoveredPeers.removeAll { $0.id == id }
            let wasPairedNearby = isPairedMacNearby
            recomputeNearbyPeer()
            if wasPairedNearby && !isPairedMacNearby {
                hasAutoSyncedCurrentNearbySession = false
            }

        case .waiting(.waitingTimeout):
            discoveryGuidance = .waitingTimeout
            if !state.isActiveTransfer {
                state = .failed(
                    SyncFailure(
                        kind: .discoveryTimeout,
                        message: PeerDiscoveryFailure.waitingTimeout.localizedDescription,
                        recoveryHint: DiscoveryGuidance.waitingTimeout.message
                    )
                )
            }

        case .waiting(let failure):
            discoveryGuidance = .waitingTimeout
            if !state.isActiveTransfer {
                state = .failed(
                    SyncFailure(
                        kind: .discoveryTimeout,
                        message: failure.localizedDescription,
                        recoveryHint: DiscoveryGuidance.waitingTimeout.message
                    )
                )
            }

        case .failed(.permissionDenied(let detail)):
            discoveryGuidance = .permissionDenied(detail)
            if !state.isActiveTransfer {
                state = .failed(
                    SyncFailure(
                        kind: .permissionDenied,
                        message: "Local Network access is denied for Cubby.",
                        recoveryHint: DiscoveryGuidance.permissionDenied(detail).message
                    )
                )
            }

        case .failed(let failure):
            discoveryGuidance = .waitingTimeout
            if !state.isActiveTransfer {
                state = .failed(
                    SyncFailure(
                        kind: .network,
                        message: failure.localizedDescription,
                        recoveryHint: DiscoveryGuidance.waitingTimeout.message
                    )
                )
            }
        }
    }

    private func recomputeNearbyPeer() {
        if let creds = pairedCredentials {
            nearbyPeer = discoveredPeers.first {
                Self.peerMatchesPairedCredentials($0, credentials: creds)
            }
        } else {
            nearbyPeer = discoveredPeers.first
        }
    }

    private func triggerAutoSyncIfEligible() {
        guard autoSyncWhenNearby,
              isPairedMacNearby,
              !state.isActiveTransfer,
              activeTransferTask == nil,
              !hasAutoSyncedCurrentNearbySession
        else {
            return
        }
        hasAutoSyncedCurrentNearbySession = true
        CubbyLog.sync.info("Auto-sync enabled and paired MacBook detected nearby; starting sync")
        Task { [weak self] in
            await self?.syncNow()
        }
    }

    // MARK: - Manual / Automatic Bidirectional Sync

    /// Triggers a 1-tap bidirectional sync with the paired MacBook. Safely coalesces/ignores
    /// duplicate calls while a transfer is already in flight.
    public func syncNow() async {
        guard !state.isActiveTransfer, activeTransferTask == nil else {
            CubbyLog.sync.debug("Ignoring duplicate syncNow() while transfer is already active")
            return
        }
        guard let creds = pairedCredentials else {
            state = .failed(
                SyncFailure(
                    kind: .validation,
                    message: "No MacBook paired yet.",
                    recoveryHint: "Scan MacBook Cubby's QR code in Settings to pair."
                )
            )
            return
        }

        var candidateHosts: [String] = []
        let targetPort: UInt16
        if let peer = nearbyPeer, Self.peerMatchesPairedCredentials(peer, credentials: creds) {
            let cleanPeerHost = Self.stripInterfaceScope(peer.host)
            if !cleanPeerHost.isEmpty {
                candidateHosts.append(cleanPeerHost)
            }
            if let lastHost = creds.lastKnownHost {
                let cleanLastHost = Self.stripInterfaceScope(lastHost)
                if !cleanLastHost.isEmpty, !candidateHosts.contains(cleanLastHost) {
                    candidateHosts.append(cleanLastHost)
                }
            }
            targetPort = peer.port
        } else if let lastHost = creds.lastKnownHost, let lastPort = creds.lastKnownPort,
                  lastPort > 0
        {
            let cleanLastHost = Self.stripInterfaceScope(lastHost)
            if !cleanLastHost.isEmpty {
                candidateHosts.append(cleanLastHost)
            }
            targetPort = lastPort
        } else {
            targetPort = 0
        }

        guard !candidateHosts.isEmpty, targetPort > 0 else {
            state = .failed(
                SyncFailure(
                    kind: .network,
                    message: "MacBook Cubby is not nearby right now.",
                    recoveryHint: "Open Cubby on your MacBook on the same Wi-Fi, or scan its live QR code on restricted school Wi-Fi."
                )
            )
            return
        }

        _ = await runTransfer(
            backgroundTaskName: "CubbyPeerSync",
            peerName: creds.peerName,
            hosts: candidateHosts,
            port: targetPort,
            credentials: creds,
            expectedVaultId: creds.vaultId
        )
    }

    /// Cancels any active sync or initial bootstrap transfer immediately via Rust's Tokio
    /// cancellation token.
    public func cancelActiveSync() {
        activeCancellation?.cancel()
        activeTransferTask?.cancel()
    }

    public func dismissOversizedInboxBanner() {
        oversizedInboxBanner = nil
    }

    public func dismissCompletionNotice() {
        completionDismissTask?.cancel()
        completionDismissTask = nil
        lastCompletion = nil
    }

    // MARK: - First-Time QR Pairing + Initial Bootstrap & School Wi-Fi Direct-IP Reconnect

    /// Pairs with MacBook Cubby using a scanned or pasted QR payload (trying primary LAN IP and
    /// Tailscale/fallback IPs over pinned TLS), stores credentials in unshared Keychain, and
    /// runs initial Vault bootstrap under `BackgroundSyncTaskRunner`.
    public func pairAndBootstrap(using payload: SyncQRPayload) async throws {
        guard !state.isActiveTransfer, activeTransferTask == nil else {
            throw CubbyFfiError.Validation(message: "Another sync transfer is already in progress.")
        }
        if payload.isExpired() {
            let failure = SyncFailure(
                kind: .validation,
                message: SyncQRPayloadError.expired.localizedDescription
            )
            state = .failed(failure)
            throw SyncQRPayloadError.expired
        }

        // Enforce one paired Vault at a time so teachers cannot silently mix two Vaults.
        if let existing = pairedCredentials, existing.vaultId != payload.vaultId {
            let failure = SyncFailure(
                kind: .vaultMismatch,
                message: "This iPhone is already paired with a different Cubby Vault.",
                recoveryHint: "Use Unpair & Switch Vault in Settings before pairing a new Vault."
            )
            state = .failed(failure)
            throw CubbyFfiError.VaultMismatch(message: failure.message)
        }

        let hadExistingCredentials = pairedCredentials != nil
        let deviceId = preferences.localDeviceId()
        let deviceName = preferences.localDeviceName()
        let cancellation = CubbySyncCancellation()
        activeCancellation = cancellation
        dismissCompletionNotice()
        state = .connecting(peerName: "MacBook Cubby")
        discoveryGuidance = nil

        var capturedError: Error?
        var wroteFreshCredentials = false

        let bootstrapTask = Task { @MainActor [weak self] in
            guard let self else { return }
            defer {
                self.activeCancellation = nil
                self.activeTransferTask = nil
            }

            do {
                let (pairResult, connectedHost) = try await self.backgroundTaskRunner.runWithBackgroundExpiration(
                    name: "CubbyPairAndBootstrap",
                    cancellation: cancellation
                ) {
                    let (paired, winningHost) = try await self.pairAcrossCandidateHosts(
                        payload: payload,
                        deviceId: deviceId,
                        deviceName: deviceName
                    )

                    let credentials = PairedMacCredentials(
                        vaultId: paired.vaultId,
                        deviceId: deviceId,
                        peerDeviceId: paired.serverDeviceId,
                        peerName: paired.serverDeviceName,
                        certFingerprint: paired.certFingerprint,
                        bearerToken: paired.bearerToken,
                        lastKnownHost: winningHost,
                        lastKnownPort: payload.port
                    )
                    try self.keychainStore.writePairedMacCredentials(credentials)
                    wroteFreshCredentials = !hadExistingCredentials
                    self.pairedCredentials = credentials
                    self.recomputeNearbyPeer()

                    // Pass `expectedVaultId: credentials.vaultId` (safe on virgin local Vaults per
                    // Ticket 06) so handshake verifies we bootstrap strictly the paired Vault.
                    let config = PeerSyncConfig(
                        host: winningHost,
                        port: payload.port,
                        certFingerprint: credentials.certFingerprint,
                        bearerToken: credentials.bearerToken,
                        deviceId: credentials.deviceId,
                        deviceName: deviceName,
                        expectedVaultId: credentials.vaultId,
                        oversizedInboxThresholdBytes: nil,
                        autoOffloadArchivedSemesters: self.autoOffloadArchivedSemesters,
                        faceCachePath: self.faceCachePath
                    )
                    self.state = .connecting(peerName: credentials.peerName)
                    let summary = try await self.peerGateway.syncWithPeer(
                        client: self.client,
                        config: config,
                        cancellation: cancellation
                    ) { [weak self] progress in
                        let snapshot = SyncProgressSnapshot(from: progress)
                        Task { @MainActor [weak self] in
                            self?.handleProgressUpdate(snapshot)
                        }
                    }
                    await self.handleTransferSuccess(
                        summary: summary,
                        credentials: credentials,
                        resolvedHost: winningHost,
                        resolvedPort: payload.port
                    )
                    return (paired, winningHost)
                }
                CubbyLog.sync.info(
                    "Paired and bootstrapped Vault peer=\(pairResult.serverDeviceName, privacy: .private) host=\(connectedHost, privacy: .private)"
                )
            } catch let ffiError as CubbyFfiError {
                if case .VaultMismatch = ffiError, wroteFreshCredentials {
                    try? self.keychainStore.deletePairedMacCredentials()
                    self.pairedCredentials = nil
                    self.recomputeNearbyPeer()
                    CubbyLog.sync.warning(
                        "Rolled back Keychain paired credentials after bootstrap VaultMismatch"
                    )
                }
                self.state = .failed(SyncFailure.from(ffiError: ffiError))
                capturedError = ffiError
            } catch is CancellationError {
                self.state = .failed(
                    SyncFailure(kind: .cancelled, message: "Pairing was cancelled before finishing.")
                )
                capturedError = CancellationError()
            } catch {
                self.state = .failed(SyncFailure(kind: .other, message: error.localizedDescription))
                capturedError = error
            }
        }

        activeTransferTask = bootstrapTask
        await bootstrapTask.value

        if let capturedError {
            throw capturedError
        }
    }

    /// School Wi-Fi direct-IP reconnect when mDNS/Bonjour multicast is blocked: verifies the QR
    /// code belongs to the paired `vaultId`, retains the Keychain-pinned TLS fingerprint, and
    /// syncs directly over the QR code's LAN / Tailscale IPs, preserving the exact underlying error.
    public func reconnectAndSync(using payload: SyncQRPayload) async throws {
        guard !state.isActiveTransfer, activeTransferTask == nil else {
            throw CubbyFfiError.Validation(message: "Another sync transfer is already in progress.")
        }
        guard let creds = pairedCredentials else {
            try await pairAndBootstrap(using: payload)
            return
        }
        guard payload.vaultId == creds.vaultId else {
            let failure = SyncFailure(
                kind: .vaultMismatch,
                message: "Scanned QR code belongs to a different Cubby Vault.",
                recoveryHint: "Use Unpair & Switch Vault in Settings to switch to this Vault."
            )
            state = .failed(failure)
            throw CubbyFfiError.VaultMismatch(message: failure.message)
        }

        discoveryGuidance = nil
        if let transferError = await runTransfer(
            backgroundTaskName: "CubbySchoolWiFiReconnectSync",
            peerName: creds.peerName,
            hosts: payload.candidateHosts,
            port: payload.port,
            credentials: creds,
            expectedVaultId: creds.vaultId
        ) {
            throw transferError
        }
    }

    // MARK: - Unpair & Switch Vault

    /// Initiates *"Unpair & Switch Vault"*: refreshes live unsynced edit counts from `CubbyClient`
    /// and fails closed if `syncStatus()` cannot be read (never silently wiping the Vault). Pauses
    /// in `.awaitingConfirmation` whenever unsynced local edits exist (`> 0`).
    public func requestUnpairAndSwitchVault() async {
        refreshKeychainMetadata()
        recomputeNearbyPeer()

        do {
            try await refreshVaultSyncStatusOrThrow()
        } catch {
            CubbyLog.sync.error(
                "Refusing silent unpair because syncStatus failed: \(error.localizedDescription, privacy: .public)"
            )
            unpairState = .idle
            state = .failed(
                SyncFailure(
                    kind: .other,
                    message: "Could not verify unsynced local edits before unpairing.",
                    recoveryHint: "Try again once your local Vault is readable. (\(error.localizedDescription))"
                )
            )
            return
        }

        if pendingUnsyncedEditCount > 0 {
            unpairState = .awaitingConfirmation(unsyncedEditCount: pendingUnsyncedEditCount)
            CubbyLog.sync.notice(
                "Unpair requires confirmation due to \(self.pendingUnsyncedEditCount, privacy: .public) unsynced local edit(s)"
            )
        } else {
            do {
                try await confirmUnpairAndSwitchVault()
            } catch {
                unpairState = .idle
                state = .failed(SyncFailure(kind: .other, message: error.localizedDescription))
            }
        }
    }

    public func cancelUnpairRequest() {
        unpairState = .idle
    }

    /// Completes *"Unpair & Switch Vault"*: cancels and drains any active sync/bootstrap, clears
    /// Keychain paired credentials (preserving Gemini API key), wipes & recreates local private
    /// Vault storage cleanly, and resets store state so pairing a new `vault_id` bootstraps with
    /// zero cross-Vault leakage.
    public func confirmUnpairAndSwitchVault() async throws {
        unpairState = .unpairing
        cancelActiveSync()
        if let activeTask = activeTransferTask {
            await activeTask.value
        }

        do {
            try keychainStore.deletePairedMacCredentials()
            try? provisionedPrinterStore?.clearAll()
            officePdfCacheStore?.clearAll()
            let freshClient = try await resetLocalVaultHandler()
            client = freshClient
            pairedCredentials = nil
            dismissCompletionNotice()
            oversizedInboxBanner = nil
            lastSyncedAt = nil
            preferences.setLastSyncedAt(nil)
            hasAutoSyncedCurrentNearbySession = false
            recomputeNearbyPeer()
            await refreshLocalState()
            unpairState = .idle
            state = discoveryTask != nil ? .browsing : .idle
            onVaultDidReset?()
            CubbyLog.sync.notice("Unpaired MacBook and reset local private Vault storage cleanly")
        } catch {
            unpairState = .idle
            CubbyLog.sync.error(
                "Failed during Unpair & Switch Vault: \(error.localizedDescription, privacy: .public)"
            )
            throw error
        }
    }

    // MARK: - Optional Gemini API Key Management (KeychainStore)

    public func saveGeminiAPIKey(_ apiKey: String) throws {
        let trimmed = apiKey.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            try clearGeminiAPIKey()
            return
        }
        try keychainStore.writeGeminiAPIKey(trimmed)
        isGeminiAPIKeyConfigured = true
    }

    public func clearGeminiAPIKey() throws {
        try keychainStore.deleteGeminiAPIKey()
        isGeminiAPIKeyConfigured = false
    }

    // MARK: - Private Transfer Helpers

    private func pairAcrossCandidateHosts(
        payload: SyncQRPayload,
        deviceId: String,
        deviceName: String
    ) async throws -> (MobilePairResult, String) {
        let hosts = payload.candidateHosts
        var lastNetworkError: Error?

        for host in hosts {
            try Task.checkCancellation()
            do {
                let result = try await peerGateway.pairWithMac(
                    client: client,
                    host: host,
                    port: payload.port,
                    certFingerprint: payload.certFingerprint,
                    pairingCode: payload.pairingCode,
                    deviceId: deviceId,
                    deviceName: deviceName
                )
                return (result, host)
            } catch let ffiError as CubbyFfiError {
                switch ffiError {
                case .Network:
                    lastNetworkError = ffiError
                    continue
                default:
                    throw ffiError
                }
            } catch {
                throw error
            }
        }

        throw lastNetworkError
            ?? CubbyFfiError.Network(message: "Could not reach any host in the pairing QR code.")
    }

    private func runTransfer(
        backgroundTaskName: String,
        peerName: String,
        hosts: [String],
        port: UInt16,
        credentials: PairedMacCredentials,
        expectedVaultId: String?
    ) async -> Error? {
        let cancellation = CubbySyncCancellation()
        activeCancellation = cancellation
        dismissCompletionNotice()
        state = .connecting(peerName: peerName)

        var capturedError: Error?

        let transferTask = Task { @MainActor [weak self] in
            guard let self else { return }
            defer {
                self.activeCancellation = nil
                self.activeTransferTask = nil
            }

            do {
                let (summary, winningHost) = try await self.backgroundTaskRunner.runWithBackgroundExpiration(
                    name: backgroundTaskName,
                    cancellation: cancellation
                ) {
                    var lastNetworkError: CubbyFfiError?
                    for host in hosts {
                        if cancellation.isCancelled || Task.isCancelled {
                            throw CubbyFfiError.Cancelled(message: "Sync cancelled")
                        }
                        let config = PeerSyncConfig(
                            host: host,
                            port: port,
                            certFingerprint: credentials.certFingerprint,
                            bearerToken: credentials.bearerToken,
                            deviceId: credentials.deviceId,
                            deviceName: self.preferences.localDeviceName(),
                            expectedVaultId: expectedVaultId,
                            oversizedInboxThresholdBytes: nil,
                            autoOffloadArchivedSemesters: self.autoOffloadArchivedSemesters,
                            faceCachePath: self.faceCachePath
                        )
                        do {
                            let summary = try await self.peerGateway.syncWithPeer(
                                client: self.client,
                                config: config,
                                cancellation: cancellation
                            ) { [weak self] progress in
                                let snapshot = SyncProgressSnapshot(from: progress)
                                Task { @MainActor [weak self] in
                                    self?.handleProgressUpdate(snapshot)
                                }
                            }
                            return (summary, host)
                        } catch let ffiError as CubbyFfiError {
                            if case .Network = ffiError {
                                lastNetworkError = ffiError
                                continue
                            }
                            throw ffiError
                        }
                    }
                    throw lastNetworkError
                        ?? CubbyFfiError.Network(message: "Could not reach MacBook Cubby.")
                }

                await self.handleTransferSuccess(
                    summary: summary,
                    credentials: credentials,
                    resolvedHost: winningHost,
                    resolvedPort: port
                )
            } catch let ffiError as CubbyFfiError {
                CubbyLog.sync.error(
                    "Peer sync failed: \(ffiError.localizedDescription, privacy: .public)"
                )
                self.state = .failed(SyncFailure.from(ffiError: ffiError))
                capturedError = ffiError
            } catch is CancellationError {
                self.state = .failed(
                    SyncFailure(kind: .cancelled, message: "Sync paused before finishing.")
                )
                capturedError = CancellationError()
            } catch {
                CubbyLog.sync.error(
                    "Unexpected sync error: \(error.localizedDescription, privacy: .public)"
                )
                self.state = .failed(SyncFailure(kind: .other, message: error.localizedDescription))
                capturedError = error
            }
        }

        activeTransferTask = transferTask
        await transferTask.value
        return capturedError
    }

    private func handleProgressUpdate(_ snapshot: SyncProgressSnapshot) {
        guard state.isActiveTransfer else { return }
        state = .syncing(snapshot)
    }

    private func handleTransferSuccess(
        summary: SyncSummary,
        credentials: PairedMacCredentials,
        resolvedHost: String,
        resolvedPort: UInt16
    ) async {
        let now = Date()
        lastSyncedAt = now
        preferences.setLastSyncedAt(now)

        if summary.oversizedInboxWarnings.isEmpty {
            oversizedInboxBanner = nil
        } else {
            oversizedInboxBanner = OversizedInboxBanner(warnings: summary.oversizedInboxWarnings)
            CubbyLog.sync.warning(
                "Oversized Inbox warning surfaced count=\(summary.oversizedInboxWarnings.count, privacy: .public)"
            )
        }

        // Persist refreshed last-known LAN/Tailscale host for reliable reconnects.
        if credentials.lastKnownHost != resolvedHost || credentials.lastKnownPort != resolvedPort {
            let updated = PairedMacCredentials(
                vaultId: credentials.vaultId,
                deviceId: credentials.deviceId,
                peerDeviceId: credentials.peerDeviceId,
                peerName: summary.serverDeviceName.isEmpty ? credentials.peerName : summary.serverDeviceName,
                certFingerprint: credentials.certFingerprint,
                bearerToken: credentials.bearerToken,
                lastKnownHost: resolvedHost,
                lastKnownPort: resolvedPort
            )
            try? keychainStore.writePairedMacCredentials(updated)
            pairedCredentials = updated
        }

        // Soft best-effort refresh of Mac-provisioned printers + scheduled-week Office PDF cache.
        // Provisioning/cache failures never fail the Vault sync itself (`ADR-0017`).
        await refreshPrintProvisioningAndOfficeCache(
            credentials: pairedCredentials ?? credentials,
            host: resolvedHost,
            port: resolvedPort
        )

        await refreshLocalState()

        // Immediately purge local FaceCache vectors for any student whose face_consent was revoked
        // or whose Forget face data synced from MacBook, and mark affected activities for on-demand
        // local analysis when newly synced photos or references arrive (`ADR-0019`, Ticket 07).
        do {
            let reconcile = try await client.reconcileFaceCache()
            lastFaceCacheReconcile = reconcile
            if !reconcile.purgedStudentIds.isEmpty || !reconcile.resetActivityIds.isEmpty {
                CubbyLog.sync.info(
                    "Post-sync FaceCache reconcile purgedStudents=\(reconcile.purgedStudentIds.count, privacy: .public) deletedFaces=\(reconcile.deletedPhotoFaceCount, privacy: .public) resetActivities=\(reconcile.resetActivityIds.count, privacy: .public)"
                )
            }
        } catch {
            CubbyLog.sync.warning(
                "Post-sync FaceCache reconcile failed: \(error.localizedDescription, privacy: .public)"
            )
        }

        let notice = SyncCompletionNotice(from: summary, completedAt: Date())
        lastCompletion = notice
        state = discoveryTask != nil ? .browsing : .idle
        scheduleCompletionAutoDismiss(expectedNotice: notice)
        onVaultDidSync?()
    }

    private func refreshPrintProvisioningAndOfficeCache(
        credentials: PairedMacCredentials,
        host: String,
        port: UInt16
    ) async {
        guard provisionedPrinterStore != nil || officePdfCacheStore != nil else { return }

        let config = PeerSyncConfig(
            host: host,
            port: port,
            certFingerprint: credentials.certFingerprint,
            bearerToken: credentials.bearerToken,
            deviceId: credentials.deviceId,
            deviceName: preferences.localDeviceName(),
            expectedVaultId: credentials.vaultId,
            oversizedInboxThresholdBytes: nil,
            autoOffloadArchivedSemesters: autoOffloadArchivedSemesters
        )

        if let printerStore = provisionedPrinterStore {
            do {
                if let payload = try await peerGateway.fetchPrintProvisioning(
                    client: client,
                    config: config,
                    cancellation: nil
                ) {
                    try await CubbyBlockingExecutor.run {
                        try printerStore.replaceAll(from: payload)
                    }
                    CubbyLog.printing.info(
                        "Synced provisioned printers count=\(payload.printers.count, privacy: .public)"
                    )
                }
            } catch {
                CubbyLog.printing.warning(
                    "Soft failure refreshing print provisioning: \(error.localizedDescription, privacy: .public)"
                )
            }
        }

        if let cacheStore = officePdfCacheStore {
            do {
                if let result = try await peerGateway.syncOfficePrintPdfs(
                    client: client,
                    config: config,
                    cacheDir: cacheStore.cacheDirectoryURL.path,
                    todayIso: nil,
                    cancellation: nil
                ) {
                    CubbyLog.printing.info(
                        "Synced Office PDF cache entries=\(result.entries.count, privacy: .public) downloaded=\(result.downloadedCount, privacy: .public) pruned=\(result.prunedCount, privacy: .public)"
                    )
                }
            } catch {
                CubbyLog.printing.warning(
                    "Soft failure refreshing Office PDF cache: \(error.localizedDescription, privacy: .public)"
                )
            }
        }
    }

    private func scheduleCompletionAutoDismiss(expectedNotice: SyncCompletionNotice) {
        completionDismissTask?.cancel()
        let duration = completionNoticeDuration
        completionDismissTask = Task { [weak self] in
            try? await Task.sleep(for: duration)
            guard let self, !Task.isCancelled else { return }
            if self.lastCompletion == expectedNotice {
                self.lastCompletion = nil
            }
            self.completionDismissTask = nil
        }
    }

    private static func stripInterfaceScope(_ rawHost: String) -> String {
        let trimmed = rawHost.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let percentIndex = trimmed.firstIndex(of: "%") else {
            return trimmed
        }
        return String(trimmed[..<percentIndex])
    }

    private static func peerMatchesPairedCredentials(
        _ peer: DiscoveredPeer,
        credentials: PairedMacCredentials
    ) -> Bool {
        if let peerVaultId = peer.vaultId, !peerVaultId.isEmpty {
            return peerVaultId == credentials.vaultId
        }
        if let peerCert = peer.certFingerprint, !peerCert.isEmpty {
            return peerCert.caseInsensitiveCompare(credentials.certFingerprint) == .orderedSame
        }
        return false
    }

    private static func parseISO8601Date(_ value: String) -> Date? {
        let withFractional = ISO8601DateFormatter()
        withFractional.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        if let date = withFractional.date(from: value) {
            return date
        }
        let standard = ISO8601DateFormatter()
        standard.formatOptions = [.withInternetDateTime]
        if let date = standard.date(from: value) {
            return date
        }
        return nil
    }
}
