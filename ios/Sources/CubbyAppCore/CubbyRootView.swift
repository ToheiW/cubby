import CubbyClient
import CubbyGemini
import CubbySync
import SwiftUI

/// Root 5-tab SwiftUI Operate shell (`ADR-0016`, Phase 2):
/// - **Tab 1 — Plan** (default launch tab: `Timetable` | `Prep`)
/// - **Tab 2 — Class** (`Notes` | `Roster`)
/// - **Tab 3 — Gemini** (embedded MCP co-planner)
/// - **Tab 4 — Library** (English/CJK search, pinned **Inbox**, **Assets** / **Lessons** / **Themes**)
/// - **Tab 5 — Calendar** (Mon–Sun month grid, **Calendar Events**, checkable **Todos**)
///
/// Hosts persistent top-bar **Emerald Sync** pill + **Settings** trigger, compact classroom
/// `AudioMiniPlayerBar` docked cleanly above the tab bar, offline native Quick Look, and
/// `scenePhase`-gated Local Network peer discovery.
public struct CubbyRootView: View {
    @Environment(\.scenePhase) private var scenePhase
    @Bindable public var environment: CubbyAppEnvironment

    public init(environment: CubbyAppEnvironment) {
        self.environment = environment
    }

    public var body: some View {
        Group {
            switch environment.bootState {
            case .loading:
                VStack(spacing: 12) {
                    ProgressView()
                        .tint(CubbyTheme.emerald)
                    Text("Opening Cubby Vault…")
                        .font(.headline)
                        .foregroundStyle(.secondary)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(CubbyTheme.primaryBackground)

            case .ready:
                operateTabShell

            case .failed(let message):
                ContentUnavailableView(
                    "Vault Unavailable",
                    systemImage: "exclamationmark.triangle.fill",
                    description: Text(message)
                )
            }
        }
        .tint(CubbyTheme.emerald)
        .cubbyQuickLook(store: environment.quickLookStore, audio: environment.audioPlayerStore)
        .cubbyAssetShare(controller: environment.assetShareController)
        .sheet(
            isPresented: $environment.isSettingsSheetPresented,
            onDismiss: {
                environment.flushPendingPrintTargetAfterModalDismiss()
            }
        ) {
            if let syncStore = environment.syncStore {
                SyncSettingsSheetView(store: syncStore) {
                    if let classroomStorageStore = environment.classroomStorageStore {
                        ClassroomStorageSettingsSection(
                            store: classroomStorageStore,
                            syncStore: syncStore
                        )
                    }
                    PrintersSettingsSection(store: environment.printersSettingsStore)
                }
                .onDisappear {
                    Task { await environment.syncKeychainStatusAcrossStores() }
                }
            }
        }
        .sheet(item: $environment.presentedPrintTarget) { target in
            if let coordinator = environment.printCoordinator {
                PrintBatchSheetHost(target: target, coordinator: coordinator, environment: environment)
                    .id(target.id)
            }
        }
        .sheet(item: $environment.presentedReflectionDraft) { target in
            if let client = environment.client {
                LessonReflectionComposerSheet(
                    target: target,
                    client: client,
                    availableClasses: environment.classStore?.activeClasses ?? [],
                    onSaved: { _ in
                        environment.scheduleLiveRefresh()
                    },
                    onDeleted: { _ in
                        environment.scheduleLiveRefresh()
                    }
                )
            }
        }
        .sheet(
            item: Binding(
                get: { environment.activeQRPairingMode.map(RootQRSheetItem.init) },
                set: { environment.activeQRPairingMode = $0?.mode }
            ),
            onDismiss: {
                environment.flushPendingPrintTargetAfterModalDismiss()
            }
        ) { item in
            if let syncStore = environment.syncStore {
                QRPairingSheetView(store: syncStore, mode: item.mode)
            }
        }
        .sheet(
            item: $environment.presentedLesson,
            onDismiss: {
                environment.isLessonGeminiSheetPresented = false
                environment.syncGeminiPresentationMode()
                environment.flushPendingPrintTargetAfterModalDismiss()
            }
        ) { lessonTarget in
            if let client = environment.client {
                NavigationStack {
                    LessonDetailView(
                        lessonId: lessonTarget.lessonId,
                        slotContext: lessonTarget.slotContext,
                        client: client,
                        environment: environment,
                        showsDismissButton: true
                    )
                }
                .audioMiniPlayer(environment.audioPlayerStore)
                .tint(CubbyTheme.emerald)
            }
        }
        .sheet(
            item: Binding(
                get: { environment.presentedAssetId.map(IdentifiableStringID.init) },
                set: { environment.presentedAssetId = $0?.id }
            ),
            onDismiss: {
                environment.flushPendingPrintTargetAfterModalDismiss()
            }
        ) { assetItem in
            if let client = environment.client {
                NavigationStack {
                    AssetDetailView(
                        assetId: assetItem.id,
                        client: client,
                        environment: environment,
                        showsDismissButton: true
                    )
                }
                .audioMiniPlayer(environment.audioPlayerStore)
                .tint(CubbyTheme.emerald)
            }
        }
        .sheet(
            item: $environment.pendingIncomingPhotoBatch,
            onDismiss: {
                environment.cleanupOrphanedIncomingPhotoBatchIfNeeded()
            }
        ) { batch in
            IncomingPhotoRoutingSheet(environment: environment, batch: batch)
        }
        .onOpenURL { url in
            Task { await environment.handleIncomingOpenURL(url) }
        }
        .task {
            await environment.bootstrapIfNeeded()
            if scenePhase == .active {
                await environment.handleDidBecomeActive()
            }
        }
        .onChange(of: environment.selectedTab) { _, _ in
            #if canImport(UIKit)
            UIApplication.shared.sendAction(
                #selector(UIResponder.resignFirstResponder),
                to: nil,
                from: nil,
                for: nil
            )
            #endif
            environment.syncGeminiPresentationMode()
        }
        .onChange(of: environment.isLessonGeminiSheetPresented) { _, _ in
            environment.syncGeminiPresentationMode()
        }
        .onChange(of: environment.presentedLesson) { _, _ in
            environment.syncGeminiPresentationMode()
        }
        .onChange(of: scenePhase) { _, newPhase in
            switch newPhase {
            case .active:
                Task { await environment.handleDidBecomeActive() }
            case .background:
                environment.handleDidEnterBackground()
            case .inactive:
                break
            @unknown default:
                break
            }
        }
    }

    // MARK: - 5-Tab Operate UI

    private var operateTabShell: some View {
        TabView(selection: $environment.selectedTab) {
            planTab
                .tabItem {
                    Label(CubbyTab.plan.title, systemImage: CubbyTab.plan.systemImage)
                }
                .badge(environment.prepStore?.remainingBadgeCount ?? 0)
                .tag(CubbyTab.plan)

            classroomTab
                .tabItem {
                    Label(CubbyTab.classroom.title, systemImage: CubbyTab.classroom.systemImage)
                }
                .badge(environment.classStore?.unsortedBadgeCount ?? 0)
                .tag(CubbyTab.classroom)

            geminiTab
                .tabItem {
                    Label(CubbyTab.gemini.title, systemImage: CubbyTab.gemini.systemImage)
                }
                .tag(CubbyTab.gemini)

            libraryTab
                .tabItem {
                    Label(CubbyTab.library.title, systemImage: CubbyTab.library.systemImage)
                }
                .tag(CubbyTab.library)

            calendarTab
                .tabItem {
                    Label(CubbyTab.calendar.title, systemImage: CubbyTab.calendar.systemImage)
                }
                .tag(CubbyTab.calendar)
        }
        .overlay(alignment: .top) {
            if let geminiStore = environment.geminiStore,
               let banner = geminiStore.activeBanner,
               environment.presentedLesson == nil,
               environment.presentedAssetId == nil
            {
                GeminiGlobalBannerView(
                    banner: banner,
                    onAction: {
                        environment.handleOpenGeminiBanner(banner)
                    },
                    onDismiss: {
                        geminiStore.dismissBanner()
                    }
                )
                .transition(.move(edge: .top).combined(with: .opacity))
            }
        }
    }

    private var planTab: some View {
        NavigationStack {
            Group {
                if let timetableStore = environment.timetableStore,
                   let prepStore = environment.prepStore
                {
                    PlanTabView(
                        environment: environment,
                        timetableStore: timetableStore,
                        prepStore: prepStore
                    )
                } else {
                    ProgressView()
                }
            }
            .toolbar {
                trailingSyncAndSettingsToolbar
            }
        }
        .audioMiniPlayer(environment.audioPlayerStore)
    }

    private var classroomTab: some View {
        NavigationStack {
            ClassTabView(environment: environment)
                .toolbar {
                    trailingSyncAndSettingsToolbar
                }
        }
        .audioMiniPlayer(environment.audioPlayerStore)
    }

    private var geminiTab: some View {
        NavigationStack {
            Group {
                if let geminiStore = environment.geminiStore {
                    GeminiTabView(
                        store: geminiStore,
                        onOpenAppSettings: {
                            environment.isSettingsSheetPresented = true
                        },
                        onPrintAsset: { assetId in
                            environment.presentPrintBatch(for: .asset(assetId: assetId))
                        },
                        onPrintLocalPdf: { filePath, title in
                            environment.presentPrintBatch(
                                for: .localPdf(filePath: filePath, title: title)
                            )
                        },
                        onPreviewLocalPdf: { filePath, title, filename in
                            environment.previewLocalFileInQuickLook(
                                localFilePath: filePath,
                                title: title,
                                expectedFilename: filename
                            )
                        }
                    )
                    .id(ObjectIdentifier(geminiStore))
                } else {
                    ContentUnavailableView(
                        "Gemini Unavailable",
                        systemImage: "sparkles",
                        description: Text("Local chat storage could not be initialized.")
                    )
                }
            }
        }
        .audioMiniPlayer(environment.audioPlayerStore)
    }

    private var libraryTab: some View {
        NavigationStack {
            Group {
                if let libraryStore = environment.libraryStore {
                    LibraryTabView(store: libraryStore, environment: environment)
                } else {
                    ProgressView()
                }
            }
            .toolbar {
                trailingSyncAndSettingsToolbar
            }
        }
        .audioMiniPlayer(environment.audioPlayerStore)
    }

    private var calendarTab: some View {
        NavigationStack {
            Group {
                if let calendarStore = environment.calendarStore {
                    CalendarTabView(store: calendarStore)
                } else {
                    ProgressView()
                }
            }
            .toolbar {
                trailingSyncAndSettingsToolbar
            }
        }
        .audioMiniPlayer(environment.audioPlayerStore)
    }

    // MARK: - Persistent Top-Bar Emerald Sync Pill & Settings Trigger

    @ToolbarContentBuilder
    private var trailingSyncAndSettingsToolbar: some ToolbarContent {
        #if os(iOS)
        ToolbarItemGroup(placement: .topBarTrailing) {
            syncAndSettingsButtons
        }
        #else
        ToolbarItemGroup(placement: .automatic) {
            syncAndSettingsButtons
        }
        #endif
    }

    @ToolbarContentBuilder
    private var leadingSyncAndSettingsToolbar: some ToolbarContent {
        #if os(iOS)
        ToolbarItemGroup(placement: .topBarLeading) {
            syncAndSettingsButtons
        }
        #else
        ToolbarItemGroup(placement: .navigation) {
            syncAndSettingsButtons
        }
        #endif
    }

    @ViewBuilder
    private var syncAndSettingsButtons: some View {
        if let syncStore = environment.syncStore {
            EmeraldSyncPillView(
                store: syncStore,
                onOpenPairing: {
                    environment.activeQRPairingMode = syncStore.isPaired
                        ? .schoolWiFiReconnect
                        : .initialPairing
                },
                onOpenSettings: {
                    environment.isSettingsSheetPresented = true
                }
            )
            .accessibilityIdentifier("cubby.toolbar.syncPill")
        }

        Button {
            environment.isSettingsSheetPresented = true
        } label: {
            Image(systemName: "gearshape")
                .font(.body)
        }
        .accessibilityLabel("Settings")
        .accessibilityIdentifier("cubby.toolbar.settings")
    }
}

struct PrintBatchSheetHost: View {
    @State private var store: PrintBatchStore
    let environment: CubbyAppEnvironment

    init(
        target: MobilePrintBatchTarget,
        coordinator: MobilePrintCoordinator,
        environment: CubbyAppEnvironment
    ) {
        self._store = State(
            initialValue: environment.makePrintBatchStore(for: target, coordinator: coordinator)
        )
        self.environment = environment
    }

    var body: some View {
        PrintBatchSheetView(
            store: store,
            onQuickLook: { localFilePath, title, expectedFilename in
                if case .localPdf = store.target {
                    environment.previewLocalFileInQuickLook(
                        localFilePath: localFilePath,
                        title: title,
                        expectedFilename: expectedFilename
                    )
                } else {
                    environment.previewFileInQuickLook(
                        localFilePath: localFilePath,
                        title: title,
                        expectedFilename: expectedFilename
                    )
                }
            }
        )
    }
}

private struct IdentifiableStringID: Identifiable {
    let id: String
}

private struct RootQRSheetItem: Identifiable {
    let mode: QRPairingSheetMode
    var id: String {
        switch mode {
        case .initialPairing: "initialPairing"
        case .schoolWiFiReconnect: "schoolWiFiReconnect"
        }
    }
}
