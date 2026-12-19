import CubbyClient
import CubbyGemini
import CubbySync
import Foundation
#if canImport(Network)
import Network
#endif
import Observation
import os

public nonisolated enum VaultBootState: Equatable, Sendable {
    case loading
    case ready(vaultPath: String)
    case failed(String)
}

/// `@MainActor` root application container shared across `CubbyApp`'s 4 tabs and flows
/// (`ADR-0016`, Tickets 07–10).
///
/// Coordinates:
/// - Private `Application Support` **Vault** boot & clean Vault reset
/// - Serialized, coalesced Share Extension staging ingestion into the local **Inbox**
/// - `SyncStore` (`didBecomeActive`-gated Bonjour discovery, Emerald Sync pill, QR pairing)
/// - `GeminiStore` (embedded MCP co-planner, typed result-card navigation across tabs)
/// - Feature stores (`TimetableStore`, `LibraryStore`, `CalendarStore`)
/// - Classroom `AudioPlayerStore` (`AVAudioPlaybackAdapter` / `AudioPlaybackPort`)
/// - Offline `QuickLookPreviewStore`
@Observable
public final class CubbyAppEnvironment {
    public let vaultStorage: PrivateVaultStorage
    public let keychainStore: any KeychainStore
    public let shareStagingStore: ShareStagingStore?

    public private(set) var bootState: VaultBootState = .loading
    public private(set) var client: CubbyClient?
    public private(set) var lastShareIngestionReport: ShareStagingIngestionReport?
    public private(set) var lastInboxIngestionDate: Date?

    // Coordinated feature stores (initialized when Vault boots)
    public private(set) var syncStore: SyncStore?
    public private(set) var geminiStore: GeminiStore?
    public private(set) var timetableStore: TimetableStore?
    public private(set) var prepStore: PrepStore?
    public private(set) var classStore: ClassStore?
    public private(set) var classPhotosStore: ClassPhotosStore?
    public private(set) var classroomStorageStore: ClassroomStorageStore?
    public private(set) var faceAnalysisStore: FaceAnalysisStore?
    public private(set) var libraryStore: LibraryStore?
    public private(set) var calendarStore: CalendarStore?

    // Always-available media & preview coordinators
    public let audioPlayerStore: AudioPlayerStore
    public let quickLookStore: QuickLookPreviewStore
    let thumbnailService: ThumbnailService
    public let printersSettingsStore: PrintersSettingsStore

    // Root navigation & sheet state
    public var selectedTab: CubbyTab = .plan
    public var selectedPlanSegment: PlanSegment = .timetable
    public var selectedClassSegment: ClassSegment = .notes
    public var presentedLesson: PresentedLessonTarget?
    public var presentedLessonId: String? {
        get { presentedLesson?.lessonId }
        set {
            if let newValue {
                presentedLesson = PresentedLessonTarget(lessonId: newValue, slotContext: nil)
            } else {
                presentedLesson = nil
            }
        }
    }
    public var presentedAssetId: String?
    public var presentedPrintTarget: MobilePrintBatchTarget?
    public var presentedReflectionDraft: LessonReflectionDraftTarget?
    public var isClassPulseSheetPresented = false
    public var isLessonGeminiSheetPresented = false
    public private(set) var activeLessonGeminiOrigin: PresentedLessonTarget?
    public var isSettingsSheetPresented = false
    public var activeQRPairingMode: QRPairingSheetMode?
    public var pendingIncomingPhotoBatch: IncomingPhotoRoutingBatch?
    public private(set) var lastOpenURLRoutingOutcome: OpenURLRoutingOutcome?
    public var onQueueLocalCoreMLAnalysis: (@MainActor (_ activityId: String?, _ photoIds: [String]) -> Void)?
    private var pendingPrintTargetAfterModalDismiss: MobilePrintBatchTarget?

    // Injected OS/external seams (live defaults in production, thin stubs in tests)
    public private(set) var printPort: any MobilePrintPort
    private let injectedPrintPort: (any MobilePrintPort)?
    public let provisionedPrinterStore: ProvisionedPrinterStore
    public let officePdfCacheStore: OfficePdfCacheStore
    private let stickyActivityStore: RecentPhotoActivityStickyStore
    private let peerDiscovery: any PeerDiscoveryPort
    private let backgroundTaskRunner: any BackgroundSyncTaskRunner
    private let peerGateway: any SyncPeerGateway
    private let syncPreferences: SyncPreferencesStore
    private let geminiTransport: any GeminiTransport
    private let pdfRenderer: any PdfRendererPort
    private let faceInference: any FaceInferenceExecutor
    private let powerThermalMonitor: any DevicePowerThermalMonitor
    private let todayOverride: String?

    private var darwinObserver: DarwinNotificationObserver?
    #if canImport(Network)
    private var networkMonitor: NetworkMonitorBox?
    #endif
    private var isNetworkOffline = false
    private var bootTask: Task<Void, Never>?
    private var ingestionTask: Task<ShareStagingIngestionReport?, Never>?
    private var refreshTask: Task<Void, Never>?
    private var snapshotSyncTask: Task<Void, Never>?
    private var needsAnotherIngestionPass = false
    private var needsAnotherRefreshPass = false
    private var needsAnotherSnapshotSync = false
    private var isResettingVault = false
    private var activeIncomingPhotoStagedFiles: [IncomingStagedPhotoFile] = []

