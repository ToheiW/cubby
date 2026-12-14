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

/// Adaptive Mist Steel accent tint (`#4B728A` light / `#85AFC8` dark).
enum CubbyGeminiTheme {
    /// Marked `nonisolated` so the dynamic `UIColor`/`NSColor` provider closure does not inherit
    /// `@MainActor` isolation and trap when SwiftUI's `AsyncRenderer` resolves colors off-main.
    nonisolated static var accent: Color {
        #if canImport(UIKit)
        Color(uiColor: UIColor { traits in
            if traits.userInterfaceStyle == .dark {
                return UIColor(red: 0.522, green: 0.686, blue: 0.784, alpha: 1.0)
            }
            return UIColor(red: 0.294, green: 0.447, blue: 0.541, alpha: 1.0)
        })
        #elseif canImport(AppKit)
        Color(nsColor: NSColor(name: nil) { appearance in
            let isDark = appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
            if isDark {
                return NSColor(srgbRed: 0.522, green: 0.686, blue: 0.784, alpha: 1.0)
            }
            return NSColor(srgbRed: 0.294, green: 0.447, blue: 0.541, alpha: 1.0)
        })
        #else
        Color(red: 0.294, green: 0.447, blue: 0.541)
        #endif
    }
}

private enum CubbyEmeraldTheme {
    static var tint: Color { CubbyGeminiTheme.accent }
}

/// Native SwiftUI **Gemini** co-planner tab (`ADR-0016`, Ticket 09).
///
/// Designed for clean integration inside Ticket 10's 4-tab `TabView` host:
/// - Light/Dark iOS semantic colors, Cubby Emerald single tint, Dynamic Type, >= 44x44 pt targets
/// - Clean API-key setup prompt when unset without blocking offline browsing of other tabs
/// - Multi-day local thread switcher + New Chat
/// - Quiet collapsible tool-activity pills (zero raw JSON)
/// - Native Cancel / Confirm card pausing on any `destructiveHint == true` tool
/// - Tappable inline Cubby result cards emitting `GeminiResultDestination`
/// - Photo attachment picker + standard multiline iOS keyboard dictation + non-destructive offline retry banner
public struct GeminiTabView: View {
    private enum FocusedField: Hashable {
        case composer
        case apiKeySetup
    }

    @Bindable private var store: GeminiStore
    private let isSheetPresentation: Bool
    private let onDismissSheet: (() -> Void)?
    private let onPrintAsset: ((String) -> Void)?
    private let onPrintLocalPdf: ((_ filePath: String, _ title: String) -> Void)?
    private let onPreviewLocalPdf: ((_ filePath: String, _ title: String, _ filename: String?) -> Void)?
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @FocusState private var focusedField: FocusedField?

    @State private var showModels = false
    @State private var showThreadsSheet = false
    @State private var showAPIKeySheet = false
    @State private var apiKeyDraft = ""
    @State private var apiKeyError: String?

    #if canImport(PhotosUI)
    @State private var selectedPhotoItem: PhotosPickerItem?
    #endif

    public init(
        store: GeminiStore,
        isSheetPresentation: Bool = false,
        onDismissSheet: (() -> Void)? = nil,
        onPrintAsset: ((String) -> Void)? = nil,
        onPrintLocalPdf: ((_ filePath: String, _ title: String) -> Void)? = nil,
        onPreviewLocalPdf: ((_ filePath: String, _ title: String, _ filename: String?) -> Void)? = nil
    ) {
        self.store = store
        self.isSheetPresentation = isSheetPresentation
        self.onDismissSheet = onDismissSheet
        self.onPrintAsset = onPrintAsset
        self.onPrintLocalPdf = onPrintLocalPdf
        self.onPreviewLocalPdf = onPreviewLocalPdf
    }

