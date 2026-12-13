import CubbyClient
import SwiftUI

/// **Lesson Detail** view (`ADR-0016`, Ticket 10).
///
/// Strictly follows `LessonDetailStore.sectionOrder` (`[.props, .assets, .notes]`) so physical
/// **Props** and linked 1-tap **Assets** (Quick Look / Play) sit at the very top above editable
/// aims/notes—reachable immediately between classes without scrolling past paragraphs.
public struct LessonDetailView: View {
    @Environment(\.dismiss) private var dismiss
    @State private var store: LessonDetailStore
    public let environment: CubbyAppEnvironment
    public let showsDismissButton: Bool

    public init(
        lessonId: String,
        client: CubbyClient,
        environment: CubbyAppEnvironment,
        showsDismissButton: Bool = false
    ) {
        self._store = State(
            initialValue: LessonDetailStore(
                lessonId: lessonId,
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
                            editableNotesSection(detail: detail)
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
                ToolbarItem(placement: .topBarTrailing) {
                    Button {
                        CubbyTheme.triggerLightImpactHaptic()
                        environment.presentPrintBatch(for: .lesson(lessonId: detail.summary.id))
                    } label: {
                        Image(systemName: "printer")
                            .frame(minWidth: 44, minHeight: 44)
                    }
                    .accessibilityLabel("Print \(detail.summary.title)")
                    .accessibilityIdentifier("cubby.lessonDetail.print")
                }
                #else
                ToolbarItem(placement: .automatic) {
                    Button {
                        environment.presentPrintBatch(for: .lesson(lessonId: detail.summary.id))
                    } label: {
                        Image(systemName: "printer")
                    }
                    .accessibilityLabel("Print \(detail.summary.title)")
                }
                #endif
            }
            if store.hasUnsavedChanges {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") {
                        Task {
                            if (try? await store.saveEdits()) != nil {
                                CubbyTheme.triggerSuccessHaptic()
                            }
                        }
                    }
                    .disabled(store.isSaving)
                }
            }
        }
        .task {
            await store.load()
        }
    }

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
        Section("Assets") {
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
        }
    }

    private func assetActionRow(asset: MobileAssetSummary) -> some View {
        let previewPath = asset.isMissing || asset.kind == .audio ? nil : asset.localFilePath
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
        }
    }

    // MARK: - Section 3: Editable Aims & Notes (Bottom)

    private func editableNotesSection(detail: MobileLessonDetail) -> some View {
        Section {
            TextField("Lesson Title", text: $store.draftTitle)
                .font(.headline)
                .frame(minHeight: 44)

            TextEditor(text: $store.draftAimsMarkdown)
                .font(.body)
                .frame(minHeight: 160)

            HStack {
                Button {
                    Task {
                        if (try? await store.saveEdits()) != nil {
                            CubbyTheme.triggerSuccessHaptic()
                        }
                    }
                } label: {
                    if store.isSaving {
                        ProgressView()
                            .frame(maxWidth: .infinity, minHeight: 44)
                    } else {
                        Text("Save Notes")
                            .font(.subheadline.weight(.semibold))
                            .frame(maxWidth: .infinity, minHeight: 44)
                    }
                }
                .buttonStyle(.borderedProminent)
                .tint(CubbyTheme.emerald)
                .disabled(!store.hasUnsavedChanges || store.isSaving)
            }

            if let confirmation = store.saveConfirmationMessage {
                Label(confirmation, systemImage: "checkmark.circle.fill")
                    .font(.footnote)
                    .foregroundStyle(CubbyTheme.emerald)
            }
            if let errorMessage = store.errorMessage {
                Text(errorMessage)
                    .font(.footnote)
                    .foregroundStyle(.red)
            }
        } header: {
            Text("Aims & Notes")
        } footer: {
            if !detail.themes.isEmpty {
                Text("Themes: \(detail.themes.map(\.name).joined(separator: ", "))")
            }
        }
    }
}

// MARK: - Asset Detail View

/// **Asset Detail** view with 1-tap Quick Look / Audio Playback, **Already Made** toggle,
/// **Prep Steps** summary, linked **Lessons**, and editable notes persisted via `CubbyClient`.
public struct AssetDetailView: View {
    @Environment(\.dismiss) private var dismiss
    @State private var store: AssetDetailStore
    private let client: CubbyClient
    public let environment: CubbyAppEnvironment
    public let showsDismissButton: Bool

    public init(
        assetId: String,
        client: CubbyClient,
        environment: CubbyAppEnvironment,
        showsDismissButton: Bool = false
    ) {
        self.client = client
        self._store = State(
            initialValue: AssetDetailStore(
                assetId: assetId,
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
        }
        .task {
            await store.load()
        }
    }

    private func assetDetailForm(detail: MobileAssetDetail, previewHeight: CGFloat) -> some View {
        let asset = detail.asset
        return Form {
            if asset.isMissing {
                Label("Missing File", systemImage: "exclamationmark.triangle")
                    .foregroundStyle(.secondary)
            } else if let path = asset.localFilePath {
                Section {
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
                TextField("Asset Title", text: $store.draftTitle)
                    .font(.headline)
                    .frame(minHeight: 44)

                TextEditor(text: $store.draftNotesMarkdown)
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