    public init(
        vaultStorage: PrivateVaultStorage = .live(),
        keychainStore: any KeychainStore = SecurityKeychainStore(),
        shareStagingStore: ShareStagingStore? = try? ShareStagingStore.appGroup(),
        peerDiscovery: any PeerDiscoveryPort = NWPeerDiscoveryAdapter(),
        backgroundTaskRunner: any BackgroundSyncTaskRunner = UIKitBackgroundSyncTaskRunner(),
        peerGateway: any SyncPeerGateway = LiveSyncPeerGateway(),
        syncPreferences: SyncPreferencesStore = SyncPreferencesStore(),
        geminiTransport: any GeminiTransport = URLSessionGeminiTransport(),
        pdfRenderer: any PdfRendererPort = WebKitA4PdfRenderer(),
        audioPlayback: any AudioPlaybackPort = AVAudioPlaybackAdapter(),
        thumbnailRenderer: any ThumbnailRendererPort = NativeThumbnailRenderer(),
        thumbnailCacheDirectory: URL? = nil,
        printPort: (any MobilePrintPort)? = nil,
        faceInference: any FaceInferenceExecutor = LiveCoreMLFaceInferenceExecutor(),
        powerThermalMonitor: any DevicePowerThermalMonitor = LiveProcessInfoPowerThermalMonitor(),
        userDefaults: UserDefaults = .standard,
        todayOverride: String? = nil
    ) {
        self.vaultStorage = vaultStorage
        self.keychainStore = keychainStore
        self.shareStagingStore = shareStagingStore
        self.stickyActivityStore = RecentPhotoActivityStickyStore(userDefaults: userDefaults)
        self.peerDiscovery = peerDiscovery
        self.backgroundTaskRunner = backgroundTaskRunner
        self.peerGateway = peerGateway
        self.syncPreferences = syncPreferences
        self.geminiTransport = geminiTransport
        self.pdfRenderer = pdfRenderer
        self.faceInference = faceInference
        self.powerThermalMonitor = powerThermalMonitor
        self.injectedPrintPort = printPort
        let initialPort: any MobilePrintPort = printPort ?? UnavailableMobilePrintPort()
        self.printPort = initialPort
        self.provisionedPrinterStore = ProvisionedPrinterStore(
            storage: vaultStorage,
            keychainStore: keychainStore
        )
        self.officePdfCacheStore = OfficePdfCacheStore(storage: vaultStorage)
        self.audioPlayerStore = AudioPlayerStore(adapter: audioPlayback)
        self.quickLookStore = QuickLookPreviewStore()
        self.thumbnailService = ThumbnailService(
            renderer: thumbnailRenderer, cache: thumbnailCacheDirectory.map { ThumbnailCache(directory: $0) } ?? .shared
        )
        self.printersSettingsStore = PrintersSettingsStore(port: initialPort)
        self.todayOverride = todayOverride
    }

    public func stopObservingShareStaging() {
        darwinObserver?.invalidate()
        darwinObserver = nil
        #if canImport(Network)
        networkMonitor?.cancel()
        networkMonitor = nil
        #endif
        syncStore?.stopBrowsing()
        audioPlayerStore.stopObserving()
        faceAnalysisStore?.stopObserving()
    }

    // MARK: - Vault Boot & Lifecycle

    /// Deduplicates concurrent launch + foreground boot calls so `openPrivateVault()` never runs
    /// twice simultaneously across actor reentrancy boundaries.
    public func bootstrapIfNeeded() async {
        if client != nil {
            return
        }
        if let existingBootTask = bootTask {
            await existingBootTask.value
            return
        }

        let task = Task { [weak self] in
            guard let self else { return }
            self.bootState = .loading
            do {
                let openedClient = try await CubbyClient.openPrivateVault(storage: self.vaultStorage)
                self.client = openedClient
                await self.attachLivePrintPortIfNeeded(for: openedClient)
                self.configureFeatureStores(with: openedClient)
                self.bootState = .ready(vaultPath: openedClient.vaultPath)
                self.installShareStagingObserverIfNeeded()
                self.startNetworkMonitorIfNeeded()
                _ = await self.ingestPendingSharedFiles()
                await self.refreshAllOpenStores()
                CubbyLog.ui.info("CubbyAppEnvironment ready with private Vault and 4-tab stores")
            } catch {
                CubbyLog.ui.error(
                    "CubbyAppEnvironment failed to open Vault: \(error.localizedDescription, privacy: .public)"
                )
                self.bootState = .failed(error.localizedDescription)
            }
            self.bootTask = nil
        }
        bootTask = task
        await task.value
    }

    /// Invoked strictly when `scenePhase == .active` (`didBecomeActive`):
    /// boots/ingests staged Share Extension files, starts `NWBrowser` peer discovery, and refreshes
    /// Keychain/Sync status.
    public func handleDidBecomeActive() async {
        await handleForegroundReturn()
        syncStore?.startBrowsingAfterBecomeActive()
        await syncStore?.refreshLocalState()
        geminiStore?.refreshAPIKeyStatus()
    }

    /// Invoked when `scenePhase` transitions to `.background`: stops `NWBrowser` discovery while
    /// allowing any active `BackgroundSyncTaskRunner` transfer to finish or expire cleanly, and
    /// checkpoints any running background CoreML face analysis job.
    public func handleDidEnterBackground() {
        syncStore?.stopBrowsing()
        if let faceAnalysis = faceAnalysisStore {
            Task {
                await faceAnalysis.pauseAllForBackground()
            }
        }
    }

    /// Invoked whenever `scenePhase` returns to `.active` to ingest any files staged by
    /// `CubbyShareExtension` while `CubbyApp` was backgrounded or suspended.
    public func handleForegroundReturn() async {
        await geminiStore?.resumeSavedWork()
        if client == nil {
            await bootstrapIfNeeded()
            return
        }
        _ = await ingestPendingSharedFiles()
    }

