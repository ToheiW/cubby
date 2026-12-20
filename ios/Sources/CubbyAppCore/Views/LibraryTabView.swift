import CubbyClient
import SwiftUI

/// Tab 3 — **Library** (`ADR-0016`, Ticket 10).
///
/// Features:
/// - Native `.searchable` supporting mixed English & Chinese (CJK) queries via `CubbyClient.searchVault`
/// - Pinned **Inbox** highlight row with **Emerald** count badge + quick mobile triage sheet
/// - Segmented switch across **Assets**, **Lessons**, and colored **Themes**
public struct LibraryTabView: View {
    @Bindable public var store: LibraryStore
    public let environment: CubbyAppEnvironment

    @State private var expandedGroupIDs: Set<String> = []
    @State private var shareSelectionTarget: AssetShareSelectionTarget?

    public init(store: LibraryStore, environment: CubbyAppEnvironment) {
        self.store = store
        self.environment = environment
    }

    public var body: some View {
        List {
            if store.isShowingSearchResults {
                searchResultsSections
            } else {
                pinnedInboxSection
                segmentPickerSection
                activeSegmentSections
            }
        }
        #if os(iOS)
        .listStyle(.insetGrouped)
        #endif
        .thumbnailViewport()
        .compactTabNavigationTitle("Library")
        .searchable(
            text: $store.searchQuery,
            prompt: "Search lessons, assets, 中文…"
        )
        .onChange(of: store.searchQuery) { _, newValue in
            Task { await store.performSearch(query: newValue) }
        }
        .refreshable {
            await store.refresh()
        }
        .sheet(
            isPresented: Binding(
                get: { environment.isInboxSheetPresented },
                set: { environment.isInboxSheetPresented = $0 }
            )
        ) {
            InboxTriageSheetView(store: store, environment: environment)
                .audioMiniPlayer(environment.audioPlayerStore)
        }
        .cubbyAssetShareSelectionSheet(target: $shareSelectionTarget, environment: environment)
        .task {
            if store.libraryView == nil {
                await store.load()
            }
        }
    }

    // MARK: - Pinned Inbox Highlight Row

    private var pinnedInboxSection: some View {
        Section {
            Button {
                environment.isInboxSheetPresented = true
            } label: {
                HStack(spacing: 12) {
                    Image(systemName: "tray.and.arrow.down.fill")
                        .font(.title3)
                        .foregroundStyle(CubbyTheme.emerald)
                        .frame(width: 28)

                    VStack(alignment: .leading, spacing: 2) {
                        Text("Inbox")
                            .font(.headline)
                            .foregroundStyle(.primary)
                        Text(
                            store.inboxCount == 0
                                ? "All caught up — files shared from iOS appear here."
                                : "\(store.inboxCount) file\(store.inboxCount == 1 ? "" : "s") awaiting triage"
                        )
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                    }

                    Spacer()

                    if store.inboxCount > 0 {
                        Text("\(store.inboxCount)")
                            .font(.subheadline.weight(.semibold))
                            .monospacedDigit()
                            .foregroundStyle(.white)
                            .padding(.horizontal, 10)
                            .padding(.vertical, 4)
                            .background(CubbyTheme.emerald, in: Capsule())
                    }

                    Image(systemName: "chevron.right")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.tertiary)
                }
                .frame(minHeight: 48)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Inbox, \(store.inboxCount) files awaiting triage")
            .accessibilityIdentifier("cubby.library.inboxRow")
        }
    }

    // MARK: - Segmented Switch & Active Theme Filter

