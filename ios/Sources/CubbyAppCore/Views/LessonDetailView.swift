import CubbyClient
import CubbyGemini
#if canImport(PhotosUI)
import PhotosUI
#endif
import SwiftUI
#if os(iOS)
import UIKit
#endif
import UniformTypeIdentifiers

/// **Lesson Detail** view (`ADR-0016`, Ticket 10).
///
/// Strictly follows `LessonDetailStore.sectionOrder` (`[.props, .assets, .notes]`) so physical
/// **Props** and linked 1-tap **Assets** (Quick Look / Play) sit at the very top above rendered
/// aims/notes—reachable immediately between classes without scrolling past paragraphs.
public struct LessonDetailView: View {
    @Environment(\.dismiss) private var dismiss
    @State private var store: LessonDetailStore
    @State private var editing = false
    @State private var reflectionTarget: LessonReflectionDraftTarget?
    @State private var shareSelectionTarget: AssetShareSelectionTarget?
    @AppStorage("lesson.readingSize") private var readingSize = LessonReadingSize.large
    #if os(iOS)
    @Environment(\.scenePhase) private var scenePhase
    @State private var keepAwake = false
    @State private var previousIdleSetting: Bool?
    #endif
    public let environment: CubbyAppEnvironment
    public let showsDismissButton: Bool

    public init(
        lessonId: String,
        slotContext: LessonSlotContext? = nil,
        client: CubbyClient,
        environment: CubbyAppEnvironment,
        showsDismissButton: Bool = false
    ) {
        self._store = State(
            initialValue: LessonDetailStore(
                lessonId: lessonId,
                slotContext: slotContext,
                activeClassId: environment.classStore?.selectedClass?.id,
                client: client,
                onVaultDidMutate: {
                    environment.scheduleLiveRefresh()
                }
            )
        )
        self.environment = environment
        self.showsDismissButton = showsDismissButton
    }

    public var body: some View {
        Group {
            if let detail = store.detail {
                Form {
                    ForEach(LessonDetailStore.sectionOrder, id: \.self) { section in
                        switch section {
                        case .props:
                            propsSection(props: detail.props)
                        case .assets:
                            linkedAssetsSection(detail: detail)
                        case .notes:
                            notesSection(detail: detail)
                        case .reflections:
                            reflectionsSection(detail: detail)
                        }
                    }
                }
                .thumbnailViewport()
            } else if store.isLoading {
                ProgressView("Loading Lesson…")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ContentUnavailableView(
                    "Lesson Unavailable",
                    systemImage: "book.closed",
                    description: Text(store.errorMessage ?? "This Lesson could not be loaded.")
                )
            }
        }
        .navigationTitle(store.detail?.summary.title ?? "Lesson")
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
        .toolbar {
            if showsDismissButton {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Done") { dismiss() }
                }
            }
            if let detail = store.detail {
                #if os(iOS)
                ToolbarItemGroup(placement: .topBarTrailing) {
                    Button {
                        CubbyTheme.triggerLightImpactHaptic()
                        environment.presentPrintBatch(for: .lesson(lessonId: detail.summary.id))
                    } label: {
                        Image(systemName: "printer")
                            .frame(minWidth: 44, minHeight: 44)
                    }
                    .accessibilityLabel("Print \(detail.summary.title)")
                    .accessibilityIdentifier("cubby.lessonDetail.print")

                    moreMenu(detail: detail)
                }
                #else
                ToolbarItemGroup(placement: .automatic) {
                    Button {
                        environment.presentPrintBatch(for: .lesson(lessonId: detail.summary.id))
                    } label: {
                        Image(systemName: "printer")
                    }
                    .accessibilityLabel("Print \(detail.summary.title)")

                    moreMenu(detail: detail)
                }
                #endif
            }
        }
        .sheet(isPresented: $editing, onDismiss: store.discardEdits) {
            LessonNotesEditor(store: store)
        }
        .cubbyAssetShareSelectionSheet(target: $shareSelectionTarget, environment: environment)
        .sheet(item: $reflectionTarget) { target in
            if let activeClient = environment.client {
                LessonReflectionComposerSheet(
                    target: target,
                    client: activeClient,
                    availableClasses: environment.classStore?.activeClasses ?? [],
                    onSaved: { _ in
                        Task {
                            await store.loadReflections(
                                activeClassId: environment.classStore?.selectedClass?.id
                            )
                            environment.scheduleLiveRefresh()
                        }
                    },
                    onDeleted: { _ in
                        Task {
                            await store.loadReflections(
                                activeClassId: environment.classStore?.selectedClass?.id
                            )
                            environment.scheduleLiveRefresh()
                        }
                    }
                )
            }
        }
        .sheet(
            isPresented: Binding(
                get: { environment.isLessonGeminiSheetPresented },
                set: { environment.isLessonGeminiSheetPresented = $0 }
            ),
            onDismiss: {
                environment.syncGeminiPresentationMode()
            }
        ) {
            LessonGeminiSheetHost(
                environment: environment,
                lessonId: store.lessonId,
                slotContext: store.slotContext
            )
            .presentationDetents([.large])
            .presentationDragIndicator(.visible)
        }
        .overlay(alignment: .top) {
            if let geminiStore = environment.geminiStore,
               let banner = geminiStore.activeBanner,
               !environment.isLessonGeminiSheetPresented,
               (environment.presentedLesson != nil || environment.presentedAssetId != nil)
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
        .modifier(LessonGeminiConflictAttachment(environment: environment))
        .task {
            if store.detail == nil { await store.load() }
        }
        #if os(iOS)
        .onChange(of: keepAwake && scenePhase == .active && !editing, initial: true) {
            _, active in
            setScreenAwake(active)
        }
        .onAppear { setScreenAwake(keepAwake && scenePhase == .active && !editing) }
        .onDisappear { setScreenAwake(false) }
        #endif
    }