    /// Serializes and coalesces concurrent ingestion triggers (launch, `scenePhase == .active`,
    /// Darwin notifications) so two `ingestPendingItems` scans never race on `ShareStaging/`.
    @discardableResult
    public func ingestPendingSharedFiles() async -> ShareStagingIngestionReport? {
        guard !isResettingVault, client != nil, shareStagingStore != nil else {
            return nil
        }

        if let activeTask = ingestionTask {
            needsAnotherIngestionPass = true
            return await activeTask.value
        }

        let task = Task<ShareStagingIngestionReport?, Never> { [weak self] in
            guard let self else { return nil }
            defer { self.ingestionTask = nil }

            var totalIngested: [MobileInboxItem] = []
            var totalIngestedPhotos: [MobileClassroomPhoto] = []
            var totalFallbackUnassignedPhotoIds: [String] = []
            var totalQuarantined: [String] = []
            var totalFailed: [UUID] = []

            repeat {
                self.needsAnotherIngestionPass = false
                guard !self.isResettingVault,
                      let activeClient = self.client,
                      let activeStore = self.shareStagingStore
                else {
                    break
                }
                let passReport = await activeStore.ingestPendingItems(into: activeClient)
                totalIngested.append(contentsOf: passReport.ingestedItems)
                totalIngestedPhotos.append(contentsOf: passReport.ingestedClassroomPhotos)
                totalFallbackUnassignedPhotoIds.append(contentsOf: passReport.fallbackUnassignedPhotoIds)
                totalQuarantined.append(contentsOf: passReport.quarantinedEntryNames)
                totalFailed.append(contentsOf: passReport.failedItemIds)
            } while self.needsAnotherIngestionPass && !self.isResettingVault && !Task.isCancelled

            let combined = ShareStagingIngestionReport(
                ingestedItems: totalIngested,
                ingestedClassroomPhotos: totalIngestedPhotos,
                fallbackUnassignedPhotoIds: totalFallbackUnassignedPhotoIds,
                quarantinedEntryNames: totalQuarantined.sorted(),
                failedItemIds: totalFailed
            )
            self.lastShareIngestionReport = combined
            if (!combined.ingestedItems.isEmpty || !combined.ingestedClassroomPhotos.isEmpty),
               !self.isResettingVault
            {
                if !combined.ingestedItems.isEmpty {
                    self.lastInboxIngestionDate = Date()
                }
                if !combined.ingestedClassroomPhotos.isEmpty {
                    let grouped = Dictionary(grouping: combined.ingestedClassroomPhotos, by: \.activityId)
                    for (activityId, photos) in grouped {
                        self.triggerLocalCoreMLAnalysisAfterImport(
                            activityId: activityId,
                            photoIds: photos.map(\.id)
                        )
                    }
                }
                CubbyLog.ui.info(
                    "Ingested Share Extension files inbox=\(combined.ingestedItems.count, privacy: .public) photos=\(combined.ingestedClassroomPhotos.count, privacy: .public)"
                )
                await self.refreshAllOpenStores()
            }
            return combined
        }

        ingestionTask = task
        return await task.value
    }

    /// Resets the private Vault directory cleanly and opens a fresh local Vault (used by
    /// *"Unpair & Switch Vault"*).
    @discardableResult
    public func resetVaultForSwitch() async throws -> CubbyClient {
        isResettingVault = true
        defer { isResettingVault = false }

        if let activeBoot = bootTask {
            await activeBoot.value
        }
        if let activeIngestion = ingestionTask {
            needsAnotherIngestionPass = false
            _ = await activeIngestion.value
        }
        if let activeRefresh = refreshTask {
            needsAnotherRefreshPass = false
            activeRefresh.cancel()
            await activeRefresh.value
        }
        if let activeSnapshotSync = snapshotSyncTask {
            needsAnotherSnapshotSync = false
            activeSnapshotSync.cancel()
            await activeSnapshotSync.value
        }

        audioPlayerStore.stop()
        quickLookStore.dismiss()
        presentedLesson = nil
        presentedAssetId = nil
        presentedPrintTarget = nil
        presentedReflectionDraft = nil
        isClassPulseSheetPresented = false
        isLessonGeminiSheetPresented = false
        activeLessonGeminiOrigin = nil
        pendingPrintTargetAfterModalDismiss = nil
        cancelIncomingPhotoRouting()
        geminiStore?.cancelCurrentTurn()

        client = nil
        bootState = .loading
        let freshVaultURL = try await vaultStorage.resetVaultDirectory()
        let reopened = try await CubbyClient.openOrCreate(
            at: freshVaultURL,
            faceCacheURL: vaultStorage.faceCacheDatabaseURL
        )
        client = reopened
        await attachLivePrintPortIfNeeded(for: reopened)
        bootState = .ready(vaultPath: reopened.vaultPath)
        rebindStoresAfterVaultReset(with: reopened)
        isResettingVault = false
        await refreshAllOpenStores()
        CubbyLog.ui.notice("Reset local private Vault directory for Vault switch")
        return reopened
    }

    // MARK: - Cross-Tab Coordination & Live Refresh

    /// Live-refreshes all open feature stores and pending unsynced edit counts after a Sync,
    /// embedded **Gemini** MCP write, Share Staging ingestion, or local UI edit.
    public func refreshAllOpenStores() async {
        guard let task = ensureRefreshTaskStarted() else { return }
        await task.value
    }

    /// Triggers a coalesced, synchronously tracked live-refresh after any synchronous callback
    /// (`onVaultDidSync`, `onVaultDidMutate`, etc.) so `resetVaultForSwitch()` can always cancel
    /// and drain it deterministically before touching `vault.db`.
    public func scheduleLiveRefresh() {
        _ = ensureRefreshTaskStarted()
    }

    private func ensureRefreshTaskStarted() -> Task<Void, Never>? {
        guard !isResettingVault, client != nil else {
            return nil
        }
        if let activeRefresh = refreshTask {
            needsAnotherRefreshPass = true
            return activeRefresh
        }

        let task = Task { [weak self] in
            guard let self else { return }
            defer { self.refreshTask = nil }

            repeat {
                self.needsAnotherRefreshPass = false
                if self.isResettingVault || self.client == nil || Task.isCancelled { break }
                if let timetable = self.timetableStore {
                    await timetable.refresh()
                }
                if self.isResettingVault || self.client == nil || Task.isCancelled { break }
                if let prep = self.prepStore {
                    await prep.refresh()
                }
                if self.isResettingVault || self.client == nil || Task.isCancelled { break }
                if let classroom = self.classStore {
                    await classroom.refresh()
                }
                if self.isResettingVault || self.client == nil || Task.isCancelled { break }
                if let classPhotos = self.classPhotosStore {
                    await classPhotos.refresh()
                    await self.syncRecentActivitiesSnapshotIfProvisionedAsync()
                }
                if self.isResettingVault || self.client == nil || Task.isCancelled { break }
                if let classroomStorage = self.classroomStorageStore {
                    await classroomStorage.refresh()
                }
                if self.isResettingVault || self.client == nil || Task.isCancelled { break }
                if let faceAnalysis = self.faceAnalysisStore {
                    await faceAnalysis.refreshLoadedEvaluations()
                }
                if self.isResettingVault || self.client == nil || Task.isCancelled { break }
                if let library = self.libraryStore {
                    await library.refresh()
                }
                if self.isResettingVault || self.client == nil || Task.isCancelled { break }
                if let calendar = self.calendarStore {
                    await calendar.refresh()
                }
                if self.isResettingVault || self.client == nil || Task.isCancelled { break }
                if let sync = self.syncStore {
                    await sync.refreshLocalState()
                }
                if self.isResettingVault || self.client == nil || Task.isCancelled { break }
                await self.printersSettingsStore.load()
                if self.isResettingVault || self.client == nil || Task.isCancelled { break }
                if let gemini = self.geminiStore {
                    if !gemini.isLoaded {
                        await gemini.load()
                    } else {
                        gemini.refreshAPIKeyStatus()
                        await gemini.refreshAvailableClassPulse()
                    }
                }
            } while self.needsAnotherRefreshPass && !self.isResettingVault && self.client != nil && !Task.isCancelled
        }

        refreshTask = task
        return task
    }

