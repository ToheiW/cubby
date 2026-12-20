import CubbyClient
import SwiftUI

#if canImport(PhotosUI)
import PhotosUI
#endif
#if canImport(UIKit)
import UIKit
#elseif canImport(AppKit)
import AppKit
#endif

/// Native SwiftUI **Gemini** co-planner tab & contextual Lesson sheet (`ADR-0016`).
public struct GeminiTabView: View {
    enum FocusedField: Hashable {
        case composer
        case apiKeySetup
    }

    @Bindable var store: GeminiStore
    private let isSheetPresentation: Bool
    private let onDismissSheet: (() -> Void)?
    private let onOpenAppSettings: (() -> Void)?
    private let onPrintAsset: ((String) -> Void)?
    private let onPrintLocalPdf: ((_ filePath: String, _ title: String) -> Void)?
    private let onPreviewLocalPdf: ((_ filePath: String, _ title: String, _ filename: String?) -> Void)?
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @FocusState var focusedField: FocusedField?

    @AppStorage("geminiPDFAlerts") private var pdfAlerts = false
    @State private var showModels = false
    @State private var showThreadsSheet = false
    @State private var showRecentMaterialsSheet = false
    @State private var pendingRecentMaterialAction: RecentMaterialDismissAction?
    @State private var showAPIKeySheet = false
    @State private var isReplacingKeyInSettings = false
    @State var apiKeyDraft = ""
    @State var apiKeyError: String?
    @State var isVerifyingKey = false
    @State private var showRemoveKeyConfirmation = false
    @State private var photoLoadError: String?
    @State private var threadSearchText = ""
    @State private var pendingDeleteThread: GeminiChatThread?
    @State private var copiedMessageId: String?

    #if canImport(PhotosUI)
    @State var selectedPhotoItem: PhotosPickerItem?
    #endif

    public init(
        store: GeminiStore,
        isSheetPresentation: Bool = false,
        onDismissSheet: (() -> Void)? = nil,
        onOpenAppSettings: (() -> Void)? = nil,
        onPrintAsset: ((String) -> Void)? = nil,
        onPrintLocalPdf: ((_ filePath: String, _ title: String) -> Void)? = nil,
        onPreviewLocalPdf: ((_ filePath: String, _ title: String, _ filename: String?) -> Void)? = nil
    ) {
        self.store = store
        self.isSheetPresentation = isSheetPresentation
        self.onDismissSheet = onDismissSheet
        self.onOpenAppSettings = onOpenAppSettings
        self.onPrintAsset = onPrintAsset
        self.onPrintLocalPdf = onPrintLocalPdf
        self.onPreviewLocalPdf = onPreviewLocalPdf
    }

    @ViewBuilder private var pdfAlertSetting: some View {
        #if os(iOS)
        Toggle("Notify when PDFs are ready", isOn: Binding(
            get: { pdfAlerts },
            set: { enabled in
                if enabled { Task { pdfAlerts = await GeminiBackground.enableAlerts() } }
                else { pdfAlerts = false }
            }
        ))
        #endif
    }