    private var segmentPickerSection: some View {
        Section {
            Picker("Library View", selection: $store.selectedSegment) {
                ForEach(LibrarySegment.allCases) { segment in
                    Text(segment.title).tag(segment)
                }
            }
            .pickerStyle(.segmented)
            .listRowInsets(EdgeInsets(top: 6, leading: 16, bottom: 6, trailing: 16))
            .listRowBackground(Color.clear)

            if let selectedTheme = store.selectedTheme, store.selectedSegment != .themes {
                HStack(spacing: 8) {
                    Circle()
                        .fill(CubbyTheme.color(for: selectedTheme.color))
                        .frame(width: 10, height: 10)
                    Text("Filtered by \(selectedTheme.name)")
                        .font(.footnote.weight(.medium))
                    Spacer()
                    Button("Clear") {
                        store.selectedThemeId = nil
                    }
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(CubbyTheme.emerald)
                    .frame(minHeight: 36)
                }
            }
        }
    }

    // MARK: - Browsing Segments

    @ViewBuilder
    private var activeSegmentSections: some View {
        switch store.selectedSegment {
        case .assets:
            assetsSegmentSections
        case .lessons:
            lessonsSegmentSection
        case .themes:
            themesSegmentSection
        }
    }

    @ViewBuilder
    private var assetsSegmentSections: some View {
        if !store.assetGroups.isEmpty {
            Section("Asset Groups") {
                ForEach(store.assetGroups, id: \.id) { group in
                    let expanded = expandedGroupIDs.contains(group.id)
                    HStack(spacing: 6) {
                        Button {
                            if expanded {
                                expandedGroupIDs.remove(group.id)
                            } else {
                                expandedGroupIDs.insert(group.id)
                            }
                        } label: {
                            HStack(spacing: 10) {
                                libraryCover(group.coverLocalFilePath, symbol: "square.stack.3d.up.fill")
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(group.title)
                                        .font(.body.weight(.semibold))
                                        .multilineTextAlignment(.leading)
                                    Text("\(group.assets.count) Assets")
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }
                                Spacer()
                                Image(systemName: expanded ? "chevron.down" : "chevron.forward")
                                    .font(.caption.weight(.semibold))
                                    .foregroundStyle(.secondary)
                            }
                            .frame(minHeight: 44)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(expanded ? "Collapse \(group.title)" : "Expand \(group.title)")
                        .accessibilityValue("\(group.assets.count) Assets")
                        if group.assets.contains(where: AssetSharePreparation.isShareable) {
                            Menu {
                                Button {
                                    CubbyTheme.triggerLightImpactHaptic()
                                    environment.shareAssets(group.assets)
                                } label: {
                                    Label("Share All (\(group.assets.count))", systemImage: "square.and.arrow.up")
                                }
                                .accessibilityIdentifier("cubby.library.shareGroupAll.\(group.id)")

                                Button {
                                    shareSelectionTarget = AssetShareSelectionTarget(
                                        id: "library-group-\(group.id)",
                                        title: group.title,
                                        assets: group.assets
                                    )
                                } label: {
                                    Label("Select Assets to Share…", systemImage: "checklist")
                                }
                                .accessibilityIdentifier("cubby.library.shareGroupSelect.\(group.id)")
                            } label: {
                                Image(systemName: "square.and.arrow.up")
                                    .font(.subheadline)
                                    .foregroundStyle(CubbyTheme.emerald)
                                    .frame(minWidth: 44, minHeight: 44)
                                    .contentShape(Rectangle())
                            }
                            .accessibilityLabel("Share \(group.title)")
                            .accessibilityIdentifier("cubby.library.shareGroup.\(group.id)")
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
                        .accessibilityIdentifier("cubby.library.printGroup.\(group.id)")
                    }
                    if expanded {
                        ForEach(group.assets, id: \.id) { childAsset in
                            libraryAssetRow(childAsset)
                        }
                    }
                }
            }
        }

        Section("Assets") {
            if store.standaloneAssets.isEmpty {
                ContentUnavailableView(
                    "No Assets",
                    systemImage: "doc.on.doc",
                    description: Text("File Inbox captures or sync with MacBook Cubby to browse Assets offline.")
                )
            } else {
                ForEach(store.standaloneAssets, id: \.id) { asset in
                    libraryAssetRow(asset)
                }
            }
        }
    }

    @ViewBuilder
    private func libraryCover(_ path: String?, symbol: String) -> some View {
        if let path {
            FileThumbnail(
                environment: environment, path: path, symbol: symbol,
                size: CGSize(width: 56, height: 72)
            )
        } else {
            Image(systemName: symbol)
                .foregroundStyle(CubbyTheme.emerald)
                .frame(width: 24)
                .accessibilityHidden(true)
        }
    }

    private func libraryAssetRow(_ asset: MobileAssetSummary) -> some View {
        let themeName = asset.themeIds.first.flatMap { store.themeName(for: $0) }
        let kind = CubbyTheme.kindLabel(for: asset.kind)
        let metadata = [
            asset.isMissing ? "Missing file" : nil, kind,
            asset.alreadyMade ? "Already Made" : nil, themeName
        ].compactMap { $0 }.joined(separator: ", ")
        return HStack(spacing: 10) {
            if let path = asset.thumbnailPath {
                Button {
                    environment.openAssetQuickAction(asset)
                } label: {
                    FileThumbnail(
                        environment: environment, path: path,
                        symbol: CubbyTheme.symbolName(for: asset.kind),
                        size: CGSize(width: 56, height: 72)
                    )
                }
                .buttonStyle(.plain)
                .accessibilityLabel("Preview \(asset.title)")
            } else {
                Image(systemName: asset.isMissing ? "exclamationmark.triangle" : CubbyTheme.symbolName(for: asset.kind))
                    .foregroundStyle(CubbyTheme.emerald)
                    .frame(width: 24)
                    .accessibilityHidden(true)
            }

            Button {
                environment.presentedAssetId = asset.id
            } label: {
                HStack(spacing: 10) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(asset.title)
                            .font(.body.weight(.medium))
                            .foregroundStyle(.primary)
                            .lineLimit(2)

                        if asset.isMissing {
                            Text("Missing file")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }

                        HStack(spacing: 6) {
                            Text(kind)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                            if asset.alreadyMade {
                                Text("Already Made")
                                    .font(.caption.weight(.medium))
                                    .foregroundStyle(CubbyTheme.emerald)
                            }
                            if let themeName {
                                Text("· \(themeName)")
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                                    .lineLimit(1)
                            }
                        }
                    }
                    Spacer()
                }
                .frame(minHeight: 44)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Open details for \(asset.title)")
            .accessibilityValue(metadata)

            if asset.kind == .audio, !asset.isMissing, asset.localFilePath != nil {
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

    private var lessonsSegmentSection: some View {
        Section("Lessons") {
            if store.lessons.isEmpty {
                ContentUnavailableView(
                    "No Lessons",
                    systemImage: "book.closed",
                    description: Text("Create Lessons with Gemini or sync from MacBook Cubby.")
                )
            } else {
                ForEach(store.lessons, id: \.id) { lesson in
                    let themeNames = lesson.themeIds.compactMap { store.themeName(for: $0) }
                    Button {
                        environment.presentedLessonId = lesson.id
                    } label: {
                        HStack(spacing: 10) {
                            libraryCover(lesson.coverLocalFilePath, symbol: "book.closed.fill")

                            VStack(alignment: .leading, spacing: 2) {
                                Text(lesson.title)
                                    .font(.body.weight(.medium))
                                    .foregroundStyle(.primary)
                                if !themeNames.isEmpty {
                                    Text(themeNames.joined(separator: " · "))
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }
                            }
                            Spacer()
                            Image(systemName: "chevron.right")
                                .font(.caption.weight(.semibold))
                                .foregroundStyle(.tertiary)
                        }
                        .frame(minHeight: 44)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel("Open \(lesson.title)")
                    .accessibilityValue(themeNames.joined(separator: ", "))
                }
            }
        }
    }

    private var themesSegmentSection: some View {
        Section("Themes") {
            if store.themes.isEmpty {
                ContentUnavailableView(
                    "No Themes",
                    systemImage: "folder",
                    description: Text("Curriculum Themes organize your Lessons and Assets.")
                )
            } else {
                ForEach(store.themes, id: \.id) { theme in
                    NavigationLink {
                        ThemeDrilldownView(theme: theme, store: store, environment: environment)
                    } label: {
                        HStack(spacing: 12) {
                            ZStack {
                                RoundedRectangle(cornerRadius: 8, style: .continuous)
                                    .fill(CubbyTheme.color(for: theme.color).opacity(0.18))
                                    .frame(width: 34, height: 34)
                                Image(systemName: CubbyTheme.symbolName(forThemeIcon: theme.icon))
                                    .font(.subheadline.weight(.semibold))
                                    .foregroundStyle(CubbyTheme.color(for: theme.color))
                            }

                            VStack(alignment: .leading, spacing: 2) {
                                Text(theme.name)
                                    .font(.body.weight(.medium))
                                    .foregroundStyle(.primary)
                                Text("\(theme.lessonCount) Lessons · \(theme.assetCount) Assets")
                                    .font(.caption)
                                    .monospacedDigit()
                                    .foregroundStyle(.secondary)
                            }
                        }
                        .frame(minHeight: 44)
                    }
                }
            }
        }
    }

    // MARK: - Search Results (Mixed English + CJK)

    @ViewBuilder
    private var searchResultsSections: some View {
        if store.isSearching && store.searchView == nil {
            Section {
                HStack(spacing: 10) {
                    ProgressView()
                    Text("Searching Vault…")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                }
            }
        } else if let search = store.searchView {
            if !store.hasAnySearchHits {
                ContentUnavailableView.search(text: store.searchQuery)
            } else {
                if !search.lessons.isEmpty {
                    Section("Lessons") {
                        ForEach(search.lessons, id: \.id) { hit in
                            Button {
                                environment.presentedLessonId = hit.id
                            } label: {
                                HStack {
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(hit.title)
                                            .font(.body.weight(.medium))
                                            .foregroundStyle(.primary)
                                        if !hit.themeNames.isEmpty {
                                            Text(hit.themeNames.joined(separator: " · "))
                                                .font(.caption)
                                                .foregroundStyle(.secondary)
                                        }
                                    }
                                    Spacer()
                                    Image(systemName: "chevron.right")
                                        .font(.caption)
                                        .foregroundStyle(.tertiary)
                                }
                                .frame(minHeight: 44)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }

                if !search.assets.isEmpty {
                    Section("Assets") {
                        ForEach(search.assets, id: \.id) { hit in
                            HStack(spacing: 10) {
                                Button {
                                    environment.presentedAssetId = hit.id
                                } label: {
                                    HStack(spacing: 10) {
                                        Image(systemName: CubbyTheme.symbolName(for: hit.kind))
                                            .foregroundStyle(CubbyTheme.emerald)
                                        VStack(alignment: .leading, spacing: 2) {
                                            Text(hit.title)
                                                .font(.body.weight(.medium))
                                                .foregroundStyle(.primary)
                                            if !hit.themeNames.isEmpty {
                                                Text(hit.themeNames.joined(separator: " · "))
                                                    .font(.caption)
                                                    .foregroundStyle(.secondary)
                                            }
                                        }
                                        Spacer()
                                    }
                                    .frame(minHeight: 44)
                                }
                                .buttonStyle(.plain)

                                if hit.kind == .audio {
                                    Button {
                                        environment.playAudioFile(
                                            assetId: hit.id,
                                            title: hit.title,
                                            localFilePath: hit.localFilePath
                                        )
                                    } label: {
                                        Image(systemName: "play.circle.fill")
                                            .font(.title2)
                                            .foregroundStyle(CubbyTheme.emerald)
                                            .frame(minWidth: 44, minHeight: 44)
                                    }
                                    .buttonStyle(.plain)
                                } else if hit.localFilePath != nil && !hit.isMissing {
                                    Button {
                                        environment.previewFileInQuickLook(
                                            localFilePath: hit.localFilePath,
                                            title: hit.title,
                                            expectedFilename: hit.filename
                                        )
                                    } label: {
                                        Image(systemName: "eye")
                                            .foregroundStyle(CubbyTheme.emerald)
                                            .frame(minWidth: 44, minHeight: 44)
                                    }
                                    .buttonStyle(.plain)
                                }
                            }
                        }
                    }
                }

                if !search.assetGroups.isEmpty {
                    Section("Asset Groups") {
                        ForEach(search.assetGroups, id: \.id) { hit in
                            Button {
                                if let group = store.libraryView?.assetGroups.first(where: { $0.id == hit.id }),
                                   let firstAsset = group.assets.first
                                {
                                    environment.openAssetQuickAction(firstAsset)
                                } else {
                                    store.searchQuery = ""
                                    store.selectedSegment = .assets
                                }
                            } label: {
                                HStack(spacing: 10) {
                                    Image(systemName: "square.stack.3d.up.fill")
                                        .foregroundStyle(CubbyTheme.emerald)
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(hit.title)
                                            .font(.body.weight(.medium))
                                            .foregroundStyle(.primary)
                                        Text("\(hit.assetCount) Asset\(hit.assetCount == 1 ? "" : "s")")
                                            .font(.caption)
                                            .foregroundStyle(.secondary)
                                    }
                                    Spacer()
                                    Image(systemName: "chevron.right")
                                        .font(.caption)
                                        .foregroundStyle(.tertiary)
                                }
                                .frame(minHeight: 44)
                            }
                            .buttonStyle(.plain)
                            .contextMenu {
                                if let group = store.libraryView?.assetGroups.first(where: { $0.id == hit.id }),
                                   group.assets.contains(where: AssetSharePreparation.isShareable)
                                {
                                    Button {
                                        environment.shareAssets(group.assets)
                                    } label: {
                                        Label("Share All (\(group.assets.count))", systemImage: "square.and.arrow.up")
                                    }
                                    Button {
                                        shareSelectionTarget = AssetShareSelectionTarget(
                                            id: "search-group-\(group.id)",
                                            title: group.title,
                                            assets: group.assets
                                        )
                                    } label: {
                                        Label("Select Assets to Share…", systemImage: "checklist")
                                    }
                                }
                            }
                        }
                    }
                }

                if !search.inboxItems.isEmpty {
                    Section("Inbox") {
                        ForEach(search.inboxItems, id: \.relativePath) { hit in
                            Button {
                                environment.previewFileInQuickLook(
                                    localFilePath: hit.localFilePath,
                                    title: hit.filename,
                                    expectedFilename: hit.filename
                                )
                            } label: {
                                Label(hit.filename, systemImage: CubbyTheme.symbolName(for: hit.kind))
                                    .frame(minHeight: 44)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }

                if !search.themes.isEmpty {
                    Section("Themes") {
                        ForEach(search.themes, id: \.id) { hit in
                            Button {
                                store.searchQuery = ""
                                store.selectedThemeId = hit.id
                                store.selectedSegment = .lessons
                            } label: {
                                HStack(spacing: 10) {
                                    Circle()
                                        .fill(CubbyTheme.color(for: hit.color))
                                        .frame(width: 10, height: 10)
                                    Text(hit.name)
                                        .foregroundStyle(.primary)
                                    Spacer()
                                    Text("\(hit.lessonCount)L · \(hit.assetCount)A")
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }
                                .frame(minHeight: 44)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }

                if !search.calendarEvents.isEmpty {
                    Section("Calendar Events") {
                        ForEach(search.calendarEvents, id: \.id) { hit in
                            Button {
                                environment.selectedTab = .calendar
                                if let parsed = CubbyISODate.parse(hit.startDate) {
                                    Task {
                                        await environment.calendarStore?.load(
                                            year: Int32(parsed.year),
                                            month: UInt32(parsed.month)
                                        )
                                        environment.calendarStore?.selectedDateISO = hit.startDate
                                    }
                                }
                            } label: {
                                HStack(spacing: 10) {
                                    Circle()
                                        .fill(CubbyTheme.color(for: hit.color))
                                        .frame(width: 10, height: 10)
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(hit.title)
                                            .font(.body.weight(.medium))
                                            .foregroundStyle(.primary)
                                        Text(CubbyISODate.readableDateLabel(from: hit.startDate))
                                            .font(.caption)
                                            .foregroundStyle(.secondary)
                                    }
                                    Spacer()
                                    Image(systemName: "chevron.right")
                                        .font(.caption)
                                        .foregroundStyle(.tertiary)
                                }
                                .frame(minHeight: 44)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }

                if !search.calendarTodos.isEmpty {
                    Section("Todos") {
                        ForEach(search.calendarTodos, id: \.id) { hit in
                            Button {
                                environment.selectedTab = .calendar
                                if let due = hit.dueDate, let parsed = CubbyISODate.parse(due) {
                                    Task {
                                        await environment.calendarStore?.load(
                                            year: Int32(parsed.year),
                                            month: UInt32(parsed.month)
                                        )
                                        environment.calendarStore?.selectedDateISO = due
                                    }
                                }
                            } label: {
                                HStack(spacing: 10) {
                                    Image(
                                        systemName: hit.completedAt != nil
                                            ? "checkmark.circle.fill"
                                            : "circle"
                                    )
                                    .foregroundStyle(
                                        hit.completedAt != nil ? CubbyTheme.emerald : .secondary
                                    )
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(hit.title)
                                            .font(.body.weight(.medium))
                                            .foregroundStyle(.primary)
                                        if let due = hit.dueDate {
                                            Text(CubbyISODate.readableDateLabel(from: due))
                                                .font(.caption)
                                                .foregroundStyle(.secondary)
                                        }
                                    }
                                    Spacer()
                                    Image(systemName: "chevron.right")
                                        .font(.caption)
                                        .foregroundStyle(.tertiary)
                                }
                                .frame(minHeight: 44)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
            }
        }
    }
}

// MARK: - Theme Drill-Down View

private struct ThemeDrilldownView: View {
    let theme: MobileTheme
    let store: LibraryStore
    let environment: CubbyAppEnvironment

    var body: some View {
        let themeLessons = (store.libraryView?.lessons ?? []).filter { $0.themeIds.contains(theme.id) }
        let themeAssets = (store.libraryView?.assets ?? []).filter { $0.themeIds.contains(theme.id) }

        List {
            Section("Lessons") {
                if themeLessons.isEmpty {
                    Text("No Lessons in \(theme.name).")
                        .foregroundStyle(.secondary)
                } else {
                    ForEach(themeLessons, id: \.id) { lesson in
                        Button {
                            environment.presentedLessonId = lesson.id
                        } label: {
                            HStack {
                                Label(lesson.title, systemImage: "book.closed.fill")
                                    .foregroundStyle(.primary)
                                Spacer()
                                Image(systemName: "chevron.right")
                                    .font(.caption)
                                    .foregroundStyle(.tertiary)
                            }
                            .frame(minHeight: 44)
                        }
                        .buttonStyle(.plain)
                    }
                }
            }

            Section("Assets") {
                if themeAssets.isEmpty {
                    Text("No Assets in \(theme.name).")
                        .foregroundStyle(.secondary)
                } else {
                    ForEach(themeAssets, id: \.id) { asset in
                        Button {
                            environment.openAssetQuickAction(asset)
                        } label: {
                            HStack {
                                Label(asset.title, systemImage: CubbyTheme.symbolName(for: asset.kind))
                                    .foregroundStyle(.primary)
                                Spacer()
                                Text(CubbyTheme.kindLabel(for: asset.kind))
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                            .frame(minHeight: 44)
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
        }
        .navigationTitle(theme.name)
    }
}

// MARK: - Mobile Inbox Triage Sheet

/// Quick mobile triage sheet allowing teachers to preview, title, assign **Themes** / **Tags**,
/// file into organized **Assets**, or trash **Inbox** items (`ADR-0016`, Ticket 10).
public struct InboxTriageSheetView: View {
    @Environment(\.dismiss) private var dismiss
    public let store: LibraryStore
    public let environment: CubbyAppEnvironment

    @State private var triagingItem: MobileInboxItem?
    @State private var nestedPrintTarget: MobilePrintBatchTarget?
    @State private var titleDraft = ""
    @State private var tagsDraft = ""
    @State private var selectedThemeIds: Set<String> = []
    @State private var actionError: String?
    @State private var isSubmitting = false

    public init(store: LibraryStore, environment: CubbyAppEnvironment) {
        self.store = store
        self.environment = environment
    }

    public var body: some View {
        NavigationStack {
            Group {
                let items = store.inboxView?.items ?? []
                if items.isEmpty {
                    ContentUnavailableView(
                        "Inbox Empty",
                        systemImage: "tray",
                        description: Text("Files shared from WeChat, Safari, Files, or synced from MacBook Cubby will appear here.")
                    )
                } else {
                    List {
                        if let actionError {
                            Section {
                                Text(actionError)
                                    .font(.footnote)
                                    .foregroundStyle(.red)
                            }
                        }

                        ForEach(items, id: \.relativePath) { item in
                            VStack(alignment: .leading, spacing: 10) {
                                HStack(spacing: 10) {
                                    if item.kind == .audio {
                                        Image(systemName: CubbyTheme.symbolName(for: item.kind))
                                            .font(.title3)
                                            .foregroundStyle(CubbyTheme.emerald)
                                            .accessibilityHidden(true)
                                    } else {
                                        Button {
                                            environment.previewFileInQuickLook(
                                                localFilePath: item.localFilePath,
                                                title: item.titleSuggestion,
                                                expectedFilename: item.filename
                                            )
                                        } label: {
                                            FileThumbnail(
                                                environment: environment, path: item.localFilePath,
                                                symbol: CubbyTheme.symbolName(for: item.kind),
                                                size: CGSize(width: 80, height: 100)
                                            )
                                        }
                                        .buttonStyle(.plain)
                                        .accessibilityLabel("Preview \(item.titleSuggestion)")
                                    }

                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(item.titleSuggestion)
                                            .font(.headline)
                                        Text("\(item.filename) · \(CubbyISODate.formatByteCount(item.sizeBytes))")
                                            .font(.caption)
                                            .foregroundStyle(.secondary)
                                    }

                                    if item.kind == .audio {
                                        Spacer()
                                        Button {
                                            environment.playAudioFile(
                                                assetId: "inbox:\(item.relativePath)",
                                                title: item.titleSuggestion,
                                                localFilePath: item.localFilePath
                                            )
                                        } label: {
                                            Image(systemName: "play.circle.fill")
                                                .font(.title3)
                                                .foregroundStyle(CubbyTheme.emerald)
                                                .frame(minWidth: 44, minHeight: 44)
                                        }
                                        .buttonStyle(.plain)
                                        .accessibilityLabel("Play \(item.titleSuggestion)")
                                    }
                                }

                                HStack(spacing: 8) {
                                    if let printKind = printableKind(for: item.kind) {
                                        Button {
                                            nestedPrintTarget = .inboxFile(
                                                relativePath: item.relativePath,
                                                filePath: item.localFilePath,
                                                title: item.titleSuggestion,
                                                kind: printKind
                                            )
                                        } label: {
                                            Label("Print", systemImage: "printer")
                                                .font(.subheadline.weight(.semibold))
                                                .frame(maxWidth: .infinity, minHeight: 44)
                                        }
                                        .buttonStyle(.borderedProminent)
                                        .tint(CubbyTheme.emerald)
                                        .accessibilityLabel("Print \(item.titleSuggestion)")
                                    }

                                    Button {
                                        titleDraft = item.titleSuggestion
                                        tagsDraft = ""
                                        selectedThemeIds = []
                                        actionError = nil
                                        triagingItem = item
                                    } label: {
                                        Label("File as Asset", systemImage: "folder.badge.plus")
                                            .font(.subheadline.weight(.semibold))
                                            .frame(maxWidth: .infinity, minHeight: 44)
                                    }
                                    .buttonStyle(.bordered)
                                    .tint(CubbyTheme.emerald)

                                    Button(role: .destructive) {
                                        Task {
                                            do {
                                                try await store.trashInboxItem(relativePath: item.relativePath)
                                                CubbyTheme.triggerLightImpactHaptic()
                                            } catch {
                                                actionError = error.localizedDescription
                                            }
                                        }
                                    } label: {
                                        Image(systemName: "trash")
                                            .frame(minWidth: 44, minHeight: 44)
                                    }
                                    .buttonStyle(.bordered)
                                    .accessibilityLabel("Trash \(item.filename)")
                                }
                            }
                            .padding(.vertical, 4)
                        }
                    }
                    .thumbnailViewport()
                }
            }
            .navigationTitle("Inbox (\(store.inboxCount))")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
            }
            .sheet(
                item: Binding(
                    get: { triagingItem.map(IdentifiableInboxItem.init) },
                    set: { triagingItem = $0?.item }
                )
            ) { wrapper in
                triageEditorSheet(for: wrapper.item)
                    .audioMiniPlayer(environment.audioPlayerStore)
            }
            .sheet(item: $nestedPrintTarget) { target in
                if let coordinator = environment.printCoordinator {
                    PrintBatchSheetHost(target: target, coordinator: coordinator, environment: environment)
                        .id(target.id)
                }
            }
            .task {
                if store.inboxView == nil {
                    await store.load()
                }
            }
        }
        .tint(CubbyTheme.emerald)
    }

    private func printableKind(for kind: MobileAssetKind) -> MobileAssetKind? {
        switch kind {
        case .pdf:
            return .pdf
        case .image:
            return .image
        default:
            return nil
        }
    }

    private func triageEditorSheet(for item: MobileInboxItem) -> some View {
        NavigationStack {
            Form {
                Section("Asset Title") {
                    TextField("Title", text: $titleDraft)
                        .frame(minHeight: 44)
                }

                if !store.themes.isEmpty {
                    Section("Themes") {
                        ForEach(store.themes, id: \.id) { theme in
                            let isSelected = selectedThemeIds.contains(theme.id)
                            Button {
                                if isSelected {
                                    selectedThemeIds.remove(theme.id)
                                } else {
                                    selectedThemeIds.insert(theme.id)
                                }
                            } label: {
                                HStack {
                                    Circle()
                                        .fill(CubbyTheme.color(for: theme.color))
                                        .frame(width: 10, height: 10)
                                    Text(theme.name)
                                        .foregroundStyle(.primary)
                                    Spacer()
                                    if isSelected {
                                        Image(systemName: "checkmark")
                                            .foregroundStyle(CubbyTheme.emerald)
                                    }
                                }
                                .frame(minHeight: 44)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }

                Section("Tags (comma-separated)") {
                    TextField("Worksheet, Phonics", text: $tagsDraft)
                        .frame(minHeight: 44)
                }
            }
            .navigationTitle("File into Library")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { triagingItem = nil }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save Asset") {
                        let parsedTags = tagsDraft
                            .split(separator: ",")
                            .map { String($0).trimmingCharacters(in: .whitespacesAndNewlines) }
                            .filter { !$0.isEmpty }
                        isSubmitting = true
                        Task {
                            defer { isSubmitting = false }
                            do {
                                _ = try await store.fileInboxItem(
                                    relativePath: item.relativePath,
                                    title: titleDraft,
                                    themeIds: Array(selectedThemeIds),
                                    tagNames: parsedTags,
                                    allowUnassigned: selectedThemeIds.isEmpty
                                )
                                CubbyTheme.triggerSuccessHaptic()
                                triagingItem = nil
                            } catch {
                                actionError = error.localizedDescription
                            }
                        }
                    }
                    .disabled(isSubmitting)
                }
            }
        }
        .tint(CubbyTheme.emerald)
    }
}

private struct IdentifiableInboxItem: Identifiable {
    let item: MobileInboxItem
    var id: String { item.relativePath }
}