    /// Handles Ticket 09's typed **Gemini** inline result-card navigation destinations across tabs.
    public func handleGeminiNavigation(_ destination: GeminiResultDestination) async {
        switch destination {
        case .openAssetQuickLook(let assetId):
            guard let client else { return }
            CubbyLog.ui.info(
                "Routing Gemini result card to offline Quick Look assetId=\(assetId, privacy: .public)"
            )
            await quickLookStore.presentAsset(assetId: assetId, client: client)

        case .openLesson(let lessonId):
            CubbyLog.ui.info(
                "Routing Gemini result card to Lesson Detail lessonId=\(lessonId, privacy: .public)"
            )
            presentLesson(lessonId: lessonId, slotContext: nil)

        case .openTimetableDay(let isoDate):
            CubbyLog.ui.info(
                "Routing Gemini result card to Timetable day date=\(isoDate, privacy: .public)"
            )
            presentedLessonId = nil
            presentedAssetId = nil
            selectedTab = .plan
            selectedPlanSegment = .timetable
            await timetableStore?.selectDate(isoDate)
        }
    }

    /// Opens **Lesson Detail**, optionally carrying the explicit originating Timetable **Slot**
    /// context (never inferred when opening from Library, Asset Detail, or Gemini result cards).
    public func presentLesson(lessonId: String, slotContext: LessonSlotContext? = nil) {
        presentedAssetId = nil
        isLessonGeminiSheetPresented = false
        activeLessonGeminiOrigin = nil
        presentedLesson = PresentedLessonTarget(lessonId: lessonId, slotContext: slotContext)
        syncGeminiPresentationMode()
    }

    /// Invoked from **Lesson Detail → More → Ask Gemini**. Opens the shared Gemini composer
    /// sheet at `.medium`/`.large` detents unless an active request/confirmation triggers the
    /// conflict dialog.
    public func requestAskGeminiFromLesson(lessonId: String, slotContext: LessonSlotContext?) {
        guard let geminiStore, geminiStore.hasConfiguredAPIKey else { return }
        let slotOrigin = slotContext?.asPlanningSlotOrigin
        Task {
            if !geminiStore.isLoaded {
                await geminiStore.load()
            }
            let opened = await geminiStore.openContextualDraft(lessonId: lessonId, slot: slotOrigin)
            if opened {
                activeLessonGeminiOrigin = PresentedLessonTarget(
                    lessonId: lessonId,
                    slotContext: slotContext
                )
                isLessonGeminiSheetPresented = true
                geminiStore.setPresentationMode(.lessonSheet(lessonId: lessonId, slot: slotOrigin))
            }
        }
    }

    /// Routes a global Gemini completion or confirmation banner tap to the originating
    /// conversation without cancelling any active/paused turn.
    public func handleOpenGeminiBanner(_ banner: GeminiGlobalBanner) {
        guard let geminiStore else { return }
        Task {
            let opened = await geminiStore.openBanner(banner)
            guard opened else { return }
            if presentedLesson != nil {
                activeLessonGeminiOrigin = presentedLesson
                isLessonGeminiSheetPresented = true
            } else {
                presentedAssetId = nil
                isLessonGeminiSheetPresented = false
                activeLessonGeminiOrigin = nil
                selectedTab = .gemini
            }
            syncGeminiPresentationMode()
        }
    }

    /// Keeps `GeminiStore.presentationMode` synchronized with the visible sheet/tab so global
    /// completion and confirmation banners only appear when the active conversation is not visible.
    public func syncGeminiPresentationMode() {
        guard let geminiStore else { return }
        if !isLessonGeminiSheetPresented {
            activeLessonGeminiOrigin = nil
        }
        if isLessonGeminiSheetPresented,
           let origin = activeLessonGeminiOrigin ?? presentedLesson
        {
            geminiStore.setPresentationMode(
                .lessonSheet(lessonId: origin.lessonId, slot: origin.slotContext?.asPlanningSlotOrigin)
            )
        } else if selectedTab == .gemini && presentedLesson == nil && presentedAssetId == nil {
            geminiStore.setPresentationMode(.geminiTab)
        } else {
            geminiStore.setPresentationMode(.hidden)
        }
    }

    /// Private directory strictly confining unsaved Gemini temporary preview PDFs (`ADR-0018`).
    public var geminiPreviewsRootURL: URL {
        vaultStorage.localStateDirectoryURL.appendingPathComponent("GeminiPreviews", isDirectory: true)
    }

    /// Previews a local private file (strictly confined to `CubbyLocal/GeminiPreviews/`) in
    /// native offline Quick Look.
    public func previewLocalFileInQuickLook(
        localFilePath: String?,
        title: String,
        expectedFilename: String? = nil
    ) {
        quickLookStore.presentLocalFile(
            localFilePath: localFilePath,
            title: title,
            allowedRootURL: geminiPreviewsRootURL,
            expectedFilename: expectedFilename
        )
    }

    /// Opens an **Asset** in the most natural classroom mode: 1-tap audio playback for `.audio`,
    /// instant offline Quick Look for file-backed documents/images, or **Asset Detail** for text notes.
    public func openAssetQuickAction(_ asset: MobileAssetSummary) {
        guard let client else { return }
        if asset.kind == .audio {
            audioPlayerStore.playAsset(asset, vaultURL: client.vaultURL)
        } else if asset.localFilePath != nil && !asset.isMissing {
            quickLookStore.present(
                localFilePath: asset.localFilePath,
                title: asset.title,
                vaultURL: client.vaultURL,
                expectedFilename: asset.filename
            )
        } else {
            presentedAssetId = asset.id
        }
    }