    private func moreMenu(detail: MobileLessonDetail) -> some View {
        Menu {
            if environment.geminiStore?.hasConfiguredAPIKey == true {
                Section {
                    Button {
                        CubbyTheme.triggerLightImpactHaptic()
                        environment.requestAskGeminiFromLesson(
                            lessonId: detail.summary.id,
                            slotContext: store.slotContext
                        )
                    } label: {
                        Label("Ask Gemini", systemImage: "sparkles")
                    }
                    .accessibilityIdentifier("cubby.lessonDetail.askGemini")
                }
            }

            Section("Text size") {
                Picker("Text Size", selection: $readingSize) {
                    ForEach(LessonReadingSize.allCases, id: \.self) { size in
                        Text(size.rawValue).tag(size)
                    }
                }
                .pickerStyle(.inline)
            }

            #if os(iOS)
            Section {
                Toggle("Keep Screen Awake", isOn: $keepAwake)
            }
            #endif
        } label: {
            Label("More", systemImage: "ellipsis")
                .frame(minWidth: 44, minHeight: 44)
        }
        .accessibilityLabel("More")
        .accessibilityIdentifier("cubby.lessonDetail.more")
    }
    #if os(iOS)
    private func setScreenAwake(_ active: Bool) {
        if active, previousIdleSetting == nil {
            previousIdleSetting = UIApplication.shared.isIdleTimerDisabled
            UIApplication.shared.isIdleTimerDisabled = true
        } else if !active, let previousIdleSetting {
            UIApplication.shared.isIdleTimerDisabled = previousIdleSetting
            self.previousIdleSetting = nil
        }
    }
    #endif

    // MARK: - Section 1: Props (Top)

    private func propsSection(props: [MobilePropItem]) -> some View {
        Section("Props") {
            if props.isEmpty {
                Text("No physical Props required for this Lesson.")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            } else {
                ForEach(props, id: \.id) { prop in
                    HStack(spacing: 10) {
                        Image(systemName: "shippingbox")
                            .font(.subheadline)
                            .foregroundStyle(CubbyTheme.emerald)
                        Text(prop.label)
                            .font(.body)
                            .foregroundStyle(.primary)
                    }
                    .frame(minHeight: 36)
                }
            }
        }
    }

    // MARK: - Section 2: Linked Assets & Asset Groups (1-Tap Quick Look / Play)