    public var body: some View {
        VStack(spacing: 0) {
            if !store.hasConfiguredAPIKey {
                apiKeySetupView
            } else {
                HStack(spacing: 12) {
                    Button {
                        dismissKeyboard()
                        showModels = true
                    } label: {
                        HStack(spacing: 5) {
                            Text(store.modelTitle).lineLimit(1)
                            Image(systemName: "chevron.down").font(.caption.bold())
                        }
                        .frame(minHeight: 44)
                    }
                    .accessibilityLabel("Choose model, currently \(store.modelTitle)")
                    .disabled(!store.canChangeModel)
                    Spacer(minLength: 0)
                    GeminiAudienceMenu(store: store).layoutPriority(1)
                }
                .font(.subheadline.weight(.semibold))
                .padding(.horizontal)
                Divider()
                conversationBody
                Divider()
                if store.modelUnavailable {
                    Button {
                        showModels = true
                    } label: {
                        Label("Model unavailable · Choose another", systemImage: "exclamationmark.triangle")
                            .font(.callout.weight(.semibold))
                            .frame(minHeight: 44)
                    }
                    .disabled(!store.canChangeModel)
                } else if case .failed(let failure) = store.turnState {
                    failureBanner(failure)
                } else if store.isOffline {
                    offlineStatusBanner
                }
                composerBar
            }
        }
        .background(platformBackgroundColor)
        .tint(CubbyEmeraldTheme.tint)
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
            }
            ToolbarItemGroup(placement: .automatic) {
                if !isSheetPresentation {
                    Button {
                        dismissKeyboard()
                        showThreadsSheet = true
                    } label: {
                        Label("Chats", systemImage: "clock.arrow.circlepath")
                    }
                    .frame(minWidth: 44, minHeight: 44)
                    .accessibilityLabel("Chat history")

                    Button {
                        dismissKeyboard()
                        Task { _ = await store.openGeneralDraft() }
                    } label: {
                        Label("New Chat", systemImage: "square.and.pencil")
                    }
                    .frame(minWidth: 44, minHeight: 44)
                    .accessibilityLabel("Start new chat")

                    Button {
                        dismissKeyboard()
                        apiKeyDraft = ""
                        apiKeyError = nil
                        showAPIKeySheet = true
                    } label: {
                        Label("Gemini Settings", systemImage: "gearshape")
                    }
                    .frame(minWidth: 44, minHeight: 44)
                    .accessibilityLabel("Gemini settings")
                }
            }
        }
        .sheet(isPresented: $showModels) {
            GeminiModelPicker(store: store)
        }
        .sheet(isPresented: $showThreadsSheet) {
            threadHistorySheet
        }
        .sheet(isPresented: $showAPIKeySheet) {
            apiKeyManagementSheet
        }
        .geminiActiveRequestConflict(
            store: store,
            handlesConflict: { conflict in
                guard !isSheetPresentation else { return false }
                switch conflict.pendingDestination {
                case .generalNewChat, .classroomTriage, .selectThread:
                    return true
                case .contextualNewChat:
                    return false
                }
            },
            onReturnToActive: {},
            onContinueAfterCancel: { _ in }
        )
        .task {
            if !store.isLoaded { await store.load() }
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

    // MARK: - API Key Setup (Non-Blocking for Offline Browsing)

    private var apiKeySetupView: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                Image(systemName: "sparkles")
                    .font(.largeTitle)
                    .foregroundStyle(CubbyEmeraldTheme.tint)
                    .accessibilityHidden(true)

                VStack(alignment: .leading, spacing: 8) {
                    Text("Set Up Gemini Co-Planner")
                        .font(.title2.weight(.semibold))
                        .foregroundStyle(.primary)

                    Text(
                        "Plan lessons, schedule your timetable, and generate printable A4 PDF worksheets directly from your iPhone Vault. Your other tabs remain available offline anytime."
                    )
                    .font(.body)
                    .foregroundStyle(.secondary)
                }

                VStack(alignment: .leading, spacing: 10) {
                    SecureField("Paste Gemini API key", text: $apiKeyDraft)
                        .textFieldStyle(.roundedBorder)
                        .frame(minHeight: 44)
                        .focused($focusedField, equals: .apiKeySetup)
                        .submitLabel(.done)
                        .onSubmit {
                            if apiKeyDraft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                                dismissKeyboard()
                            } else if saveDraftAPIKey() {
                                dismissKeyboard()
                            }
                        }
                        .accessibilityLabel("Gemini API key")

                    if let apiKeyError {
                        Text(apiKeyError)
                            .font(.footnote)
                            .foregroundStyle(.red)
                    }

                    Button {
                        saveDraftAPIKey()
                    } label: {
                        Text("Save Key to Keychain")
                            .font(.headline)
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(apiKeyDraft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)

                    Label(
                        "Stored privately in iOS Keychain on this device only—never synced into your Vault.",
                        systemImage: "lock.shield"
                    )
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                }
            }
            .padding(24)
            .frame(maxWidth: 560, alignment: .leading)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .scrollDismissesKeyboard(.interactively)
        .scrollBounceBehavior(.always, axes: .vertical)
        .contentShape(Rectangle())
        .onTapGesture {
            if focusedField != nil {
                dismissKeyboard()
            }
        }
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
                        GeminiMessageRow(
                            store: store,
                            message: message,
                            reduceMotion: reduceMotion,
                            onSelectCard: { card in
                                dismissKeyboard()
                                store.openResultCard(card)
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
                            Text(activity.displayLabel)
                                .font(.footnote)
                                .foregroundStyle(.secondary)
                        }
                        .padding(.horizontal, 12)
                        .padding(.vertical, 8)
                        .background(platformSecondarySurfaceColor, in: Capsule())
                        .id("active-tool-status")
                    }

                    if case .streaming = store.turnState {
                        HStack(spacing: 8) {
                            ProgressView()
                                .controlSize(.small)
                            Text("Thinking…")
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
                                    Task { await store.cancelPendingToolCall() }
                                },
                                onConfirm: {
                                    Task { await store.confirmPendingToolCall() }
                                }
                            )
                            .id("destructive-confirmation-card")
                        } else {
                            DestructiveConfirmationCard(
                                pending: pending,
                                onCancel: {
                                    Task { await store.cancelPendingToolCall() }
                                },
                                onConfirm: {
                                    Task { await store.confirmPendingToolCall() }
                                }
                            )
                            .id("destructive-confirmation-card")
                        }
                    }
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 16)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .scrollDismissesKeyboard(.interactively)
            .scrollBounceBehavior(.always, axes: .vertical)
            .contentShape(Rectangle())
            .onTapGesture {
                if focusedField != nil {
                    dismissKeyboard()
                }
            }
            .onChange(of: store.messages.count) { _, _ in
                scrollToBottom(proxy: proxy)
            }
            .onChange(of: store.turnState) { _, _ in
                scrollToBottom(proxy: proxy)
            }
        }
    }

    private var emptyConversationPrompt: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Ready to plan")
                .font(.title3.weight(.semibold))
                .foregroundStyle(.primary)

            Text(
                "Ask Cubby to search your library, schedule lessons on your timetable, draft a printable A4 worksheet PDF, or check this week's prep."
            )
            .font(.subheadline)
            .foregroundStyle(.secondary)
        }
        .padding(.vertical, 24)
    }

    // MARK: - Inline Non-Destructive Offline / Error Retry Banner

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
                    showAPIKeySheet = true
                }
                .font(.footnote.weight(.semibold))
                .frame(minWidth: 44, minHeight: 44)
            } else if failure.isRetryable {
                Button("Retry") {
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
        .background(platformSecondarySurfaceColor)
    }

    private var offlineStatusBanner: some View {
        HStack(spacing: 8) {
            Image(systemName: "wifi.slash")
                .font(.footnote)
                .foregroundStyle(.orange)
                .accessibilityHidden(true)
            Text("Offline — keep editing your draft and tap Send when reconnected.")
                .font(.caption)
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 6)
        .background(platformSecondarySurfaceColor)
        .accessibilityIdentifier("cubby.gemini.offlineBanner")
    }

    // MARK: - Composer Bar (Photo Picker + Standard iOS Voice Dictation TextField)

    private var shouldShowPlanningContextCard: Bool {
        (store.planningContext != nil && !store.isContextRemoved)
            || store.contextUpdateNotice != nil
            || store.unavailableSourceNotice != nil
    }

    private var shouldShowPlanningShortcuts: Bool {
        store.messages.isEmpty && !store.isBusy && !isAwaitingConfirmation
    }

    private var composerBar: some View {
        VStack(alignment: .leading, spacing: 8) {
            if shouldShowPlanningContextCard {
                PlanningContextCardView(store: store)
                    .padding(.horizontal, 12)
                    .padding(.top, 6)
            }

            if shouldShowPlanningShortcuts {
                PlanningShortcutsStripView { shortcut in
                    store.applyShortcut(shortcut)
                    focusedField = .composer
                }
                .padding(.top, shouldShowPlanningContextCard ? 0 : 6)
            }

            if !store.pendingAttachments.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(store.pendingAttachments) { attachment in
                            HStack(spacing: 6) {
                                Image(systemName: "photo")
                                    .font(.caption)
                                    .foregroundStyle(CubbyEmeraldTheme.tint)
                                Text(attachment.displayName)
                                    .font(.caption)
                                    .lineLimit(1)
                                Button {
                                    store.removeAttachment(id: attachment.id)
                                } label: {
                                    Image(systemName: "xmark.circle.fill")
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }
                                .frame(minWidth: 28, minHeight: 28)
                                .accessibilityLabel("Remove \(attachment.displayName)")
                            }
                            .padding(.horizontal, 10)
                            .padding(.vertical, 6)
                            .background(platformSecondarySurfaceColor, in: Capsule())
                        }
                    }
                    .padding(.horizontal, 16)
                }
            }

            HStack(alignment: .bottom, spacing: 8) {
                #if canImport(PhotosUI)
                PhotosPicker(
                    selection: $selectedPhotoItem,
                    matching: .images,
                    photoLibrary: .shared()
                ) {
                    Image(systemName: "photo.badge.plus")
                        .font(.title3)
                        .frame(minWidth: 44, minHeight: 44)
                }
                .disabled(store.isBusy || isAwaitingConfirmation)
                .accessibilityLabel("Attach photo")
                #endif

                TextField("Ask Cubby to plan or create…", text: $store.draftText, axis: .vertical)
                    .lineLimit(1 ... 5)
                    .textFieldStyle(.plain)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 10)
                    .frame(minHeight: 44)
                    .background(platformSecondarySurfaceColor, in: RoundedRectangle(cornerRadius: 16))
                    .focused($focusedField, equals: .composer)
                    .disabled(isAwaitingConfirmation)
                    .accessibilityIdentifier("cubby.gemini.composer")

                if store.isBusy {
                    Button {
                        store.cancelCurrentTurn()
                    } label: {
                        Image(systemName: "stop.circle.fill")
                            .font(.title2)
                            .foregroundStyle(.secondary)
                            .frame(minWidth: 44, minHeight: 44)
                    }
                    .accessibilityLabel("Stop response")
                } else {
                    Button {
                        dismissKeyboard()
                        Task { await store.sendDraft() }
                    } label: {
                        Image(systemName: "arrow.up.circle.fill")
                            .font(.title2)
                            .frame(minWidth: 44, minHeight: 44)
                    }
                    .disabled(!store.canSendDraft)
                    .accessibilityLabel("Send message")
                    .accessibilityIdentifier("cubby.gemini.send")
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
        }
        .background(platformBackgroundColor)
    }

    // MARK: - Sheets

    private var threadHistorySheet: some View {
        NavigationStack {
            List {
                if store.threads.isEmpty {
                    ContentUnavailableView(
                        "No Chats Yet",
                        systemImage: "bubble.left.and.bubble.right",
                        description: Text("Your planning conversations stay private on this iPhone.")
                    )
                } else {
                    ForEach(store.threads) { thread in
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
                                    Text(thread.updatedAt, style: .relative)
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }
                                Spacer()
                                if thread.id == store.activeThreadId {
                                    Image(systemName: "checkmark")
                                        .foregroundStyle(CubbyEmeraldTheme.tint)
                                }
                            }
                            .frame(minHeight: 44)
                        }
                    }
                    .onDelete { offsets in
                        let idsToDelete = offsets.map { store.threads[$0].id }
                        Task {
                            for id in idsToDelete {
                                await store.deleteThread(id)
                            }
                        }
                    }
                }
            }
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
        }
    }

    private var apiKeyManagementSheet: some View {
        NavigationStack {
            Form {
                Section {
                    NavigationLink {
                        GeminiAudienceSettings(store: store)
                    } label: {
                        Label("Audience Profiles", systemImage: "person.2")
                    }
                    .disabled(!store.isLoaded)
                }
                Section {
                    SecureField("Gemini API Key", text: $apiKeyDraft)
                        .frame(minHeight: 44)
                    if let apiKeyError {
                        Text(apiKeyError)
                            .font(.footnote)
                            .foregroundStyle(.red)
                    }
                } header: {
                    Text("Gemini API Key")
                } footer: {
                    Text("Stored privately in iOS Keychain on this device only.")
                }

                if store.hasConfiguredAPIKey {
                    Section {
                        Button("Remove Saved Key", role: .destructive) {
                            do {
                                try store.clearAPIKey()
                                showAPIKeySheet = false
                            } catch {
                                apiKeyError = error.localizedDescription
                            }
                        }
                        .frame(minHeight: 44)
                    }
                }
            }
            .navigationTitle("Gemini Settings")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(apiKeyDraft.isEmpty ? "Done" : "Cancel") { showAPIKeySheet = false }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") {
                        if saveDraftAPIKey() {
                            showAPIKeySheet = false
                        }
                    }
                    .disabled(apiKeyDraft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
        }
    }

    // MARK: - Helpers

    private var navigationTitleText: String {
        if isSheetPresentation {
            if let title = store.planningContext?.lessonTitle, !title.isEmpty, store.messages.isEmpty {
                return "Ask Gemini"
            }
            return "Planning Chat"
        }
        return "Gemini"
    }

    private func dismissKeyboard() {
        focusedField = nil
    }

    private var isAwaitingConfirmation: Bool {
        if case .awaitingConfirmation = store.turnState {
            return true
        }
        return false
    }

    @discardableResult
    private func saveDraftAPIKey() -> Bool {
        do {
            try store.saveAPIKey(apiKeyDraft)
            apiKeyDraft = ""
            apiKeyError = nil
            dismissKeyboard()
            return true
        } catch {
            apiKeyError = error.localizedDescription
            return false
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
        guard let data = try? await item.loadTransferable(type: Data.self), !data.isEmpty else {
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
        let attachment = ComposerImageAttachment(
            mimeType: mimeType,
            data: data,
            displayName: "Photo.\(ext)"
        )
        store.addAttachment(attachment)
    }
    #endif

    private var platformBackgroundColor: Color {
        #if canImport(UIKit)
        Color(uiColor: .systemBackground)
        #else
        Color(nsColor: .windowBackgroundColor)
        #endif
    }

    private var platformSecondarySurfaceColor: Color {
        #if canImport(UIKit)
        Color(uiColor: .secondarySystemBackground)
        #else
        Color(nsColor: .controlBackgroundColor)
        #endif
    }
}

// MARK: - Message Row, Collapsible Tool-Activity Pill & Inline Cubby Result Cards

private struct GeminiMessageRow: View {
    @Bindable var store: GeminiStore
    let message: GeminiChatMessage
    let reduceMotion: Bool
    let onSelectCard: (GeminiResultCard) -> Void
    let onPrintAsset: ((String) -> Void)?
    let onPrintLocalPdf: ((_ filePath: String, _ title: String) -> Void)?
    let onPreviewLocalPdf: ((_ filePath: String, _ title: String, _ filename: String?) -> Void)?
    let onCreatePdf: ((String) -> Void)?

    @State private var isToolActivityExpanded = false

    var body: some View {
        VStack(alignment: message.role == .user ? .trailing : .leading, spacing: 10) {
            if message.role == .user {
                userBubble
            } else {
                assistantContent
            }
        }
        .frame(maxWidth: .infinity, alignment: message.role == .user ? .trailing : .leading)
    }

    private var userBubble: some View {
        VStack(alignment: .trailing, spacing: 6) {
            if let sentContext = message.sentContext {
                HStack(spacing: 4) {
                    Image(systemName: "book.closed.fill")
                        .font(.caption2)
                        .foregroundStyle(CubbyEmeraldTheme.tint)
                    Text(sentContextLabel(sentContext))
                        .font(.caption2.weight(.medium))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 4)
                .background(cardSurfaceColor, in: Capsule())
                .accessibilityIdentifier("cubby.gemini.sentContextBadge")
            }

            if !message.attachments.isEmpty {
                HStack(spacing: 6) {
                    ForEach(message.attachments) { attachment in
                        Label(attachment.displayName, systemImage: "photo")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }
            }
            if !message.text.isEmpty {
                Text(message.text)
                    .font(.body)
                    .foregroundStyle(.white)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                    .background(CubbyEmeraldTheme.tint, in: RoundedRectangle(cornerRadius: 18))
            }
        }
    }

    private var assistantContent: some View {
        VStack(alignment: .leading, spacing: 10) {
            if !message.toolActivities.isEmpty {
                toolActivityDisclosure
            }

            if !message.text.isEmpty {
                GeminiMarkdownView(source: message.text)
                    .equatable()
                    .font(.body)
                    .foregroundStyle(.primary)
                    .textSelection(.enabled)

                if message.previewMaterialIds.isEmpty,
                   let onCreatePdf,
                   !store.isBusy
                {
                    Button {
                        onCreatePdf(message.id)
                    } label: {
                        Label("Create PDF", systemImage: "doc.richtext")
                            .font(.caption.weight(.semibold))
                            .foregroundStyle(CubbyEmeraldTheme.tint)
                            .padding(.horizontal, 12)
                            .frame(minHeight: 36)
                            .background(cardSurfaceColor, in: Capsule())
                    }
                    .buttonStyle(.plain)
                    .disabled(store.isOffline)
                    .accessibilityIdentifier("cubby.gemini.createPdf.\(message.id)")
                }
            }

            if !message.previewMaterialIds.isEmpty {
                VStack(alignment: .leading, spacing: 10) {
                    ForEach(message.previewMaterialIds, id: \.self) { materialId in
                        if let material = store.previewMaterial(id: materialId) {
                            TemporaryPreviewCardView(
                                store: store,
                                material: material,
                                onPreviewLocalPdf: onPreviewLocalPdf,
                                onPrintLocalPdf: onPrintLocalPdf
                            )
                        }
                    }
                }
            }

            if !message.resultCards.isEmpty {
                VStack(alignment: .leading, spacing: 8) {
                    ForEach(message.resultCards) { card in
                        HStack(spacing: 4) {
                            Button {
                                onSelectCard(card)
                            } label: {
                                HStack(spacing: 12) {
                                    Image(systemName: card.systemImage)
                                        .font(.title3)
                                        .foregroundStyle(CubbyEmeraldTheme.tint)
                                        .frame(width: 28)

                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(card.title)
                                            .font(.subheadline.weight(.semibold))
                                            .foregroundStyle(.primary)
                                            .multilineTextAlignment(.leading)
                                        Text(card.subtitle)
                                            .font(.caption)
                                            .foregroundStyle(.secondary)
                                            .multilineTextAlignment(.leading)
                                    }

                                    Spacer()

                                    Image(systemName: "chevron.right")
                                        .font(.caption.weight(.semibold))
                                        .foregroundStyle(.tertiary)
                                }
                                .padding(.leading, 14)
                                .padding(.trailing, isPrintablePDFCard(card) && onPrintAsset != nil ? 6 : 14)
                                .padding(.vertical, 10)
                                .frame(minHeight: 44)
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)

                            if case .openAssetQuickLook(let assetId) = card.destination,
                               card.systemImage == "doc.richtext",
                               let onPrintAsset
                            {
                                Button {
                                    onPrintAsset(assetId)
                                } label: {
                                    Image(systemName: "printer")
                                        .font(.body)
                                        .foregroundStyle(CubbyEmeraldTheme.tint)
                                        .frame(minWidth: 44, minHeight: 44)
                                        .contentShape(Rectangle())
                                }
                                .buttonStyle(.plain)
                                .accessibilityLabel("Print \(card.title)")
                                .accessibilityIdentifier("cubby.gemini.printCard.\(assetId)")
                            }
                        }
                        .background(cardSurfaceColor, in: RoundedRectangle(cornerRadius: 12))
                    }
                }
            }
        }
    }

    private var toolActivityDisclosure: some View {
        VStack(alignment: .leading, spacing: 6) {
            Button {
                if reduceMotion {
                    isToolActivityExpanded.toggle()
                } else {
                    withAnimation(.easeInOut(duration: 0.18)) {
                        isToolActivityExpanded.toggle()
                    }
                }
            } label: {
                HStack(spacing: 6) {
                    Text(toolSummaryPillTitle)
                        .font(.caption.weight(.medium))
                        .foregroundStyle(.secondary)
                    Image(systemName: isToolActivityExpanded ? "chevron.up" : "chevron.down")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(.tertiary)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .frame(minHeight: 32)
                .background(cardSurfaceColor, in: Capsule())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(toolSummaryPillTitle)

            if isToolActivityExpanded {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(message.toolActivities) { activity in
                        HStack(alignment: .firstTextBaseline, spacing: 6) {
                            Text(activity.pillText)
                                .font(.caption)
                                .foregroundStyle(activity.succeeded ? Color.secondary : Color.red)
                        }
                    }
                }
                .padding(.leading, 8)
            }
        }
    }

    private var toolSummaryPillTitle: String {
        if message.toolActivities.count == 1, let only = message.toolActivities.first {
            return only.pillText
        }
        let totalMs = message.toolActivities.reduce(0) { $0 + $1.durationMilliseconds }
        let allSucceeded = message.toolActivities.allSatisfy(\.succeeded)
        let prefix = allSucceeded ? "✓" : "!"
        return "\(prefix) \(message.toolActivities.count) Vault actions · \(totalMs) ms"
    }

    private func sentContextLabel(_ snapshot: PlanningContextSnapshot) -> String {
        if let slot = snapshot.slot {
            return "\(snapshot.lessonTitle) · \(slot.dayName) \(slot.displayTime)"
        }
        return snapshot.lessonTitle
    }
    private func isPrintablePDFCard(_ card: GeminiResultCard) -> Bool {
        if case .openAssetQuickLook = card.destination, card.systemImage == "doc.richtext" {
            return true
        }
        return false
    }

    private var cardSurfaceColor: Color {
        #if canImport(UIKit)
        Color(uiColor: .secondarySystemBackground)
        #else
        Color(nsColor: .controlBackgroundColor)
        #endif
    }
}

// MARK: - Native Print Confirmation Card (`submit_print_batch`)

private struct GeminiPrintConfirmationCard: View {
    let pending: PendingToolCall
    let onCancel: () -> Void
    let onConfirm: () -> Void

    private var preview: GeminiPrintConfirmationPreview {
        pending.printPreview ?? GeminiPrintConfirmationPreview()
    }

    private var hasWarnings: Bool {
        !preview.warnings.isEmpty
    }

    private var primaryButtonTitle: String {
        if let totalSheets = preview.totalSheets, totalSheets > 0 {
            return "Print \(totalSheets) \(totalSheets == 1 ? "Sheet" : "Sheets")"
        }
        return "Print Now"
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                Image(systemName: hasWarnings ? "exclamationmark.triangle.fill" : "printer.fill")
                    .foregroundStyle(hasWarnings ? Color.orange : CubbyEmeraldTheme.tint)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text(pending.actionTitle)
                        .font(.headline)
                        .foregroundStyle(.primary)
                    if let printerName = preview.printerName, !printerName.isEmpty {
                        Text(printerName)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }
                Spacer()
                if let totalSheets = preview.totalSheets, totalSheets > 0 {
                    Text("\(totalSheets) sheets")
                        .font(.caption.weight(.semibold))
                        .monospacedDigit()
                        .foregroundStyle(.secondary)
                }
            }

            if !preview.items.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    ForEach(preview.items) { item in
                        VStack(alignment: .leading, spacing: 2) {
                            Text(item.title)
                                .font(.subheadline.weight(.medium))
                                .foregroundStyle(.primary)
                            if !item.recipe.isEmpty {
                                Text(item.recipe)
                                    .font(.caption)
                                    .monospacedDigit()
                                    .foregroundStyle(.secondary)
                            }
                        }
                    }
                }
            } else if !pending.affectedItems.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(pending.affectedItems, id: \.self) { item in
                        Label(item, systemImage: "doc.richtext")
                            .font(.subheadline)
                            .foregroundStyle(.primary)
                    }
                }
            }

            if !preview.warnings.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(preview.warnings, id: \.self) { warning in
                        Label(warning, systemImage: "exclamationmark.triangle.fill")
                            .font(.footnote)
                            .foregroundStyle(.orange)
                    }
                }
                .padding(10)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(Color.orange.opacity(0.12), in: RoundedRectangle(cornerRadius: 10))
            }

            HStack(spacing: 12) {
                Button("Cancel", role: .cancel, action: onCancel)
                    .buttonStyle(.bordered)
                    .frame(maxWidth: .infinity, minHeight: 44)

                Button(action: onConfirm) {
                    Text(primaryButtonTitle)
                        .font(.subheadline.weight(.semibold))
                        .monospacedDigit()
                        .frame(maxWidth: .infinity, minHeight: 44)
                }
                .buttonStyle(.borderedProminent)
                .tint(CubbyEmeraldTheme.tint)
            }
        }
        .padding(16)
        .background(surfaceColor, in: RoundedRectangle(cornerRadius: 14))
        .accessibilityIdentifier("cubby.gemini.printConfirmationCard")
    }

    private var surfaceColor: Color {
        #if canImport(UIKit)
        Color(uiColor: .secondarySystemBackground)
        #else
        Color(nsColor: .controlBackgroundColor)
        #endif
    }
}