    public func previewFileInQuickLook(
        localFilePath: String?,
        title: String,
        expectedFilename: String? = nil
    ) {
        guard let client else { return }
        quickLookStore.present(
            localFilePath: localFilePath,
            title: title,
            vaultURL: client.vaultURL,
            expectedFilename: expectedFilename
        )
    }

    public func playAudioFile(assetId: String, title: String, localFilePath: String?) {
        guard let client else { return }
        audioPlayerStore.play(
            assetId: assetId,
            title: title,
            localFilePath: localFilePath,
            vaultURL: client.vaultURL
        )
    }

    public func presentPrintBatch(for target: MobilePrintBatchTarget) {
        let hasConflictingRootModal = presentedLessonId != nil
            || presentedAssetId != nil
            || isSettingsSheetPresented
            || activeQRPairingMode != nil

        if hasConflictingRootModal {
            pendingPrintTargetAfterModalDismiss = target
            presentedLessonId = nil
            presentedAssetId = nil
            isSettingsSheetPresented = false
            activeQRPairingMode = nil
        } else {
            pendingPrintTargetAfterModalDismiss = nil
            presentedPrintTarget = target
        }
    }

    public func flushPendingPrintTargetAfterModalDismiss() {
        guard let pending = pendingPrintTargetAfterModalDismiss,
              presentedLessonId == nil,
              presentedAssetId == nil,
              !isSettingsSheetPresented,
              activeQRPairingMode == nil
        else {
            return
        }
        pendingPrintTargetAfterModalDismiss = nil
        presentedPrintTarget = pending
    }

    public func makePrintBatchStore(for target: MobilePrintBatchTarget) -> PrintBatchStore {
        PrintBatchStore(
            target: target,
            port: printPort,
            backgroundTaskRunner: backgroundTaskRunner,
            onVaultDidMutate: { [weak self] in
                self?.scheduleLiveRefresh()
            }
        )
    }

    /// Switches to `Class → Notes`, prefills `@Name `, and focuses the quick-capture composer.
    public func startQuickNoteForStudent(_ mentionLabel: String) {
        classStore?.requestComposerFocus()
        selectedTab = .classroom
        selectedClassSegment = .notes
        Task { [weak self] in
            await self?.classStore?.prefillForStudent(mentionLabel)
        }
    }

    /// Invoked from `Class → Notes`'s **Unsorted Notes** queue sheet (`✨ Triage with Gemini`).
    /// Switches to the **`Gemini`** tab and pre-populates a Classroom triage draft with the waiting
    /// **Unsorted Notes** so the teacher never has to copy/paste raw notes manually.
    public func requestTriageUnsortedNotesWithGemini(_ notes: [MobileUnsortedNote]) {
        Task { [weak self] in
            await self?.triageUnsortedNotesWithGemini(notes)
        }
    }

    /// Async implementation of the `✨ Triage with Gemini` handoff from `Class → Notes`.
    public func triageUnsortedNotesWithGemini(_ notes: [MobileUnsortedNote]) async {
        presentedLesson = nil
        presentedAssetId = nil
        isLessonGeminiSheetPresented = false
        activeLessonGeminiOrigin = nil
        selectedTab = .gemini
        syncGeminiPresentationMode()

        guard let geminiStore else { return }
        if !geminiStore.isLoaded {
            await geminiStore.load()
        }
        _ = await geminiStore.openClassroomTriageDraft(notes: notes)
    }

    // MARK: - Lesson Reflections & Class Pulse Handoffs (`ADR-0021`)

    /// Opens the fast **Lesson Reflection** composer prefilled with the Lesson, originating Slot
    /// date (`taughtOn`), and active **Class** ID (since FFI does not default `class_id`).
    public func presentReflectionComposer(
        lessonId: String,
        lessonTitle: String,
        taughtOn: String?
    ) {
        presentedReflectionDraft = LessonReflectionDraftTarget(
            lessonId: lessonId,
            lessonTitle: lessonTitle,
            defaultTaughtOn: taughtOn,
            defaultClassId: classStore?.selectedClass?.id
        )
    }

    /// Invoked from **Class → Roster → Class Pulse → Refresh with Gemini**.
    public func requestRefreshClassPulseWithGemini(
        pulse: MobileClassPulse?,
        className: String?
    ) {
        Task { [weak self] in
            await self?.refreshClassPulseWithGemini(pulse: pulse, className: className)
        }
    }

    /// Async implementation switching to the **`Gemini`** tab with a prefilled Class Pulse refresh draft.
    public func refreshClassPulseWithGemini(
        pulse: MobileClassPulse?,
        className: String?
    ) async {
        presentedLesson = nil
        presentedAssetId = nil
        isClassPulseSheetPresented = false
        isLessonGeminiSheetPresented = false
        activeLessonGeminiOrigin = nil
        selectedTab = .gemini
        syncGeminiPresentationMode()

        guard let geminiStore else { return }
        if !geminiStore.isLoaded {
            await geminiStore.load()
        }
        _ = await geminiStore.openClassPulseRefreshDraft(pulse: pulse, className: className)
    }

    /// Opens the **Class Pulse** editor sheet inside `Class → Roster` from Planning Chat's pill.
    public func openClassPulseEditorFromGemini() {
        presentedLesson = nil
        presentedAssetId = nil
        isLessonGeminiSheetPresented = false
        activeLessonGeminiOrigin = nil
        selectedTab = .classroom
        selectedClassSegment = .roster
        isClassPulseSheetPresented = true
        syncGeminiPresentationMode()
    }

    /// Syncs API key configuration status between `SyncSettingsSheetView` and `GeminiStore`
    /// whenever the Settings sheet closes.
    public func syncKeychainStatusAcrossStores() async {
        geminiStore?.refreshAPIKeyStatus()
        await syncStore?.refreshLocalState()
    }

    // MARK: - Store Construction & Rebinding

    private func attachLivePrintPortIfNeeded(for activeClient: CubbyClient) async {
        let livePort = RustMobilePrintPort(
            client: activeClient,
            printerStore: provisionedPrinterStore,
            officePdfCache: officePdfCacheStore,
            allowedLocalPdfRootURL: geminiPreviewsRootURL
        )
        if injectedPrintPort == nil {
            printPort = livePort
            printersSettingsStore.attachPort(livePort)
        }
        do {
            try await activeClient.attachMobilePrintHost(livePort)
            CubbyLog.printing.info("Attached RustMobilePrintPort host to embedded MCP server")
        } catch {
            CubbyLog.printing.error(
                "Failed attaching mobile print host to embedded MCP server: \(error.localizedDescription, privacy: .public)"
            )
        }
    }