    private func linkedAssetsSection(detail: MobileLessonDetail) -> some View {
        let allAssets = store.allLinkedAssets
        return Section {
            if detail.assets.isEmpty && detail.assetGroups.isEmpty {
                Text("No Assets linked to this Lesson.")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
            } else {
                ForEach(detail.assets, id: \.id) { asset in
                    assetActionRow(asset: asset)
                }

                ForEach(detail.assetGroups, id: \.id) { group in
                    VStack(alignment: .leading, spacing: 6) {
                        HStack {
                            Label(group.title, systemImage: "square.stack.3d.up.fill")
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(.primary)
                            Spacer()
                            if group.assets.contains(where: AssetSharePreparation.isShareable) {
                                Menu {
                                    Button {
                                        CubbyTheme.triggerLightImpactHaptic()
                                        environment.shareAssets(group.assets)
                                    } label: {
                                        Label("Share All (\(group.assets.count))", systemImage: "square.and.arrow.up")
                                    }
                                    .accessibilityIdentifier("cubby.lessonDetail.shareGroupAll.\(group.id)")

                                    Button {
                                        shareSelectionTarget = AssetShareSelectionTarget(
                                            id: "lesson-group-\(group.id)",
                                            title: group.title,
                                            assets: group.assets
                                        )
                                    } label: {
                                        Label("Select to Share…", systemImage: "checklist")
                                    }
                                    .accessibilityIdentifier("cubby.lessonDetail.shareGroupSelect.\(group.id)")
                                } label: {
                                    Image(systemName: "square.and.arrow.up")
                                        .font(.subheadline)
                                        .foregroundStyle(CubbyTheme.emerald)
                                        .frame(minWidth: 44, minHeight: 44)
                                        .contentShape(Rectangle())
                                }
                                .accessibilityLabel("Share \(group.title)")
                                .accessibilityIdentifier("cubby.lessonDetail.shareGroup.\(group.id)")
                            }

                            Button {
                                CubbyTheme.triggerLightImpactHaptic()
                                environment.presentPrintBatch(for: .assetGroup(groupId: group.id))
                            } label: {
                                Image(systemName: "printer")
                                    .font(.subheadline)
                                    .foregroundStyle(CubbyTheme.emerald)
                                    .frame(minWidth: 44, minHeight: 44)
                                    .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .accessibilityLabel("Print \(group.title)")
                            .accessibilityIdentifier("cubby.lessonDetail.printGroup.\(group.id)")
                        }
                        ForEach(group.assets, id: \.id) { childAsset in
                            assetActionRow(asset: childAsset)
                        }
                    }
                    .padding(.vertical, 2)
                }
            }
        } header: {
            HStack {
                Text("Assets")
                Spacer()
                if allAssets.contains(where: AssetSharePreparation.isShareable) {
                    Menu {
                        Button {
                            CubbyTheme.triggerLightImpactHaptic()
                            environment.shareAssets(allAssets)
                        } label: {
                            Label("Share All (\(allAssets.count))", systemImage: "square.and.arrow.up")
                        }
                        .accessibilityIdentifier("cubby.lessonDetail.shareAllAssets")

                        Button {
                            shareSelectionTarget = AssetShareSelectionTarget(
                                id: "lesson-\(detail.summary.id)",
                                title: detail.summary.title,
                                assets: allAssets
                            )
                        } label: {
                            Label("Select Attachments…", systemImage: "checklist")
                        }
                        .accessibilityIdentifier("cubby.lessonDetail.selectAssetsToShare")
                    } label: {
                        Label("Share", systemImage: "square.and.arrow.up")
                            .textCase(nil)
                            .font(.subheadline.weight(.medium))
                            .foregroundStyle(CubbyTheme.emerald)
                            .frame(minHeight: 44)
                    }
                    .accessibilityLabel("Share Lesson attachments")
                    .accessibilityIdentifier("cubby.lessonDetail.shareAssetsMenu")
                }
            }
        }
    }

    private func assetActionRow(asset: MobileAssetSummary) -> some View {
        let previewPath = asset.thumbnailPath
        return HStack(spacing: 10) {
            Button {
                environment.openAssetQuickAction(asset)
            } label: {
                HStack(spacing: 10) {
                    if let path = previewPath {
                        FileThumbnail(
                            environment: environment, path: path,
                            symbol: CubbyTheme.symbolName(for: asset.kind),
                            size: CGSize(width: 44, height: 56)
                        )
                    } else {
                        Image(systemName: CubbyTheme.symbolName(for: asset.kind))
                            .font(.body.weight(.semibold))
                            .foregroundStyle(CubbyTheme.emerald)
                            .frame(width: 24)
                    }

                    VStack(alignment: .leading, spacing: 2) {
                        Text(asset.title)
                            .accessibilityLabel(previewPath == nil ? asset.title : "Preview \(asset.title)")
                            .font(.body)
                            .foregroundStyle(.primary)
                            .multilineTextAlignment(.leading)
                        HStack(spacing: 6) {
                            Text(CubbyTheme.kindLabel(for: asset.kind))
                                .font(.caption)
                                .foregroundStyle(.secondary)
                            if asset.alreadyMade {
                                Text("Already Made")
                                    .font(.caption.weight(.medium))
                                    .foregroundStyle(CubbyTheme.emerald)
                            }
                            if asset.isMissing {
                                Text("Missing locally")
                                    .font(.caption)
                                    .foregroundStyle(.orange)
                            }
                        }
                    }
                    Spacer()
                }
                .frame(minHeight: 44)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)

            if asset.kind == .audio {
                let isPlaying = environment.audioPlayerStore.isPlaying(assetId: asset.id)
                Button {
                    CubbyTheme.triggerLightImpactHaptic()
                    environment.openAssetQuickAction(asset)
                } label: {
                    Image(systemName: isPlaying ? "pause.circle.fill" : "play.circle.fill")
                        .font(.title2)
                        .foregroundStyle(CubbyTheme.emerald)
                        .frame(minWidth: 44, minHeight: 44)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(isPlaying ? "Pause \(asset.title)" : "Play \(asset.title)")
            }

            if AssetSharePreparation.isShareable(asset) {
                Button {
                    CubbyTheme.triggerLightImpactHaptic()
                    environment.shareAsset(asset)
                } label: {
                    Image(systemName: "square.and.arrow.up")
                        .font(.subheadline)
                        .foregroundStyle(CubbyTheme.emerald)
                        .frame(minWidth: 44, minHeight: 44)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Share \(asset.title)")
                .accessibilityIdentifier("cubby.lessonDetail.shareAsset.\(asset.id)")
            }
        }
        .contextMenu {
            if AssetSharePreparation.isShareable(asset) {
                Button {
                    environment.shareAsset(asset)
                } label: {
                    Label("Share", systemImage: "square.and.arrow.up")
                }
            }
        }
    }

    private func notesSection(detail: MobileLessonDetail) -> some View {
        Section {
            let notes = detail.summary.aimsMarkdown
            if notes.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                Button("Add lesson notes") { editing = true }
            } else {
                GeminiMarkdownView(source: notes)
                    .equatable()
                    .font(.body)
                    .lineSpacing(4)
                    .dynamicTypeSize(readingSize.minimum...)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.vertical, 6)
                    .textSelection(.enabled)
            }
        } header: {
            HStack {
                Text("Aims & Notes")
                Spacer()
                Button("Edit") { editing = true }
                    .textCase(nil)
                    .frame(minHeight: 44)
                    .accessibilityLabel("Edit lesson title and notes")
            }
        } footer: {
            if !detail.themes.isEmpty {
                Text("Themes: \(detail.themes.map(\.name).joined(separator: ", "))")
            }
        }
    }

    // MARK: - Section 4: Lesson Reflections (`ADR-0021`)

    private func reflectionsSection(detail: MobileLessonDetail) -> some View {
        Section {
            if store.reflections.isEmpty {
                Button {
                    reflectionTarget = LessonReflectionDraftTarget(
                        lessonId: detail.summary.id,
                        lessonTitle: detail.summary.title,
                        defaultTaughtOn: store.slotContext?.date,
                        defaultClassId: environment.classStore?.selectedClass?.id
                    )
                } label: {
                    Label("Add reflection", systemImage: "square.and.pencil")
                        .font(.subheadline)
                }
                .accessibilityIdentifier("cubby.lessonDetail.addReflectionEmpty")
            } else {
                ForEach(store.reflections) { reflection in
                    LessonReflectionRow(reflection: reflection) {
                        reflectionTarget = LessonReflectionDraftTarget(
                            lessonId: detail.summary.id,
                            lessonTitle: detail.summary.title,
                            defaultTaughtOn: reflection.taughtOn,
                            defaultClassId: reflection.classId ?? environment.classStore?.selectedClass?.id,
                            editingReflection: reflection
                        )
                    }
                    .swipeActions(edge: .trailing, allowsFullSwipe: true) {
                        Button(role: .destructive) {
                            Task {
                                try? await store.deleteReflection(id: reflection.id)
                            }
                        } label: {
                            Label("Delete", systemImage: "trash")
                        }
                    }
                }
            }

            if let reflectionError = store.reflectionError {
                Text(reflectionError)
                    .font(.footnote)
                    .foregroundStyle(.red)
            }
        } header: {
            HStack {
                Text(store.reflections.isEmpty ? "Reflections" : "Reflections (\(store.reflections.count))")
                Spacer()
                Button("Add") {
                    reflectionTarget = LessonReflectionDraftTarget(
                        lessonId: detail.summary.id,
                        lessonTitle: detail.summary.title,
                        defaultTaughtOn: store.slotContext?.date,
                        defaultClassId: environment.classStore?.selectedClass?.id
                    )
                }
                .textCase(nil)
                .frame(minHeight: 44)
                .accessibilityLabel("Add Lesson Reflection")
                .accessibilityIdentifier("cubby.lessonDetail.addReflection")
            }
        } footer: {
            Text("Dated post-teaching notes stay internal (excluded from exported Bundles) and softly guide AI planning.")
        }
    }
}

private struct LessonGeminiSheetHost: View {
    let environment: CubbyAppEnvironment
    let lessonId: String
    let slotContext: LessonSlotContext?
    @State private var nestedPrintTarget: MobilePrintBatchTarget?

