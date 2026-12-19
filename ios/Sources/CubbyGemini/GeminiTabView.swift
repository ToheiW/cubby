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

/// Unified Mist Steel theme tokens, WCAG-safe Dark Mode contrast pairs, semantic surfaces,
/// and tactile haptics shared across `CubbyGemini` views.
enum CubbyGeminiTheme {
    /// Adaptive Mist Steel accent tint (`#4B728A` light / `#85AFC8` dark).
    /// Marked `nonisolated` so dynamic color closures do not inherit `@MainActor` isolation.
    nonisolated static var accent: Color {
        adaptiveColor(
            light: (0.294, 0.447, 0.541),
            dark: (0.522, 0.686, 0.784)
        )
    }

    /// High-contrast Mist Steel fill for white foreground text (`#4B728A` light 5.26:1 / `#2B4657` dark 9.8:1).
    nonisolated static var bubbleBackground: Color {
        adaptiveColor(
            light: (0.294, 0.447, 0.541),
            dark: (0.169, 0.275, 0.341)
        )
    }

    nonisolated static let bubbleForeground: Color = .white

    /// High-contrast warning CTA fill (`#B25000` light with white / `#FF9F0A` dark with near-black).
    nonisolated static var confirmationActionBackground: Color {
        adaptiveColor(
            light: (0.698, 0.314, 0.0),
            dark: (1.0, 0.624, 0.039)
        )
    }

    nonisolated static var confirmationActionForeground: Color {
        adaptiveColor(
            light: (1.0, 1.0, 1.0),
            dark: (0.110, 0.110, 0.118)
        )
    }

    static var primaryBackground: Color {
        #if canImport(UIKit)
        Color(uiColor: .systemBackground)
        #else
        Color(nsColor: .windowBackgroundColor)
        #endif
    }

    static var secondaryBackground: Color {
        #if canImport(UIKit)
        Color(uiColor: .secondarySystemBackground)
        #else
        Color(nsColor: .controlBackgroundColor)
        #endif
    }

    static var tertiaryBackground: Color {
        #if canImport(UIKit)
        Color(uiColor: .tertiarySystemBackground)
        #else
        Color(nsColor: .textBackgroundColor)
        #endif
    }

    static func triggerLightImpactHaptic() {
        #if canImport(UIKit)
        let generator = UIImpactFeedbackGenerator(style: .light)
        generator.impactOccurred()
        #endif
    }

    static func triggerSelectionHaptic() {
        #if canImport(UIKit)
        let generator = UISelectionFeedbackGenerator()
        generator.selectionChanged()
        #endif
    }

    static func triggerSuccessHaptic() {
        #if canImport(UIKit)
        let generator = UINotificationFeedbackGenerator()
        generator.notificationOccurred(.success)
        #endif
    }

    private nonisolated static func adaptiveColor(
        light: (Double, Double, Double),
        dark: (Double, Double, Double)
    ) -> Color {
        #if canImport(UIKit)
        Color(uiColor: UIColor { traits in
            if traits.userInterfaceStyle == .dark {
                return UIColor(red: dark.0, green: dark.1, blue: dark.2, alpha: 1.0)
            }
            return UIColor(red: light.0, green: light.1, blue: light.2, alpha: 1.0)
        })
        #elseif canImport(AppKit)
        Color(nsColor: NSColor(name: nil) { appearance in
            let isDark = appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
            if isDark {
                return NSColor(srgbRed: dark.0, green: dark.1, blue: dark.2, alpha: 1.0)
            }
            return NSColor(srgbRed: light.0, green: light.1, blue: light.2, alpha: 1.0)
        })
        #else
        Color(red: light.0, green: light.1, blue: light.2)
        #endif
    }
}

/// Native SwiftUI **Gemini** co-planner tab & contextual Lesson sheet (`ADR-0016`).
public struct GeminiTabView: View {
    private enum FocusedField: Hashable {
        case composer
        case apiKeySetup
    }