    private func configureFeatureStores(with activeClient: CubbyClient) {
        let sync = SyncStore(
            client: activeClient,
            keychainStore: keychainStore,
            peerDiscovery: peerDiscovery,
            backgroundTaskRunner: backgroundTaskRunner,
            peerGateway: peerGateway,
            preferences: syncPreferences,
            provisionedPrinterStore: provisionedPrinterStore,
            officePdfCacheStore: officePdfCacheStore,
            resetLocalVault: { [weak self] in
                guard let self else {
                    throw CubbyFfiError.Validation(message: "CubbyAppEnvironment was deallocated.")
                }
                return try await self.resetVaultForSwitch()
            }
        )
        sync.onVaultDidSync = { [weak self] in
            self?.scheduleLiveRefresh()
        }
        sync.onVaultDidReset = { [weak self] in
            self?.scheduleLiveRefresh()
        }
        syncStore = sync

        let timetable = TimetableStore(
            client: activeClient,
            defaultTodayOverride: todayOverride
        ) { [weak self] in
            self?.scheduleLiveRefresh()
        }
        timetableStore = timetable

        let prep = PrepStore(
            client: activeClient,
            defaultTodayOverride: todayOverride
        ) { [weak self] in
            self?.scheduleLiveRefresh()
        }
        prepStore = prep

        let classroom = ClassStore(
            client: activeClient,
            todayOverride: todayOverride
        ) { [weak self] in
            self?.scheduleLiveRefresh()
        }
        classroom.onRequestTriageWithGemini = { [weak self] notes in
            self?.requestTriageUnsortedNotesWithGemini(notes)
        }
        classroom.onRequestRefreshClassPulseWithGemini = { [weak self] pulse, className in
            self?.requestRefreshClassPulseWithGemini(pulse: pulse, className: className)
        }
        classStore = classroom

        let classPhotos = ClassPhotosStore(
            client: activeClient,
            todayOverride: todayOverride
        ) { [weak self] in
            self?.scheduleLiveRefresh()
        }
        classPhotos.onPhotosImported = { [weak self] activityId, imported in
            guard let self else { return }
            self.recordLastUsedPhotoActivity(activityId: activityId)
            self.triggerLocalCoreMLAnalysisAfterImport(
                activityId: activityId,
                photoIds: imported.map(\.id)
            )
            self.syncRecentActivitiesSnapshotIfProvisioned()
        }
        classPhotos.onActivitiesUpdated = { [weak self] in
            self?.syncRecentActivitiesSnapshotIfProvisioned()
        }
        classPhotosStore = classPhotos

        let classroomStorage = ClassroomStorageStore(
            client: activeClient,
            onVaultDidMutate: { [weak self] in
                self?.scheduleLiveRefresh()
            },
            onBeforeClearFaceCache: { [weak self] in
                await self?.faceAnalysisStore?.pauseAllForBackground()
            },
            onFaceCacheDidClear: { [weak self] in
                Task { @MainActor [weak self] in
                    await self?.faceAnalysisStore?.refreshLoadedEvaluations()
                }
            }
        )
        classroomStorageStore = classroomStorage

        let faceAnalysis = FaceAnalysisStore(
            client: activeClient,
            inference: faceInference,
            powerThermalMonitor: powerThermalMonitor
        ) { [weak self] in
            self?.scheduleLiveRefresh()
        }
        faceAnalysisStore = faceAnalysis

        let library = LibraryStore(
            client: activeClient,
            defaultTodayOverride: todayOverride
        ) { [weak self] in
            self?.scheduleLiveRefresh()
        }
        libraryStore = library

        let calendar = CalendarStore(
            client: activeClient,
            todayOverride: todayOverride
        ) { [weak self] in
            self?.scheduleLiveRefresh()
        }
        calendarStore = calendar

        geminiStore = makeGeminiStore(with: activeClient)
    }

    private func rebindStoresAfterVaultReset(with freshClient: CubbyClient) {
        syncStore?.attachClient(freshClient)
        timetableStore?.attachClient(freshClient)
        prepStore?.attachClient(freshClient)
        classStore?.attachClient(freshClient)
        classPhotosStore?.attachClient(freshClient)
        classroomStorageStore?.attachClient(freshClient)
        faceAnalysisStore?.attachClient(freshClient)
        libraryStore?.attachClient(freshClient)
        calendarStore?.attachClient(freshClient)
        geminiStore = makeGeminiStore(with: freshClient)
    }

    private func makeGeminiStore(with activeClient: CubbyClient) -> GeminiStore? {
        do {
            let store = try GeminiStore(
                client: activeClient,
                transport: geminiTransport,
                keychain: keychainStore,
                pdfRenderer: pdfRenderer,
                storage: vaultStorage,
                onVaultDidMutate: { [weak self] in
                    self?.scheduleLiveRefresh()
                },
                onNavigate: { [weak self] destination in
                    Task { [weak self] in
                        await self?.handleGeminiNavigation(destination)
                    }
                }
            )
            store.isOffline = isNetworkOffline
            store.onEditClassPulse = { [weak self] in
                self?.openClassPulseEditorFromGemini()
            }
            return store
        } catch {
            CubbyLog.gemini.error(
                "Failed initializing GeminiStore: \(error.localizedDescription, privacy: .public)"
            )
            return nil
        }
    }

    private func startNetworkMonitorIfNeeded() {
        #if canImport(Network)
        guard networkMonitor == nil else { return }
        networkMonitor = NetworkMonitorBox { [weak self] offline in
            Task { @MainActor [weak self] in
                guard let self else { return }
                self.isNetworkOffline = offline
                self.geminiStore?.isOffline = offline
                if !offline { await self.geminiStore?.resumeSavedWork() }
            }
        }
        #endif
    }

    private func installShareStagingObserverIfNeeded() {
        guard darwinObserver == nil, let shareStagingStore else {
            return
        }
        darwinObserver = DarwinNotificationObserver(
            notificationName: shareStagingStore.darwinNotificationName
        ) { [weak self] in
            Task { @MainActor [weak self] in
                await self?.ingestPendingSharedFiles()
            }
        }
    }