    public var body: some View {
        VStack(spacing: 0) {
            if !store.hasConfiguredAPIKey {
                apiKeySetupView
            } else {
                conversationBody
                Divider()
                if store.modelUnavailable {
                    modelUnavailableBanner
                } else if case .failed(let failure) = store.turnState {
                    failureBanner(failure)
                } else if let photoLoadError {
                    photoErrorBanner(photoLoadError)
                } else if store.isOffline {
                    offlineStatusBanner
                }
                composerBar
            }
        }
        .background(CubbyGeminiTheme.primaryBackground)
        .tint(CubbyGeminiTheme.accent)
        .navigationTitle(navigationTitleText)
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
        .toolbar {
            if isSheetPresentation {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Done") {
                        dismissKeyboard()
                        onDismissSheet?()
                    }
                    .accessibilityIdentifier("cubby.gemini.sheet.done")
                }

                if store.hasConfiguredAPIKey {
                    ToolbarItem(placement: .automatic) {
                        sheetModelAudienceMenu
                    }
                }
            } else {
                #if os(iOS)
                ToolbarItem(placement: .principal) {
                    Color.clear
                        .frame(width: 1, height: 1)
                        .accessibilityHidden(true)
                }
                tabLeadingTitleToolbarItem
                #endif

                ToolbarItemGroup(placement: .automatic) {
                    if store.hasConfiguredAPIKey || !store.recentMaterials.isEmpty {
                        Button {
                            CubbyGeminiTheme.triggerLightImpactHaptic()
                            dismissKeyboard()
                            showRecentMaterialsSheet = true
                        } label: {
                            Label("Recent Materials", systemImage: "doc.on.doc")
                        }
                        .frame(minWidth: 44, minHeight: 44)
                        .accessibilityLabel("Recent Materials")
                        .accessibilityIdentifier("cubby.gemini.recentMaterialsButton")
                    }

                    if store.hasConfiguredAPIKey {
                        Button {
                            CubbyGeminiTheme.triggerLightImpactHaptic()
                            dismissKeyboard()
                            Task { _ = await store.openGeneralDraft() }
                        } label: {
                            Label("New Chat", systemImage: "square.and.pencil")
                        }
                        .frame(minWidth: 44, minHeight: 44)
                        .accessibilityLabel("Start new chat")
                    }

                    tabOverflowMenu
                }
            }
        }
        .sheet(isPresented: $showModels) {
            GeminiModelPicker(store: store)
        }
        .sheet(isPresented: $showThreadsSheet) {
            threadHistorySheet
        }
        .sheet(isPresented: $showRecentMaterialsSheet, onDismiss: handleRecentMaterialDismissAction) {
            RecentMaterialsSheet(
                store: store,
                canPreview: onPreviewLocalPdf != nil,
                canPrint: onPrintLocalPdf != nil,
                onDismissWithAction: { action in
                    pendingRecentMaterialAction = action
                    showRecentMaterialsSheet = false
                }
            )
        }
        .sheet(isPresented: $showAPIKeySheet) {
            apiKeyManagementSheet
        }
        .geminiActiveRequestConflict(
            store: store,
            handlesConflict: { conflict in
                guard !isSheetPresentation else { return false }
                switch conflict.pendingDestination {
                case .generalNewChat, .classroomTriage, .classPulseRefresh, .selectThread:
                    return true
                case .contextualNewChat:
                    return false
                }
            },
            onReturnToActive: {},
            onContinueAfterCancel: { _ in }
        )
        .onDisappear {
            dismissKeyboard()
        }
        .task {
            if !store.isLoaded {
                await store.load()
            } else {
                await store.refreshRecentMaterials()
            }
        }
        .task(id: store.isLoaded ? store.modelKeyRevision : nil) {
            if store.isLoaded, store.hasConfiguredAPIKey { await store.refreshModels() }
        }
        #if canImport(PhotosUI)
        .onChange(of: selectedPhotoItem) { _, newItem in
            guard let newItem else { return }
            Task {
                await loadPickedPhoto(newItem)
            }
        }
        #endif
    }

    // MARK: - Unified Navigation Chrome

    #if os(iOS)
    @ToolbarContentBuilder
    private var tabLeadingTitleToolbarItem: some ToolbarContent {
        if #available(iOS 26.0, *) {
            if store.hasConfiguredAPIKey {
                ToolbarItem(placement: .topBarLeading) {
                    chatsDrawerButton
                }
                ToolbarItem(placement: .topBarLeading) {
                    topLeadingModelButton
                }
                .sharedBackgroundVisibility(.hidden)
            }
        } else {
            if store.hasConfiguredAPIKey {
                ToolbarItem(placement: .topBarLeading) {
                    HStack(spacing: 8) {
                        chatsDrawerButton
                        topLeadingModelButton
                    }
                }
            }
        }
    }

    private var chatsDrawerButton: some View {
        Button {
            CubbyGeminiTheme.triggerLightImpactHaptic()
            dismissKeyboard()
            threadSearchText = ""
            showThreadsSheet = true
        } label: {
            VStack(spacing: 5) {
                Capsule()
                    .frame(width: 16, height: 2)
                Capsule()
                    .frame(width: 16, height: 2)
            }
            .foregroundStyle(.primary)
            .frame(minWidth: 36, minHeight: 36)
            .contentShape(Rectangle())
        }
        .accessibilityLabel("Planning Chats")
        .accessibilityIdentifier("cubby.gemini.chatsButton")
    }

    private var topLeadingModelButton: some View {
        Button {
            CubbyGeminiTheme.triggerSelectionHaptic()
            dismissKeyboard()
            showModels = true
        } label: {
            HStack(spacing: 4) {
                Text(store.modelTitle)
                    .foregroundStyle(.primary)
                    .lineLimit(1)
                    .fixedSize()
                Image(systemName: "chevron.down")
                    .font(.caption2.weight(.bold))
                    .foregroundStyle(.secondary)
            }
            .font(.subheadline.weight(.semibold))
            .fixedSize()
            .frame(minHeight: 44)
        }
        .buttonStyle(.plain)
        .disabled(!store.canChangeModel)
        .accessibilityLabel("Model \(store.modelTitle)")
        .accessibilityIdentifier("cubby.gemini.model")
    }
    #endif

    private var tabOverflowMenu: some View {
        Menu {
            if store.hasConfiguredAPIKey {
                Section("Conversation") {
                    pdfAlertSetting
                    Button {
                        dismissKeyboard()
                        threadSearchText = ""
                        showThreadsSheet = true
                    } label: {
                        Label("Planning Chats", systemImage: "clock.arrow.circlepath")
                    }

                    Button {
                        dismissKeyboard()
                        showRecentMaterialsSheet = true
                    } label: {
                        Label("Recent Materials", systemImage: "doc.on.doc")
                    }
                    .accessibilityIdentifier("cubby.gemini.menu.recentMaterials")

                    Button {
                        dismissKeyboard()
                        showModels = true
                    } label: {
                        Label("Model · \(store.modelTitle)", systemImage: "sparkles")
                    }
                    .disabled(!store.canChangeModel)

                    Picker("Thinking", selection: Binding(
                        get: { store.thinkingLevel },
                        set: { level in
                            CubbyGeminiTheme.triggerSelectionHaptic()
                            Task { await store.selectThinkingLevel(level) }
                        }
                    )) {
                        ForEach(GeminiThinkingLevel.allCases, id: \.self) { level in
                            Text(level.label).tag(level)
                        }
                    }
                    .disabled(!store.canChangeModel)

                    Toggle(isOn: Binding(
                        get: { store.preferLocalHTMLPDF },
                        set: { enabled in
                            CubbyGeminiTheme.triggerSelectionHaptic()
                            Task { await store.setPreferLocalHTMLPDF(enabled) }
                        }
                    )) {
                        Label("HTML-First Local PDF", systemImage: "doc.plaintext")
                    }
                    .disabled(!store.canChangeModel)

                    Picker("Audience", selection: Binding(
                        get: { store.audience },
                        set: { selection in
                            CubbyGeminiTheme.triggerSelectionHaptic()
                            Task { await store.selectAudience(selection) }
                        }
                    )) {
                        ForEach(GeminiAudience.allCases, id: \.self) { profile in
                            Text(profile.label).tag(profile)
                        }
                    }
                    .disabled(!store.canChangeModel)
                }
            } else if !store.recentMaterials.isEmpty {
                Section("Materials") {
                    Button {
                        dismissKeyboard()
                        showRecentMaterialsSheet = true
                    } label: {
                        Label("Recent Materials", systemImage: "doc.on.doc")
                    }
                    .accessibilityIdentifier("cubby.gemini.menu.recentMaterials")
                }
            }

            Section("Settings") {
                Button {
                    dismissKeyboard()
                    apiKeyDraft = ""
                    apiKeyError = nil
                    isReplacingKeyInSettings = false
                    showAPIKeySheet = true
                } label: {
                    Label("Gemini Settings", systemImage: "key")
                }

                if let onOpenAppSettings {
                    Button {
                        dismissKeyboard()
                        onOpenAppSettings()
                    } label: {
                        Label("Sync & App Settings", systemImage: "gearshape")
                    }
                }
            }
        } label: {
            Label("More", systemImage: "ellipsis")
                .frame(minWidth: 44, minHeight: 44)
        }
        .accessibilityLabel("Chats and settings")
        .accessibilityIdentifier("cubby.gemini.moreMenu")
    }

    private var sheetModelAudienceMenu: some View {
        Menu {
            pdfAlertSetting
            Button {
                dismissKeyboard()
                showModels = true
            } label: {
                Label("Choose Model (\(store.modelTitle))", systemImage: "sparkles")
            }
            .disabled(!store.canChangeModel)

            Section("Thinking & PDF") {
                Picker("Thinking", selection: Binding(
                    get: { store.thinkingLevel },
                    set: { level in
                        CubbyGeminiTheme.triggerSelectionHaptic()
                        Task { await store.selectThinkingLevel(level) }
                    }
                )) {
                    ForEach(GeminiThinkingLevel.allCases, id: \.self) { level in
                        Text(level.label).tag(level)
                    }
                }
                .disabled(!store.canChangeModel)

                Toggle(isOn: Binding(
                    get: { store.preferLocalHTMLPDF },
                    set: { enabled in
                        CubbyGeminiTheme.triggerSelectionHaptic()
                        Task { await store.setPreferLocalHTMLPDF(enabled) }
                    }
                )) {
                    Label("HTML-First Local PDF", systemImage: "doc.plaintext")
                }
                .disabled(!store.canChangeModel)
            }

            Section("Audience") {
                Picker("Audience", selection: Binding(
                    get: { store.audience },
                    set: { selection in
                        CubbyGeminiTheme.triggerSelectionHaptic()
                        Task { await store.selectAudience(selection) }
                    }
                )) {
                    ForEach(GeminiAudience.allCases, id: \.self) { profile in
                        Text(profile.label).tag(profile)
                    }
                }
                .disabled(!store.canChangeModel)
            }
        } label: {
            HStack(spacing: 4) {
                Text(store.modelTitle)
                    .font(.subheadline.weight(.semibold))
                    .lineLimit(1)
                Image(systemName: "chevron.down")
                    .font(.caption2.weight(.bold))
            }
            .frame(minHeight: 44)
        }
        .accessibilityLabel("Model \(store.modelTitle) and Audience \(store.audience.label)")
        .accessibilityIdentifier("cubby.gemini.audience")
    }

    // MARK: - Conversation Feed

    private var conversationBody: some View {
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 16) {
                    if store.messages.isEmpty {
                        emptyConversationPrompt
                    }

                    ForEach(store.messages) { message in
                        let isLatestAssistant = message.id == store.messages.last(where: { $0.role == .model })?.id
                        GeminiMessageRow(
                            store: store,
                            message: message,
                            isLatestAssistant: isLatestAssistant,
                            isCopied: copiedMessageId == message.id,
                            reduceMotion: reduceMotion,
                            onSelectCard: { card in
                                dismissKeyboard()
                                store.openResultCard(card)
                            },
                            onCopyText: { text in
                                copyToClipboard(text, messageId: message.id)
                            },
                            onPrintAsset: onPrintAsset.map { handler in
                                { assetId in
                                    dismissKeyboard()
                                    handler(assetId)
                                }
                            },
                            onPrintLocalPdf: onPrintLocalPdf.map { handler in
                                { filePath, title in
                                    dismissKeyboard()
                                    handler(filePath, title)
                                }
                            },
                            onPreviewLocalPdf: onPreviewLocalPdf.map { handler in
                                { filePath, title, filename in
                                    dismissKeyboard()
                                    handler(filePath, title, filename)
                                }
                            },
                            onCreatePdf: { messageId in
                                dismissKeyboard()
                                Task { await store.createPDFFromMessage(messageId: messageId) }
                            }
                        )
                        .id(message.id)
                    }

                    if case .executingTool(let activity) = store.turnState {
                        HStack(spacing: 8) {
                            ProgressView()
                                .controlSize(.small)
                            Text(store.progressText ?? activity.displayLabel)
                                .font(.footnote)
                                .foregroundStyle(.secondary)
                        }
                        .padding(.horizontal, 12)
                        .padding(.vertical, 8)
                        .background(CubbyGeminiTheme.secondaryBackground, in: Capsule())
                        .id("active-tool-status")
                    }

                    if case .streaming = store.turnState {
                        HStack(spacing: 8) {
                            ProgressView()
                                .controlSize(.small)
                            Text(store.progressText ?? "Thinking…")
                                .font(.footnote)
                                .foregroundStyle(.secondary)
                        }
                        .padding(.horizontal, 12)
                        .padding(.vertical, 6)
                        .id("streaming-status")
                    }

                    if case .awaitingConfirmation(let pending) = store.turnState {
                        if pending.toolName == "submit_print_batch" || pending.printPreview != nil {
                            GeminiPrintConfirmationCard(
                                pending: pending,
                                onCancel: {
                                    CubbyGeminiTheme.triggerLightImpactHaptic()
                                    Task { await store.cancelPendingToolCall() }
                                },
                                onConfirm: {
                                    CubbyGeminiTheme.triggerSuccessHaptic()
                                    Task { await store.confirmPendingToolCall() }
                                }
                            )
                            .id("destructive-confirmation-card")
                        } else {
                            DestructiveConfirmationCard(
                                pending: pending,
                                onCancel: {
                                    CubbyGeminiTheme.triggerLightImpactHaptic()
                                    Task { await store.cancelPendingToolCall() }
                                },
                                onConfirm: {
                                    CubbyGeminiTheme.triggerLightImpactHaptic()
                                    Task { await store.confirmPendingToolCall() }
                                }
                            )
                            .id("destructive-confirmation-card")
                        }
                    }
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 16)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .contentShape(Rectangle())
            .onTapGesture {
                dismissKeyboard()
            }
            .scrollDismissesKeyboard(.immediately)
            .scrollBounceBehavior(.always, axes: .vertical)
            .onChange(of: store.messages.count) { _, _ in
                scrollToBottom(proxy: proxy)
            }
            .onChange(of: store.messages.last?.text.count ?? 0) { _, _ in
                if case .streaming = store.turnState {
                    scrollToBottom(proxy: proxy)
                }
            }
            .onChange(of: store.turnState) { _, _ in
                scrollToBottom(proxy: proxy)
            }
        }
    }

    private var emptyConversationPrompt: some View {
        VStack(alignment: .leading, spacing: 16) {
            if let ctx = store.planningContext, !store.isContextRemoved {
                VStack(alignment: .leading, spacing: 6) {
                    Text("Plan for \(ctx.lessonTitle)")
                        .font(.title3.weight(.bold))
                        .foregroundStyle(.primary)

                    Text(
                        "Draft printable A4 resources, quick activities, or adaptations grounded in this Lesson and its linked Assets."
                    )
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                }

                if !store.isBusy && !isAwaitingConfirmation {
                    PlanningShortcutsStripView { shortcut in
                        store.applyShortcut(shortcut)
                        focusedField = .composer
                    }
                }
            } else {
                VStack(alignment: .leading, spacing: 6) {
                    Text("Ready to plan")
                        .font(.title3.weight(.bold))
                        .foregroundStyle(.primary)

                    Text(
                        "Search your Vault, check your Timetable and Prep Checklist, or draft printable A4 worksheets."
                    )
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                }

                if !store.isBusy && !isAwaitingConfirmation {
                    VStack(alignment: .leading, spacing: 8) {
                        ForEach(GeneralPlanningStarter.defaults) { starter in
                            Button {
                                CubbyGeminiTheme.triggerSelectionHaptic()
                                store.draftText = starter.prompt
                                focusedField = .composer
                            } label: {
                                HStack(spacing: 10) {
                                    Image(systemName: starter.systemImage)
                                        .font(.subheadline.weight(.medium))
                                        .foregroundStyle(CubbyGeminiTheme.accent)
                                        .frame(width: 22)
                                    Text(starter.title)
                                        .font(.subheadline.weight(.medium))
                                        .foregroundStyle(.primary)
                                    Spacer(minLength: 0)
                                }
                                .padding(.horizontal, 14)
                                .frame(minHeight: 44)
                                .background(
                                    CubbyGeminiTheme.secondaryBackground,
                                    in: RoundedRectangle(cornerRadius: 12, style: .continuous)
                                )
                                .overlay(
                                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                                        .stroke(Color.secondary.opacity(0.18), lineWidth: 1)
                                )
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .accessibilityIdentifier("cubby.gemini.starter.\(starter.id)")
                        }
                    }
                }
            }
        }
        .padding(.vertical, 12)
    }

    // MARK: - Inline Non-Destructive Banners

    private var modelUnavailableBanner: some View {
        HStack(spacing: 12) {
            Image(systemName: "exclamationmark.triangle.fill")
                .foregroundStyle(.orange)
                .accessibilityHidden(true)

            Text("\(store.modelTitle) isn't available for this key.")
                .font(.footnote.weight(.medium))
                .foregroundStyle(.primary)
                .frame(maxWidth: .infinity, alignment: .leading)

            Button("Choose Model") {
                dismissKeyboard()
                showModels = true
            }
            .font(.footnote.weight(.semibold))
            .frame(minHeight: 44)
            .disabled(!store.canChangeModel)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 6)
        .background(Color.orange.opacity(0.14))
    }

    private func failureBanner(_ failure: GeminiFailure) -> some View {
        HStack(alignment: .center, spacing: 12) {
            Image(systemName: failure.isOffline ? "wifi.slash" : "exclamationmark.circle")
                .foregroundStyle(failure.isOffline ? .orange : .red)
                .accessibilityHidden(true)

            Text(failure.message)
                .font(.footnote)
                .foregroundStyle(.primary)
                .frame(maxWidth: .infinity, alignment: .leading)

            if failure.isUnauthorized {
                Button("Update Key") {
                    dismissKeyboard()
                    apiKeyDraft = ""
                    apiKeyError = nil
                    isReplacingKeyInSettings = true
                    showAPIKeySheet = true
                }
                .font(.footnote.weight(.semibold))
                .frame(minWidth: 44, minHeight: 44)
            } else if failure.isRetryable {
                Button("Retry") {
                    CubbyGeminiTheme.triggerLightImpactHaptic()
                    dismissKeyboard()
                    Task { await store.retryLastTurn() }
                }
                .font(.footnote.weight(.semibold))
                .frame(minWidth: 44, minHeight: 44)
            }

            Button {
                store.dismissFailureBanner()
            } label: {
                Image(systemName: "xmark")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(.secondary)
            }
            .frame(minWidth: 44, minHeight: 44)
            .accessibilityLabel("Dismiss error")
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .background(CubbyGeminiTheme.secondaryBackground)
    }

    private func photoErrorBanner(_ message: String) -> some View {
        HStack(spacing: 10) {
            Image(systemName: "photo.badge.exclamationmark")
                .foregroundStyle(.orange)
                .accessibilityHidden(true)

            Text(message)
                .font(.footnote)
                .foregroundStyle(.primary)
                .frame(maxWidth: .infinity, alignment: .leading)

            Button {
                photoLoadError = nil
            } label: {
                Image(systemName: "xmark")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(.secondary)
            }
            .frame(minWidth: 44, minHeight: 44)
            .accessibilityLabel("Dismiss photo error")
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 6)
        .background(Color.orange.opacity(0.14))
    }

    private var offlineStatusBanner: some View {
        HStack(spacing: 8) {
            Image(systemName: "wifi.slash")
                .font(.footnote)
                .foregroundStyle(.orange)
                .accessibilityHidden(true)
            Text("Offline — keep editing your draft. Saved PDFs stay printable offline.")
                .font(.caption)
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .background(CubbyGeminiTheme.secondaryBackground)
        .accessibilityIdentifier("cubby.gemini.offlineBanner")
    }

    // MARK: - Sheets

    private var filteredThreads: [GeminiChatThread] {
        let query = threadSearchText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty else { return store.threads }
        return store.threads.filter { $0.title.localizedCaseInsensitiveContains(query) }
    }

    private var threadHistorySheet: some View {
        NavigationStack {
            List {
                if filteredThreads.isEmpty {
                    ContentUnavailableView(
                        threadSearchText.isEmpty ? "No Chats Yet" : "No Matching Chats",
                        systemImage: "bubble.left.and.bubble.right",
                        description: Text(
                            threadSearchText.isEmpty
                                ? "Your Planning Chats stay private on this iPhone."
                                : "Try a different search term."
                        )
                    )
                } else {
                    ForEach(filteredThreads) { thread in
                        Button {
                            showThreadsSheet = false
                            Task { _ = await store.requestSelectThread(thread.id) }
                        } label: {
                            HStack {
                                VStack(alignment: .leading, spacing: 4) {
                                    Text(thread.title)
                                        .font(.body.weight(.medium))
                                        .foregroundStyle(.primary)
                                        .lineLimit(1)
                                    HStack(spacing: 6) {
                                        Text(thread.updatedAt, style: .relative)
                                        if thread.messageCount > 0 {
                                            Text("· \(thread.messageCount) \(thread.messageCount == 1 ? "message" : "messages")")
                                        }
                                    }
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                                }
                                Spacer()
                                if thread.id == store.activeThreadId {
                                    Image(systemName: "checkmark")
                                        .foregroundStyle(CubbyGeminiTheme.accent)
                                }
                            }
                            .frame(minHeight: 44)
                        }
                    }
                    .onDelete { offsets in
                        let threadsToDelete = offsets.map { filteredThreads[$0] }
                        Task {
                            for thread in threadsToDelete {
                                if await store.hasUnsavedPreviews(inThreadId: thread.id) {
                                    pendingDeleteThread = thread
                                } else {
                                    await store.deleteThread(thread.id)
                                }
                            }
                        }
                    }
                }
            }
            .searchable(text: $threadSearchText, prompt: "Search Planning Chats")
            .navigationTitle("Planning Chats")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Done") { showThreadsSheet = false }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("New") {
                        showThreadsSheet = false
                        Task { _ = await store.openGeneralDraft() }
                    }
                }
            }
            .confirmationDialog(
                "Delete Chat & Unsaved PDF?",
                isPresented: Binding(
                    get: { pendingDeleteThread != nil },
                    set: { if !$0 { pendingDeleteThread = nil } }
                ),
                titleVisibility: .visible,
                presenting: pendingDeleteThread
            ) { thread in
                Button("Delete Chat & Preview", role: .destructive) {
                    pendingDeleteThread = nil
                    Task { await store.deleteThread(thread.id) }
                }
                Button("Cancel", role: .cancel) {
                    pendingDeleteThread = nil
                }
            } message: { thread in
                Text(
                    "\"\(thread.title)\" contains unsaved Temporary Preview PDFs that will be permanently deleted."
                )
            }
        }
        .tint(CubbyGeminiTheme.accent)
    }

    private var apiKeyManagementSheet: some View {
        NavigationStack {
            Form {
                Section("Planning Profiles") {
                    NavigationLink {
                        GeminiAudienceSettings(store: store)
                    } label: {
                        HStack {
                            Label("Audience Profiles", systemImage: "person.2")
                            Spacer()
                            Text(store.audience.title)
                                .foregroundStyle(.secondary)
                        }
                    }
                    .disabled(!store.isLoaded)
                }

                Section {
                    if store.hasConfiguredAPIKey && !isReplacingKeyInSettings {
                        HStack {
                            VStack(alignment: .leading, spacing: 3) {
                                Label("API Key Connected", systemImage: "checkmark.circle.fill")
                                    .font(.subheadline.weight(.semibold))
                                    .foregroundStyle(.primary)
                                Text(store.maskedAPIKeyHint ?? "Saved on this iPhone")
                                    .font(.caption)
                                    .monospacedDigit()
                                    .foregroundStyle(.secondary)
                            }
                            Spacer()
                            Button("Replace") {
                                apiKeyDraft = ""
                                apiKeyError = nil
                                isReplacingKeyInSettings = true
                            }
                            .frame(minHeight: 44)
                        }
                    } else {
                        HStack(spacing: 8) {
                            SecureField("Paste Gemini API key", text: $apiKeyDraft)
                                .frame(minHeight: 44)
                            Button("Paste") {
                                pasteFromClipboard()
                            }
                            .frame(minHeight: 44)
                        }
                        if let apiKeyError {
                            Text(apiKeyError)
                                .font(.footnote)
                                .foregroundStyle(.red)
                        }
                    }
                } header: {
                    Text("Gemini API Key")
                } footer: {
                    Text("Stored privately on this iPhone only — never synced into your MacBook Vault.")
                }

                if store.hasConfiguredAPIKey {
                    Section {
                        Button("Remove Saved Key", role: .destructive) {
                            showRemoveKeyConfirmation = true
                        }
                        .frame(maxWidth: .infinity, minHeight: 44)
                    }
                }
            }
            .navigationTitle("Gemini Settings")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(isReplacingKeyInSettings && !apiKeyDraft.isEmpty ? "Cancel" : "Done") {
                        showAPIKeySheet = false
                    }
                }
                if !store.hasConfiguredAPIKey || isReplacingKeyInSettings {
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Save") {
                            if saveDraftAPIKey() {
                                isReplacingKeyInSettings = false
                                showAPIKeySheet = false
                            }
                        }
                        .disabled(apiKeyDraft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    }
                }
            }
            .confirmationDialog(
                "Remove Gemini API Key?",
                isPresented: $showRemoveKeyConfirmation,
                titleVisibility: .visible
            ) {
                Button("Remove API Key", role: .destructive) {
                    do {
                        try store.clearAPIKey()
                        showAPIKeySheet = false
                    } catch {
                        apiKeyError = "Couldn't remove the saved API key. Please try again."
                    }
                }
                Button("Cancel", role: .cancel) {}
            } message: {
                Text("Your saved key will be removed from this iPhone. Existing Planning Chats stay on device.")
            }
        }
        .tint(CubbyGeminiTheme.accent)
    }

    // MARK: - Helpers

    private var navigationTitleText: String {
        isSheetPresentation ? "Ask Cubby" : "Cubby"
    }

    private func handleRecentMaterialDismissAction() {
        guard let action = pendingRecentMaterialAction else { return }
        pendingRecentMaterialAction = nil
        switch action {
        case .preview(let filePath, let title, let filename):
            onPreviewLocalPdf?(filePath, title, filename)
        case .printPdf(let filePath, let title):
            onPrintLocalPdf?(filePath, title)
        case .openChat(let threadId):
            Task { _ = await store.requestSelectThread(threadId) }
        }
    }

    func dismissKeyboard() {
        focusedField = nil
        #if canImport(UIKit)
        UIApplication.shared.sendAction(
            #selector(UIResponder.resignFirstResponder),
            to: nil,
            from: nil,
            for: nil
        )
        #endif
    }

    var isAwaitingConfirmation: Bool {
        if case .awaitingConfirmation = store.turnState {
            return true
        }
        return false
    }

    func pasteFromClipboard() {
        #if canImport(UIKit)
        if let pasted = UIPasteboard.general.string {
            apiKeyDraft = pasted.trimmingCharacters(in: .whitespacesAndNewlines)
            apiKeyError = nil
            CubbyGeminiTheme.triggerSelectionHaptic()
        }
        #elseif canImport(AppKit)
        if let pasted = NSPasteboard.general.string(forType: .string) {
            apiKeyDraft = pasted.trimmingCharacters(in: .whitespacesAndNewlines)
            apiKeyError = nil
        }
        #endif
    }

    private func copyToClipboard(_ text: String, messageId: String) {
        #if canImport(UIKit)
        UIPasteboard.general.string = text
        #elseif canImport(AppKit)
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        #endif
        CubbyGeminiTheme.triggerLightImpactHaptic()
        copiedMessageId = messageId
        Task {
            try? await Task.sleep(for: .seconds(1.8))
            if copiedMessageId == messageId {
                copiedMessageId = nil
            }
        }
    }

    @discardableResult
    private func saveDraftAPIKey() -> Bool {
        do {
            try store.saveAPIKey(apiKeyDraft)
            apiKeyDraft = ""
            apiKeyError = nil
            CubbyGeminiTheme.triggerSuccessHaptic()
            dismissKeyboard()
            return true
        } catch {
            apiKeyError = "Couldn't save your API key on this iPhone. Please check the key and try again."
            return false
        }
    }

    func saveAndVerifyDraftAPIKey() {
        isVerifyingKey = true
        apiKeyError = nil
        Task {
            defer { isVerifyingKey = false }
            guard saveDraftAPIKey() else { return }
            await store.refreshModels()
        }
    }

    private func scrollToBottom(proxy: ScrollViewProxy) {
        let targetId: String? = switch store.turnState {
        case .awaitingConfirmation:
            "destructive-confirmation-card"
        case .executingTool:
            "active-tool-status"
        case .streaming:
            "streaming-status"
        case .idle, .failed:
            store.messages.last?.id
        }
        guard let targetId else { return }
        if reduceMotion {
            proxy.scrollTo(targetId, anchor: .bottom)
        } else {
            withAnimation(.easeOut(duration: 0.2)) {
                proxy.scrollTo(targetId, anchor: .bottom)
            }
        }
    }

    #if canImport(PhotosUI)
    private func loadPickedPhoto(_ item: PhotosPickerItem) async {
        defer { selectedPhotoItem = nil }
        photoLoadError = nil
        guard let data = try? await item.loadTransferable(type: Data.self), !data.isEmpty else {
            photoLoadError = "Couldn't load that photo. If it's stored in iCloud, try again when connected."
            return
        }
        let mimeType: String
        let ext: String
        if let type = item.supportedContentTypes.first,
            let preferredMime = type.preferredMIMEType
        {
            mimeType = preferredMime
            ext = type.preferredFilenameExtension ?? "jpg"
        } else {
            mimeType = "image/jpeg"
            ext = "jpg"
        }
        let count = store.pendingAttachments.count + 1
        let attachment = ComposerImageAttachment(
            mimeType: mimeType,
            data: data,
            displayName: "Photo \(count).\(ext)"
        )
        CubbyGeminiTheme.triggerLightImpactHaptic()
        store.addAttachment(attachment)
    }
    #endif
}