    @Bindable private var store: GeminiStore
    private let isSheetPresentation: Bool
    private let onDismissSheet: (() -> Void)?
    private let onOpenAppSettings: (() -> Void)?
    private let onPrintAsset: ((String) -> Void)?
    private let onPrintLocalPdf: ((_ filePath: String, _ title: String) -> Void)?
    private let onPreviewLocalPdf: ((_ filePath: String, _ title: String, _ filename: String?) -> Void)?
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @FocusState private var focusedField: FocusedField?

    @AppStorage("geminiPDFAlerts") private var pdfAlerts = false
    @State private var showModels = false
    @State private var showThreadsSheet = false
    @State private var showAPIKeySheet = false
    @State private var isReplacingKeyInSettings = false
    @State private var apiKeyDraft = ""
    @State private var apiKeyError: String?
    @State private var isVerifyingKey = false
    @State private var showRemoveKeyConfirmation = false
    @State private var photoLoadError: String?
    @State private var threadSearchText = ""
    @State private var pendingDeleteThread: GeminiChatThread?
    @State private var copiedMessageId: String?

    #if canImport(PhotosUI)
    @State private var selectedPhotoItem: PhotosPickerItem?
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

    // MARK: - Unified Navigation Chrome

    #if os(iOS)
    @ToolbarContentBuilder
    private var tabLeadingTitleToolbarItem: some ToolbarContent {
        if #available(iOS 26.0, *) {
            ToolbarItem(placement: .topBarLeading) {
                tabLeadingHeaderContent
            }
            .sharedBackgroundVisibility(.hidden)
        } else {
            ToolbarItem(placement: .topBarLeading) {
                tabLeadingHeaderContent
            }
        }
    }

    private var tabLeadingHeaderContent: some View {
        HStack(spacing: 8) {
            Text("Cubby")
                .font(.title2.weight(.bold))
                .foregroundStyle(.primary)
                .fixedSize()
                .accessibilityAddTraits(.isHeader)

            if store.hasConfiguredAPIKey {
                Button {
                    CubbyGeminiTheme.triggerSelectionHaptic()
                    dismissKeyboard()
                    showModels = true
                } label: {
                    HStack(spacing: 4) {
                        Text(store.modelTitle)
                            .foregroundStyle(CubbyGeminiTheme.accent)
                            .lineLimit(1)
                        Text("·")
                            .foregroundStyle(.tertiary)
                        Text(store.audience.title)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                        Image(systemName: "chevron.down")
                            .font(.caption2.weight(.bold))
                            .foregroundStyle(.secondary)
                    }
                    .font(.footnote.weight(.semibold))
                    .frame(minHeight: 44)
                }
                .buttonStyle(.plain)
                .disabled(!store.canChangeModel)
                .accessibilityLabel("Model \(store.modelTitle), Audience \(store.audience.label)")
            }
        }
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

    // MARK: - API Key Setup (Guided Onboarding + Paste + Verification)

    private var apiKeySetupView: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                Image(systemName: "sparkles")
                    .font(.largeTitle)
                    .foregroundStyle(CubbyGeminiTheme.accent)
                    .accessibilityHidden(true)

                VStack(alignment: .leading, spacing: 8) {
                    Text("Connect Gemini")
                        .font(.title2.weight(.bold))
                        .foregroundStyle(.primary)

                    Text(
                        "Draft printable A4 worksheets, adapt Lessons, and check your Timetable from your iPhone. All other tabs keep working offline."
                    )
                    .font(.body)
                    .foregroundStyle(.secondary)
                }

                VStack(alignment: .leading, spacing: 0) {
                    HStack {
                        Text("1. Create a free key in Google AI Studio")
                            .font(.subheadline)
                            .foregroundStyle(.primary)
                        Spacer(minLength: 8)
                        if let studioURL = URL(string: "https://aistudio.google.com/apikey") {
                            Link(destination: studioURL) {
                                Label("Open", systemImage: "arrow.up.right.square")
                                    .font(.subheadline.weight(.semibold))
                                    .frame(minHeight: 44)
                            }
                        }
                    }
                    .padding(.horizontal, 14)

                    Divider()
                        .padding(.leading, 14)

                    Text("2. Copy it, then tap Paste below")
                        .font(.subheadline)
                        .foregroundStyle(.primary)
                        .padding(.horizontal, 14)
                        .padding(.vertical, 12)
                }
                .background(
                    CubbyGeminiTheme.secondaryBackground,
                    in: RoundedRectangle(cornerRadius: 12, style: .continuous)
                )

                VStack(alignment: .leading, spacing: 10) {
                    HStack(spacing: 8) {
                        SecureField("Paste Gemini API key", text: $apiKeyDraft)
                            .textFieldStyle(.roundedBorder)
                            .frame(minHeight: 44)
                            .focused($focusedField, equals: .apiKeySetup)
                            .submitLabel(.done)
                            .onSubmit {
                                if apiKeyDraft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                                    dismissKeyboard()
                                } else {
                                    saveAndVerifyDraftAPIKey()
                                }
                            }
                            .accessibilityLabel("Gemini API key")

                        Button {
                            pasteFromClipboard()
                        } label: {
                            Label("Paste", systemImage: "doc.on.clipboard")
                                .font(.subheadline.weight(.semibold))
                                .padding(.horizontal, 12)
                                .frame(minHeight: 44)
                                .background(
                                    CubbyGeminiTheme.secondaryBackground,
                                    in: RoundedRectangle(cornerRadius: 10, style: .continuous)
                                )
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Paste API key from clipboard")
                    }

                    if let apiKeyError {
                        Text(apiKeyError)
                            .font(.footnote)
                            .foregroundStyle(.red)
                    }

                    Button {
                        saveAndVerifyDraftAPIKey()
                    } label: {
                        HStack(spacing: 8) {
                            if isVerifyingKey {
                                ProgressView()
                                    .tint(CubbyGeminiTheme.bubbleForeground)
                            }
                            Text(isVerifyingKey ? "Verifying Key…" : "Save & Verify Key")
                                .font(.headline)
                        }
                        .foregroundStyle(CubbyGeminiTheme.bubbleForeground)
                        .frame(maxWidth: .infinity, minHeight: 44)
                        .background(
                            CubbyGeminiTheme.bubbleBackground,
                            in: RoundedRectangle(cornerRadius: 12, style: .continuous)
                        )
                    }
                    .buttonStyle(.plain)
                    .opacity(apiKeyDraft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || isVerifyingKey ? 0.45 : 1)
                    .disabled(apiKeyDraft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || isVerifyingKey)

                    Label(
                        "Saved privately on this iPhone only — never synced into your MacBook Vault.",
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
        .scrollDismissesKeyboard(.immediately)
        .scrollBounceBehavior(.always, axes: .vertical)
        .onTapGesture {
            dismissKeyboard()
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

    // MARK: - Composer Bar

    private var shouldShowPlanningContextCard: Bool {
        let hasClassPulsePill = store.activeThreadId == nil && store.availableClassPulse != nil
        if case .lesson = store.currentScope {
            return (store.planningContext != nil && !store.isContextRemoved)
                || store.isContextRemoved
                || hasClassPulsePill
                || store.contextUpdateNotice != nil
                || store.unavailableSourceNotice != nil
        }
        return hasClassPulsePill
            || store.contextUpdateNotice != nil
            || store.unavailableSourceNotice != nil
    }

    private var composerBar: some View {
        VStack(alignment: .leading, spacing: 8) {
            if shouldShowPlanningContextCard {
                PlanningContextCardView(store: store)
                    .padding(.horizontal, 12)
                    .padding(.top, 8)
            }

            if !store.pendingAttachments.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 12) {
                        ForEach(store.pendingAttachments) { attachment in
                            attachmentThumbnailTile(attachment)
                        }
                    }
                    .padding(.horizontal, 16)
                    .padding(.top, 10)
                    .padding(.bottom, 2)
                }
                .fixedSize(horizontal: false, vertical: true)
            }

            composerModeBar
                .padding(.horizontal, 12)
                .padding(.top, shouldShowPlanningContextCard || !store.pendingAttachments.isEmpty ? 0 : 8)
                .fixedSize(horizontal: false, vertical: true)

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

                TextField("Message Cubby…", text: $store.draftText, axis: .vertical)
                    .lineLimit(1 ... 5)
                    .textFieldStyle(.plain)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                    .frame(minHeight: 44)
                    .background(
                        CubbyGeminiTheme.secondaryBackground,
                        in: RoundedRectangle(cornerRadius: 16, style: .continuous)
                    )
                    .focused($focusedField, equals: .composer)
                    .disabled(isAwaitingConfirmation)
                    .accessibilityIdentifier("cubby.gemini.composer")

                if store.isBusy {
                    Button {
                        CubbyGeminiTheme.triggerLightImpactHaptic()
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
                        CubbyGeminiTheme.triggerLightImpactHaptic()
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
        .background(CubbyGeminiTheme.primaryBackground)
    }

    private var composerModeBar: some View {
        HStack(spacing: 8) {
            Menu {
                Picker("Thinking Level", selection: Binding(
                    get: { store.thinkingLevel },
                    set: { level in
                        CubbyGeminiTheme.triggerSelectionHaptic()
                        dismissKeyboard()
                        Task { await store.selectThinkingLevel(level) }
                    }
                )) {
                    ForEach(GeminiThinkingLevel.allCases, id: \.self) { level in
                        Text(level.label).tag(level)
                    }
                }
            } label: {
                HStack(spacing: 5) {
                    Image(systemName: "brain")
                        .font(.caption.weight(.semibold))
                    Text("Think: \(store.thinkingLevel.title)")
                        .font(.caption.weight(.semibold))
                        .lineLimit(1)
                    Image(systemName: "chevron.down")
                        .font(.caption2.weight(.bold))
                        .foregroundStyle(.secondary)
                }
                .foregroundStyle(.primary)
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(CubbyGeminiTheme.secondaryBackground, in: Capsule())
            }
            .disabled(!store.canChangeModel)
            .accessibilityLabel("Thinking level \(store.thinkingLevel.title)")
            .accessibilityIdentifier("cubby.gemini.thinking")

            Button {
                CubbyGeminiTheme.triggerSelectionHaptic()
                dismissKeyboard()
                Task { await store.setPreferLocalHTMLPDF(!store.preferLocalHTMLPDF) }
            } label: {
                HStack(spacing: 5) {
                    Image(systemName: store.preferLocalHTMLPDF ? "bolt.fill" : "doc.plaintext")
                        .font(.caption.weight(.semibold))
                    Text(store.preferLocalHTMLPDF ? "HTML PDF: On" : "HTML PDF")
                        .font(.caption.weight(.semibold))
                        .lineLimit(1)
                }
                .foregroundStyle(store.preferLocalHTMLPDF ? CubbyGeminiTheme.accent : .secondary)
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(
                    store.preferLocalHTMLPDF
                        ? CubbyGeminiTheme.accent.opacity(0.14)
                        : CubbyGeminiTheme.secondaryBackground,
                    in: Capsule()
                )
                .overlay(
                    Capsule()
                        .stroke(
                            store.preferLocalHTMLPDF ? CubbyGeminiTheme.accent.opacity(0.45) : .clear,
                            lineWidth: 1
                        )
                )
            }
            .buttonStyle(.plain)
            .disabled(!store.canChangeModel)
            .accessibilityLabel("HTML-first local PDF rendering")
            .accessibilityValue(store.preferLocalHTMLPDF ? "On" : "Off")
            .accessibilityIdentifier("cubby.gemini.htmlPdfToggle")

            Spacer(minLength: 0)

            if focusedField != nil {
                Button {
                    CubbyGeminiTheme.triggerLightImpactHaptic()
                    dismissKeyboard()
                } label: {
                    Image(systemName: "keyboard.chevron.compact.down")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                        .background(CubbyGeminiTheme.secondaryBackground, in: Capsule())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Dismiss keyboard")
                .accessibilityIdentifier("cubby.gemini.dismissKeyboard")
            }
        }
    }

    private func attachmentThumbnailTile(_ attachment: ComposerImageAttachment) -> some View {
        ZStack(alignment: .topTrailing) {
            attachmentImagePreview(data: attachment.data)
                .frame(width: 60, height: 60)
                .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: 12, style: .continuous)
                        .stroke(Color.secondary.opacity(0.22), lineWidth: 1)
                )

            Button {
                CubbyGeminiTheme.triggerLightImpactHaptic()
                store.removeAttachment(id: attachment.id)
            } label: {
                Image(systemName: "xmark.circle.fill")
                    .font(.body)
                    .symbolRenderingMode(.palette)
                    .foregroundStyle(CubbyGeminiTheme.primaryBackground, Color.primary)
                    .frame(minWidth: 44, minHeight: 44)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .offset(x: 14, y: -14)
            .accessibilityLabel("Remove \(attachment.displayName)")
        }
    }

    @ViewBuilder
    private func attachmentImagePreview(data: Data) -> some View {
        #if canImport(UIKit)
        if let image = UIImage(data: data) {
            Image(uiImage: image)
                .resizable()
                .scaledToFill()
        } else {
            attachmentFallbackIcon
        }
        #elseif canImport(AppKit)
        if let image = NSImage(data: data) {
            Image(nsImage: image)
                .resizable()
                .scaledToFill()
        } else {
            attachmentFallbackIcon
        }
        #else
        attachmentFallbackIcon
        #endif
    }

    private var attachmentFallbackIcon: some View {
        ZStack {
            CubbyGeminiTheme.secondaryBackground
            Image(systemName: "photo")
                .foregroundStyle(CubbyGeminiTheme.accent)
        }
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

    private func dismissKeyboard() {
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

    private var isAwaitingConfirmation: Bool {
        if case .awaitingConfirmation = store.turnState {
            return true
        }
        return false
    }

    private func pasteFromClipboard() {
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

    private func saveAndVerifyDraftAPIKey() {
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

// MARK: - Message Row, Collapsible Tool-Activity Pill & Inline Cubby Result Cards

private struct GeminiMessageRow: View {
    @Bindable var store: GeminiStore
    let message: GeminiChatMessage
    let isLatestAssistant: Bool
    let isCopied: Bool
    let reduceMotion: Bool
    let onSelectCard: (GeminiResultCard) -> Void
    let onCopyText: (String) -> Void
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
                        .foregroundStyle(CubbyGeminiTheme.accent)
                    Text(sentContextLabel(sentContext))
                        .font(.caption2.weight(.medium))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 4)
                .background(CubbyGeminiTheme.secondaryBackground, in: Capsule())
                .accessibilityIdentifier("cubby.gemini.sentContextBadge")
            }

            if let sentPulse = message.sentClassPulse {
                HStack(spacing: 4) {
                    Image(systemName: "waveform.path.ecg")
                        .font(.caption2)
                        .foregroundStyle(CubbyGeminiTheme.accent)
                    Text(
                        sentPulse.activeThemeName.map { "Class Pulse · \($0)" } ?? "Class Pulse"
                    )
                    .font(.caption2.weight(.medium))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 4)
                .background(CubbyGeminiTheme.secondaryBackground, in: Capsule())
                .accessibilityIdentifier("cubby.gemini.sentClassPulseBadge")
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
                    .foregroundStyle(CubbyGeminiTheme.bubbleForeground)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                    .background(
                        CubbyGeminiTheme.bubbleBackground,
                        in: RoundedRectangle(cornerRadius: 18, style: .continuous)
                    )
                    .frame(maxWidth: 300, alignment: .trailing)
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
                    .contextMenu {
                        Button {
                            onCopyText(message.text)
                        } label: {
                            Label("Copy", systemImage: "doc.on.doc")
                        }
                        if message.previewMaterialIds.isEmpty,
                           let onCreatePdf,
                           !store.isBusy,
                           !store.isOffline
                        {
                            Button {
                                onCreatePdf(message.id)
                            } label: {
                                Label("Create PDF", systemImage: "doc.richtext")
                            }
                        }
                    }

                if isLatestAssistant && !store.isBusy {
                    HStack(spacing: 4) {
                        Button {
                            onCopyText(message.text)
                        } label: {
                            Label(isCopied ? "Copied" : "Copy", systemImage: isCopied ? "checkmark" : "doc.on.doc")
                                .font(.caption.weight(.medium))
                                .foregroundStyle(.secondary)
                                .padding(.horizontal, 10)
                                .frame(minHeight: 44)
                                .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)

                        if message.previewMaterialIds.isEmpty, let onCreatePdf {
                            Button {
                                onCreatePdf(message.id)
                            } label: {
                                Label("Create PDF", systemImage: "doc.richtext")
                                    .font(.caption.weight(.medium))
                                    .foregroundStyle(store.isOffline ? Color.secondary : CubbyGeminiTheme.accent)
                                    .padding(.horizontal, 10)
                                    .frame(minHeight: 44)
                                    .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .disabled(store.isOffline)
                            .accessibilityIdentifier("cubby.gemini.createPdf.\(message.id)")
                        }
                    }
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
                                        .foregroundStyle(CubbyGeminiTheme.accent)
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
                                    CubbyGeminiTheme.triggerLightImpactHaptic()
                                    onPrintAsset(assetId)
                                } label: {
                                    Image(systemName: "printer")
                                        .font(.body)
                                        .foregroundStyle(CubbyGeminiTheme.accent)
                                        .frame(minWidth: 44, minHeight: 44)
                                        .contentShape(Rectangle())
                                }
                                .buttonStyle(.plain)
                                .accessibilityLabel("Print \(card.title)")
                                .accessibilityIdentifier("cubby.gemini.printCard.\(assetId)")
                            }
                        }
                        .background(
                            CubbyGeminiTheme.secondaryBackground,
                            in: RoundedRectangle(cornerRadius: 12, style: .continuous)
                        )
                    }
                }
            }
        }
    }

    private var toolActivityDisclosure: some View {
        VStack(alignment: .leading, spacing: 4) {
            Button {
                CubbyGeminiTheme.triggerSelectionHaptic()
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
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
                .background(CubbyGeminiTheme.secondaryBackground, in: Capsule())
                .frame(minHeight: 44, alignment: .leading)
                .contentShape(Rectangle())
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
        let allSucceeded = message.toolActivities.allSatisfy(\.succeeded)
        let prefix = allSucceeded ? "✓" : "!"
        return "\(prefix) Checked \(message.toolActivities.count) items in Vault"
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
                    .foregroundStyle(hasWarnings ? Color.orange : CubbyGeminiTheme.accent)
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
                .background(Color.orange.opacity(0.12), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
            }

            HStack(spacing: 10) {
                Button("Cancel", role: .cancel, action: onCancel)
                    .buttonStyle(.bordered)
                    .frame(maxWidth: .infinity, minHeight: 44)

                Button(action: onConfirm) {
                    Text(primaryButtonTitle)
                        .font(.subheadline.weight(.semibold))
                        .monospacedDigit()
                        .foregroundStyle(CubbyGeminiTheme.bubbleForeground)
                        .frame(maxWidth: .infinity, minHeight: 44)
                        .background(
                            CubbyGeminiTheme.bubbleBackground,
                            in: RoundedRectangle(cornerRadius: 12, style: .continuous)
                        )
                }
                .buttonStyle(.plain)
            }
        }
        .padding(16)
        .background(
            CubbyGeminiTheme.secondaryBackground,
            in: RoundedRectangle(cornerRadius: 16, style: .continuous)
        )
        .accessibilityIdentifier("cubby.gemini.printConfirmationCard")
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

            HStack(spacing: 10) {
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
        .background(
            CubbyGeminiTheme.secondaryBackground,
            in: RoundedRectangle(cornerRadius: 16, style: .continuous)
        )
    }
}