    // MARK: - Free-Account Import (onOpenURL, AppIntents, Sticky Activity & App Group Snapshot)

    public var effectiveClassroomTodayISO: String {
        classPhotosStore?.effectiveTodayISO ?? todayOverride ?? CubbyISODate.todayISO()
    }

    public func stickyActivityIdForToday() -> String? {
        let validIds = Set((classPhotosStore?.activities ?? []).map(\.id))
        return stickyActivityStore.stickyActivityId(
            forToday: effectiveClassroomTodayISO,
            validActivityIds: validIds
        )
    }

    public func recordLastUsedPhotoActivity(activityId: String?) {
        guard let activityId, !activityId.isEmpty else { return }
        stickyActivityStore.record(activityId: activityId, dateISO: effectiveClassroomTodayISO)
        syncRecentActivitiesSnapshotIfProvisioned()
    }

    public func loadRecentPhotoActivitiesForImport(limit: Int = 12) async -> [MobilePhotoActivitySummary] {
        if let classPhotosStore {
            if classPhotosStore.photosView == nil {
                await classPhotosStore.load()
            }
            return Array(
                classPhotosStore.activities
                    .sorted { $0.activityDate > $1.activityDate }
                    .prefix(limit)
            )
        }
        guard let client else { return [] }
        guard let view = try? await client.classPhotos(todayOverride: todayOverride) else {
            return []
        }
        return Array(view.activities.sorted { $0.activityDate > $1.activityDate }.prefix(limit))
    }

    /// Writes a lightweight recent-Activities JSON snapshot into the App Group container when
    /// provisioned; silently skipped with zero errors when App Groups are absent.
    public func syncRecentActivitiesSnapshotIfProvisioned() {
        _ = ensureSnapshotSyncTaskStarted()
    }

    public func syncRecentActivitiesSnapshotIfProvisionedAsync() async {
        guard let task = ensureSnapshotSyncTaskStarted() else { return }
        await task.value
    }

    private func ensureSnapshotSyncTaskStarted() -> Task<Void, Never>? {
        guard !isResettingVault, shareStagingStore != nil else { return nil }
        if let active = snapshotSyncTask {
            needsAnotherSnapshotSync = true
            return active
        }

        let task = Task { [weak self] in
            guard let self else { return }
            defer { self.snapshotSyncTask = nil }

            repeat {
                self.needsAnotherSnapshotSync = false
                guard !self.isResettingVault,
                      let shareStagingStore = self.shareStagingStore,
                      !Task.isCancelled
                else {
                    break
                }
                let activities = Array(
                    (self.classPhotosStore?.activities ?? [])
                        .sorted { $0.activityDate > $1.activityDate }
                        .prefix(12)
                )
                let mapped = activities.map { activity in
                    ShareRecentActivity(
                        id: activity.id,
                        name: activity.name,
                        activityDate: activity.activityDate,
                        categoryLabel: activity.category?.label
                    )
                }
                let sticky = self.stickyActivityStore.rawStickySelection()
                let snapshot = ShareRecentActivitiesSnapshot(
                    updatedAt: Date(),
                    lastUsedActivityId: sticky.activityId,
                    lastUsedDate: sticky.dateISO,
                    activities: mapped
                )
                try? await shareStagingStore.writeRecentActivitiesSnapshotAsync(snapshot)
            } while self.needsAnotherSnapshotSync && !self.isResettingVault && !Task.isCancelled
        }

        snapshotSyncTask = task
        return task
    }

    /// Handles incoming files delivered via `CFBundleDocumentTypes` + `.onOpenURL` (`LSSupportsOpeningDocumentsInPlace = NO`).
    /// - Non-image files route directly into **Cubby Inbox** and clean up temporary `Documents/Inbox` copies.
    /// - Image files stage into a temporary intake copy (cleaning `Documents/Inbox`) and open the
    ///   compact in-app routing sheet defaulting to **Classroom Photos** (with sticky today Activity
    ///   and recent Activity chips) alongside a 1-tap switch to **Cubby Inbox**.
    public func handleIncomingOpenURL(_ url: URL) async {
        guard url.isFileURL else { return }
        await bootstrapIfNeeded()
        guard !isResettingVault, let activeClient = client else { return }

        let didAccessScope = url.startAccessingSecurityScopedResource()
        defer {
            if didAccessScope {
                url.stopAccessingSecurityScopedResource()
            }
        }

        let isSystemInboxCopy = IncomingFileClassifier.isSystemDocumentsInboxURL(url)
        let isImage = IncomingFileClassifier.isImageFileURL(url)

        if !isImage {
            do {
                let inboxItem = try await activeClient.ingestStagedInboxFile(
                    stagedPath: url.path,
                    suggestedFilename: url.lastPathComponent
                )
                if isSystemInboxCopy {
                    try? FileManager.default.removeItem(at: url)
                }
                lastInboxIngestionDate = Date()
                lastOpenURLRoutingOutcome = .routedToInbox(
                    filename: inboxItem.filename,
                    relativePath: inboxItem.relativePath
                )
                CubbyLog.ui.info(
                    "Routed incoming non-image URL directly to Cubby Inbox path=\(inboxItem.relativePath, privacy: .private)"
                )
                await refreshAllOpenStores()
            } catch {
                CubbyLog.ui.error(
                    "Failed routing incoming non-image URL to Inbox: \(error.localizedDescription, privacy: .public)"
                )
            }
            return
        }

        do {
            let stagedFile = try await CubbyBlockingExecutor.run {
                try IncomingFileClassifier.stageIncomingFileCopy(from: url)
            }
            if isSystemInboxCopy {
                try? FileManager.default.removeItem(at: url)
            }

            let recent = await loadRecentPhotoActivitiesForImport()
            let stickyId = stickyActivityIdForToday()

            if var existing = pendingIncomingPhotoBatch {
                existing.files.append(stagedFile)
                pendingIncomingPhotoBatch = existing
            } else {
                pendingIncomingPhotoBatch = IncomingPhotoRoutingBatch(
                    files: [stagedFile],
                    destination: .classroomPhotos(activityId: stickyId),
                    recentActivities: recent,
                    stickyTodayActivityId: stickyId
                )
            }
            activeIncomingPhotoStagedFiles.append(stagedFile)
        } catch {
            CubbyLog.ui.error(
                "Failed staging incoming image URL: \(error.localizedDescription, privacy: .public)"
            )
        }
    }