// MARK: - Native Destructive-Tool Confirmation Card

private struct DestructiveConfirmationCard: View {
    let pending: PendingToolCall
    let onCancel: () -> Void
    let onConfirm: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                Image(systemName: "exclamationmark.triangle.fill")
                    .foregroundStyle(.orange)
                    .accessibilityHidden(true)
                Text(pending.actionTitle)
                    .font(.headline)
                    .foregroundStyle(.primary)
            }

            VStack(alignment: .leading, spacing: 4) {
                ForEach(pending.affectedItems, id: \.self) { item in
                    Label(item, systemImage: "doc")
                        .font(.subheadline)
                        .foregroundStyle(.primary)
                }
            }

            if let detail = pending.warningDetail {
                Text(detail)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }

            HStack(spacing: 12) {
                Button("Cancel", role: .cancel, action: onCancel)
                    .buttonStyle(.bordered)
                    .frame(maxWidth: .infinity, minHeight: 44)

                Button("Confirm", role: .destructive, action: onConfirm)
                    .buttonStyle(.borderedProminent)
                    .tint(.red)
                    .frame(maxWidth: .infinity, minHeight: 44)
            }
        }
        .padding(16)
        .background(surfaceColor, in: RoundedRectangle(cornerRadius: 14))
    }

    private var surfaceColor: Color {
        #if canImport(UIKit)
        Color(uiColor: .secondarySystemBackground)
        #else
        Color(nsColor: .controlBackgroundColor)
        #endif
    }
}