    var body: some View {
        NavigationStack {
            if let geminiStore = environment.geminiStore {
                GeminiTabView(
                    store: geminiStore,
                    isSheetPresentation: true,
                    onDismissSheet: {
                        environment.isLessonGeminiSheetPresented = false
                    },
                    onPrintAsset: { assetId in
                        nestedPrintTarget = .asset(assetId: assetId)
                    },
                    onPrintLocalPdf: { filePath, title in
                        nestedPrintTarget = .localPdf(filePath: filePath, title: title)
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
        .tint(CubbyTheme.emerald)
        .sheet(item: $nestedPrintTarget) { target in
            if let coordinator = environment.printCoordinator {
                PrintBatchSheetHost(target: target, coordinator: coordinator, environment: environment)
                    .id(target.id)
            }
        }
        .onAppear {
            environment.geminiStore?.setPresentationMode(
                .lessonSheet(lessonId: lessonId, slot: slotContext?.asPlanningSlotOrigin)
            )
        }
    }
}

private struct LessonGeminiConflictAttachment: ViewModifier {
    let environment: CubbyAppEnvironment

    func body(content: Content) -> some View {
        if let geminiStore = environment.geminiStore {
            content.geminiActiveRequestConflict(
                store: geminiStore,
                handlesConflict: { conflict in
                    if case .contextualNewChat = conflict.pendingDestination {
                        return true
                    }
                    return false
                },
                onReturnToActive: {
                    environment.isLessonGeminiSheetPresented = true
                },
                onContinueAfterCancel: { destination in
                    if case .contextualNewChat = destination {
                        environment.isLessonGeminiSheetPresented = true
                    }
                }
            )
        } else {
            content
        }
    }
}
enum LessonReadingSize: String, CaseIterable {
    case standard = "Standard"
    case large = "Large"
    case extraLarge = "Extra Large"

    var minimum: DynamicTypeSize {
        switch self {
        case .standard: .xSmall
        case .large: .xxLarge
        case .extraLarge: .xxxLarge
        }
    }
}

private struct LessonNotesEditor: View {
    @Environment(\.dismiss) private var dismiss
    @Bindable var store: LessonDetailStore
    @State private var confirmDiscard = false

    var body: some View {
        NavigationStack {
            Form {
                Section("Lesson Title") {
                    TextField("Lesson Title", text: $store.draftTitle)
                        .font(.headline)
                }
                Section("Aims & Notes") {
                    TextEditor(text: $store.draftAimsMarkdown)
                        .frame(minHeight: 260)
                        .accessibilityLabel("Aims and notes")
                }
                if let error = store.errorMessage {
                    Text(error).foregroundStyle(.red)
                }
            }
            .disabled(store.isSaving)
            .navigationTitle("Edit Lesson")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") {
                        if store.hasUnsavedChanges { confirmDiscard = true }
                        else { dismiss() }
                    }
                    .disabled(store.isSaving)
                    .confirmationDialog("Discard changes?", isPresented: $confirmDiscard) {
                        Button("Discard Changes", role: .destructive) { dismiss() }
                    }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") {
                        Task {
                            if (try? await store.saveEdits()) != nil {
                                CubbyTheme.triggerSuccessHaptic()
                                dismiss()
                            }
                        }
                    }
                    .disabled(store.isSaving || !store.hasUnsavedChanges ||
                              store.draftTitle.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
        }
        .interactiveDismissDisabled(store.hasUnsavedChanges || store.isSaving)
    }
}

// MARK: - Asset Detail View

/// **Asset Detail** view with 1-tap Quick Look / Audio Playback, **Already Made** toggle,
/// **Prep Steps** summary, linked **Lessons**, and editable notes persisted via `CubbyClient`.
public struct AssetDetailView: View {
    @Environment(\.dismiss) private var dismiss
    @State private var replacementController: AssetFileReplacementController
    @State private var isFileImporterPresented = false
    @State private var isPhotosPickerPresented = false
    #if canImport(PhotosUI)
    @State private var selectedPhotoItem: PhotosPickerItem?
    #endif
    private let client: CubbyClient
    public let environment: CubbyAppEnvironment
    public let showsDismissButton: Bool

    private var store: AssetDetailStore {
        replacementController.detailStore
    }

    public init(
        assetId: String,
        client: CubbyClient,
        environment: CubbyAppEnvironment,
        showsDismissButton: Bool = false
    ) {
        self.client = client
        self._replacementController = State(
            initialValue: AssetFileReplacementController(
                assetId: assetId,
                client: client,
                environment: environment
            )
        )
        self.environment = environment
        self.showsDismissButton = showsDismissButton
    }

    public var body: some View {
        Group {
            if let detail = store.detail {
                GeometryReader { viewport in
                    assetDetailForm(detail: detail, previewHeight: max(44, viewport.size.height * 0.4))
                }
            } else if store.isLoading {
                ProgressView("Loading Asset…")
            } else {
                ContentUnavailableView(
                    "Asset Unavailable",
                    systemImage: "doc",
                    description: Text(store.errorMessage ?? "This Asset could not be loaded.")
                )
            }
        }
        .navigationTitle(store.detail?.asset.title ?? "Asset")
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
        .toolbar {
            if showsDismissButton {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Done") { dismiss() }
                }
            }
            if let asset = store.detail?.asset {
                #if os(iOS)
                ToolbarItem(placement: .topBarTrailing) {
                    Button {
                        CubbyTheme.triggerLightImpactHaptic()
                        environment.shareAsset(asset)
                    } label: {
                        Image(systemName: "square.and.arrow.up")
                            .frame(minWidth: 44, minHeight: 44)
                    }
                    .disabled(!AssetSharePreparation.isShareable(asset))
                    .accessibilityLabel("Share \(asset.title)")
                    .accessibilityIdentifier("cubby.assetDetail.share")
                }
                #else
                ToolbarItem(placement: .automatic) {
                    Button {
                        environment.shareAsset(asset)
                    } label: {
                        Image(systemName: "square.and.arrow.up")
                    }
                    .disabled(!AssetSharePreparation.isShareable(asset))
                    .accessibilityLabel("Share \(asset.title)")
                    .accessibilityIdentifier("cubby.assetDetail.share")
                }
                #endif
            }
        }
        .task {
            await store.load()
        }
        .fileImporter(
            isPresented: $isFileImporterPresented,
            allowedContentTypes: [.item],
            allowsMultipleSelection: false
        ) { result in
            switch result {
            case .success(let urls):
                guard let url = urls.first else { return }
                Task { await replacementController.prepareFromImportedFile(url) }
            case .failure(let error):
                replacementController.recordPickerError(error.localizedDescription)
            }
        }
        #if canImport(PhotosUI)
        .photosPicker(
            isPresented: $isPhotosPickerPresented,
            selection: $selectedPhotoItem,
            matching: .images
        )
        .onChange(of: selectedPhotoItem) { _, newItem in
            guard let newItem else { return }
            selectedPhotoItem = nil
            Task { await replacementController.prepareFromPhoto(newItem) }
        }
        #endif
        .sheet(item: $replacementController.pendingReplacement) { pending in
            ReplaceAssetFileConfirmSheet(
                preflight: pending.preflight,
                onConfirm: { resetPrepProgress in
                    try await replacementController.confirmReplacement(
                        pending,
                        resetPrepProgress: resetPrepProgress
                    )
                },
                onCompleted: { _ in
                    CubbyTheme.triggerSuccessHaptic()
                }
            )
            .onDisappear {
                Task { await replacementController.cleanupStagedDirectory(pending.cleanupDirectory) }
            }
        }
    }

    private func assetDetailForm(detail: MobileAssetDetail, previewHeight: CGFloat) -> some View {
        let asset = detail.asset
        return Form {
            if asset.kind != .text {
                Section {
                    if asset.isMissing {
                        Label("Missing File", systemImage: "exclamationmark.triangle")
                            .foregroundStyle(.secondary)
                    } else if let path = asset.localFilePath {
                        if asset.kind == .audio {
                            let playing = environment.audioPlayerStore.isPlaying(assetId: asset.id)
                            Button {
                                CubbyTheme.triggerLightImpactHaptic()
                                environment.openAssetQuickAction(asset)
                            } label: {
                                Label(playing ? "Pause Audio" : "Play Audio", systemImage: playing ? "pause.fill" : "play.fill")
                                    .font(.headline)
                                    .frame(maxWidth: .infinity, minHeight: 44)
                            }
                            .buttonStyle(.borderedProminent)
                            .tint(CubbyTheme.emerald)
                        } else {
                            GeometryReader { row in
                                Button {
                                    CubbyTheme.triggerLightImpactHaptic()
                                    environment.openAssetQuickAction(asset)
                                } label: {
                                    FileThumbnail(
                                        environment: environment, path: path,
                                        symbol: CubbyTheme.symbolName(for: asset.kind),
                                        size: row.size, alwaysFit: true
                                    )
                                }
                                .buttonStyle(.plain)
                                .accessibilityLabel("Preview \(asset.title)")
                            }
                            .frame(height: previewHeight)
                        }

                        if isPrintableAsset(asset) {
                            Button {
                                CubbyTheme.triggerLightImpactHaptic()
                                environment.presentPrintBatch(for: .asset(assetId: detail.asset.id))
                            } label: {
                                Label("Print", systemImage: "printer")
                                    .font(.headline)
                                    .frame(maxWidth: .infinity, minHeight: 44)
                            }
                            .buttonStyle(.bordered)
                            .tint(CubbyTheme.emerald)
                            .accessibilityIdentifier("cubby.assetDetail.print")
                        }
                    }

                    replaceFileActionControl

                    if replacementController.isBusy {
                        HStack(spacing: 8) {
                            ProgressView()
                                .controlSize(.small)
                            Text(replacementController.isPreparingReplacement ? "Checking replacement file…" : "Replacing file…")
                                .font(.footnote)
                                .foregroundStyle(.secondary)
                        }
                    }

                    if let feedback = store.replaceFeedbackMessage {
                        Label(feedback, systemImage: "checkmark.circle.fill")
                            .font(.footnote)
                            .foregroundStyle(CubbyTheme.emerald)
                            .accessibilityIdentifier("cubby.assetDetail.replaceFeedback")
                    }

                    if let replacementErrorMessage = replacementController.errorMessage {
                        Label(replacementErrorMessage, systemImage: "exclamationmark.triangle.fill")
                            .font(.footnote)
                            .foregroundStyle(.red)
                            .accessibilityIdentifier("cubby.assetDetail.replaceError")
                    }
                }
            }

            Section("Preparation") {
                Toggle(
                    "Already Made",
                    isOn: Binding(
                        get: { detail.asset.alreadyMade },
                        set: { newValue in
                            CubbyTheme.triggerSuccessHaptic()
                            Task { await store.setAlreadyMade(newValue) }
                        }
                    )
                )
                .tint(CubbyTheme.emerald)
                .frame(minHeight: 44)

                if detail.asset.prepNoPrepNeeded {
                    Text("Marked as no prep needed.")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                } else if !detail.asset.prepSteps.isEmpty {
                    HStack(spacing: 6) {
                        Text("Prep Steps")
                            .foregroundStyle(.secondary)
                        Spacer()
                        Text(detail.asset.prepSteps.joined(separator: " · "))
                            .font(.subheadline)
                    }
                }
            }

            if !detail.linkedLessons.isEmpty {
                Section("Linked Lessons") {
                    ForEach(detail.linkedLessons, id: \.id) { lesson in
                        NavigationLink {
                            LessonDetailView(
                                lessonId: lesson.id,
                                client: client,
                                environment: environment,
                                showsDismissButton: false
                            )
                        } label: {
                            Label(lesson.title, systemImage: "book.closed")
                                .foregroundStyle(.primary)
                                .frame(minHeight: 44, alignment: .leading)
                        }
                    }
                }
            }

            Section("Title & Notes") {
                @Bindable var editableStore = store
                TextField("Asset Title", text: $editableStore.draftTitle)
                    .font(.headline)
                    .frame(minHeight: 44)

                TextEditor(text: $editableStore.draftNotesMarkdown)
                    .font(.body)
                    .frame(minHeight: 140)

                Button {
                    Task {
                        if (try? await store.saveEdits()) != nil {
                            CubbyTheme.triggerSuccessHaptic()
                        }
                    }
                } label: {
                    Text("Save Changes")
                        .font(.subheadline.weight(.semibold))
                        .frame(maxWidth: .infinity, minHeight: 44)
                }
                .buttonStyle(.borderedProminent)
                .tint(CubbyTheme.emerald)
                .disabled(!store.hasUnsavedChanges || store.isSaving)

                if let confirmation = store.saveConfirmationMessage {
                    Label(confirmation, systemImage: "checkmark.circle.fill")
                        .font(.footnote)
                        .foregroundStyle(CubbyTheme.emerald)
                }
            }
        }
        .thumbnailViewport()
    }

    private var replaceFileActionControl: some View {
        Menu {
            Button {
                replacementController.clearError()
                isFileImporterPresented = true
            } label: {
                Label("Choose from Files…", systemImage: "folder")
            }
            .accessibilityIdentifier("cubby.assetDetail.replaceFromFiles")

            #if canImport(PhotosUI)
            Button {
                replacementController.clearError()
                isPhotosPickerPresented = true
            } label: {
                Label("Choose from Photos…", systemImage: "photo.on.rectangle")
            }
            .accessibilityIdentifier("cubby.assetDetail.replaceFromPhotos")
            #endif
        } label: {
            Label("Replace File", systemImage: "arrow.triangle.2.circlepath")
                .font(.subheadline.weight(.semibold))
                .frame(maxWidth: .infinity, minHeight: 44)
        }
        .buttonStyle(.bordered)
        .tint(CubbyTheme.emerald)
        .disabled(replacementController.isBusy)
        .accessibilityIdentifier("cubby.assetDetail.replaceFile")
    }

    private func isPrintableAsset(_ asset: MobileAssetSummary) -> Bool {
        guard !asset.isMissing else { return false }
        switch asset.kind {
        case .pdf, .image, .office:
            return true
        case .audio, .text, .other:
            return false
        }
    }
}