    public func selectIncomingPhotoDestination(_ destination: IncomingPhotoDestination) {
        guard var batch = pendingIncomingPhotoBatch else { return }
        batch.destination = destination
        pendingIncomingPhotoBatch = batch
    }

    public func confirmIncomingPhotoRouting() async throws {
        guard let batch = pendingIncomingPhotoBatch, let activeClient = client else { return }

        switch batch.destination {
        case .classroomPhotos(let requestedActivityId):
            let result = try await importClassroomPhotosFilesWithFallback(
                fileURLs: batch.files.map(\.stagedURL),
                requestedActivityId: requestedActivityId
            )
            lastOpenURLRoutingOutcome = .routedToClassroomPhotos(
                activityId: result.resolvedActivityId,
                photoIds: result.photos.map(\.id),
                didFallbackToUnassigned: result.didFallbackToUnassigned
            )
            await refreshAllOpenStores()

        case .inbox:
            var lastIngested: MobileInboxItem?
            for file in batch.files {
                let item = try await activeClient.ingestStagedInboxFile(
                    stagedPath: file.stagedURL.path,
                    suggestedFilename: file.originalFilename
                )
                lastIngested = item
            }
            lastInboxIngestionDate = Date()
            if let lastIngested {
                lastOpenURLRoutingOutcome = .routedToInbox(
                    filename: lastIngested.filename,
                    relativePath: lastIngested.relativePath
                )
            }
            await refreshAllOpenStores()
        }

        let filesToClean = batch.files
        let cleanedURLs = Set(filesToClean.map(\.stagedURL))
        activeIncomingPhotoStagedFiles.removeAll { cleanedURLs.contains($0.stagedURL) }
        pendingIncomingPhotoBatch = nil
        try? await CubbyBlockingExecutor.run {
            IncomingFileClassifier.cleanupStagedFiles(filesToClean)
        }
    }

    public func cancelIncomingPhotoRouting() {
        let filesToClean = pendingIncomingPhotoBatch?.files ?? activeIncomingPhotoStagedFiles
        pendingIncomingPhotoBatch = nil
        activeIncomingPhotoStagedFiles.removeAll()
        if !filesToClean.isEmpty {
            IncomingFileClassifier.cleanupStagedFiles(filesToClean)
        }
    }

    /// Cleans up any staged temporary intake copies left behind if the user swiped down to
    /// dismiss `IncomingPhotoRoutingSheet` (when SwiftUI sets `pendingIncomingPhotoBatch = nil`
    /// without invoking `cancelIncomingPhotoRouting()`).
    public func cleanupOrphanedIncomingPhotoBatchIfNeeded() {
        guard pendingIncomingPhotoBatch == nil, !activeIncomingPhotoStagedFiles.isEmpty else {
            return
        }
        let orphaned = activeIncomingPhotoStagedFiles
        activeIncomingPhotoStagedFiles.removeAll()
        IncomingFileClassifier.cleanupStagedFiles(orphaned)
    }

    private func triggerLocalCoreMLAnalysisAfterImport(
        activityId: String?,
        photoIds: [String]
    ) {
        onQueueLocalCoreMLAnalysis?(activityId, photoIds)
        guard let activityId, !activityId.isEmpty, let faceAnalysisStore else { return }
        Task {
            await faceAnalysisStore.onPhotosImported(activityId: activityId)
        }
    }

    func importClassroomPhotosFilesWithFallback(
        fileURLs: [URL],
        requestedActivityId: String?
    ) async throws -> (photos: [MobileClassroomPhoto], resolvedActivityId: String?, didFallbackToUnassigned: Bool) {
        guard !fileURLs.isEmpty else {
            return ([], requestedActivityId, false)
        }

        do {
            let photos: [MobileClassroomPhoto]
            if let classPhotosStore {
                photos = try await classPhotosStore.importStagedPhotoFiles(
                    activityId: requestedActivityId,
                    fileURLs: fileURLs
                )
            } else if let client {
                let inputs = fileURLs.map { ImportMobileClassroomPhotoInput(sourcePath: $0.path, capturedAt: nil) }
                photos = try await client.importClassroomPhotos(activityId: requestedActivityId, files: inputs)
                recordLastUsedPhotoActivity(activityId: requestedActivityId)
                triggerLocalCoreMLAnalysisAfterImport(
                    activityId: requestedActivityId,
                    photoIds: photos.map(\.id)
                )
            } else {
                photos = []
            }
            return (photos, requestedActivityId, false)
        } catch let ffiError as CubbyFfiError {
            if case .NotFound = ffiError, requestedActivityId != nil {
                CubbyLog.ui.warning("Requested Activity not found during photo import; falling back to Unassigned")
                let photos: [MobileClassroomPhoto]
                if let classPhotosStore {
                    photos = try await classPhotosStore.importStagedPhotoFiles(
                        activityId: nil,
                        fileURLs: fileURLs
                    )
                } else if let client {
                    let inputs = fileURLs.map { ImportMobileClassroomPhotoInput(sourcePath: $0.path, capturedAt: nil) }
                    photos = try await client.importClassroomPhotos(activityId: nil, files: inputs)
                    triggerLocalCoreMLAnalysisAfterImport(
                        activityId: nil,
                        photoIds: photos.map(\.id)
                    )
                } else {
                    photos = []
                }
                return (photos, nil, true)
            }
            throw ffiError
        }
    }
}

#if canImport(Network)
private nonisolated final class NetworkMonitorBox: Sendable {
    private let monitor: NWPathMonitor
    private let queue: DispatchQueue

    init(onOfflineChanged: @escaping @Sendable (Bool) -> Void) {
        let monitor = NWPathMonitor()
        let queue = DispatchQueue(label: "com.cubby.ios.network-monitor")
        monitor.pathUpdateHandler = { path in
            onOfflineChanged(path.status != .satisfied)
        }
        monitor.start(queue: queue)
        self.monitor = monitor
        self.queue = queue
    }

    func cancel() {
        monitor.cancel()
    }

    deinit {
        monitor.cancel()
    }
}
#endif
