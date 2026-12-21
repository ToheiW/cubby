import CubbyClient
import Foundation
import Observation
import os

public nonisolated enum LibrarySegment: String, CaseIterable, Identifiable, Hashable, Sendable {
    case assets
    case lessons
    case themes

    public var id: String { rawValue }

    public var title: String {
        switch self {
        case .assets: "Assets"
        case .lessons: "Lessons"
        case .themes: "Themes"
        }
    }
}

/// `@Observable` `@MainActor` store powering Tab 3 (**Library**): native English + Chinese (CJK)
/// Vault search with stale-query generation guards, pinned **Inbox** highlight & mobile triage,
/// and segmented browsing across **Assets**, **Lessons**, and colored **Themes** (`ADR-0016`,
/// Ticket 10).
@Observable
public final class LibraryStore {
    public private(set) var libraryView: LibraryView?
    public private(set) var inboxView: InboxView?
    public private(set) var searchView: SearchView?
    public private(set) var isLoading = false
    public private(set) var isSearching = false
    public private(set) var errorMessage: String?

    public var searchQuery: String = ""
    public var selectedSegment: LibrarySegment = .assets
    public var selectedThemeId: String?

    public var onVaultDidMutate: (@MainActor () -> Void)?

    private var client: CubbyClient
    private let defaultTodayOverride: String?
    private var loadGeneration: UInt64 = 0
    private(set) var previewRevision: UInt64 = 0
    private var searchGeneration: UInt64 = 0

    public init(
        client: CubbyClient,
        defaultTodayOverride: String? = nil,
        onVaultDidMutate: (@MainActor () -> Void)? = nil
    ) {
        self.client = client
        self.defaultTodayOverride = defaultTodayOverride
        self.onVaultDidMutate = onVaultDidMutate
    }

    public func attachClient(_ newClient: CubbyClient) {
        self.client = newClient
        loadGeneration &+= 1
        searchGeneration &+= 1
        libraryView = nil
        inboxView = nil
        searchQuery = ""
        searchView = nil
        selectedThemeId = nil
        isSearching = false
        errorMessage = nil
    }

    // MARK: - Computed State

    public var inboxCount: UInt32 {
        inboxView?.totalCount ?? libraryView?.inboxCount ?? 0
    }

    public var isShowingSearchResults: Bool {
        !searchQuery.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    public var themes: [MobileTheme] {
        libraryView?.themes ?? []
    }

    public var tags: [MobileTag] {
        libraryView?.tags ?? []
    }

    public var selectedTheme: MobileTheme? {
        guard let selectedThemeId else { return nil }
        return themes.first(where: { $0.id == selectedThemeId })
    }

    public var standaloneAssets: [MobileAssetSummary] {
        let all = libraryView?.assets ?? []
        if let selectedThemeId {
            return all.filter { $0.themeIds.contains(selectedThemeId) }
        }
        return all
    }

    public var assetGroups: [MobileAssetGroupSummary] {
        let all = libraryView?.assetGroups ?? []
        if let selectedThemeId {
            return all.filter { $0.themeIds.contains(selectedThemeId) }
        }
        return all
    }

    public var lessons: [MobileLessonSummary] {
        let all = libraryView?.lessons ?? []
        if let selectedThemeId {
            return all.filter { $0.themeIds.contains(selectedThemeId) }
        }
        return all
    }

    public func themeName(for id: String) -> String? {
        themes.first(where: { $0.id == id })?.name
    }

    public func theme(for id: String) -> MobileTheme? {
        themes.first(where: { $0.id == id })
    }

    public var hasAnySearchHits: Bool {
        guard let searchView else { return false }
        return !searchView.lessons.isEmpty
            || !searchView.assets.isEmpty
            || !searchView.assetGroups.isEmpty
            || !searchView.themes.isEmpty
            || !searchView.inboxItems.isEmpty
            || !searchView.calendarEvents.isEmpty
            || !searchView.calendarTodos.isEmpty
    }

    // MARK: - Loading & Search

    public func load() async {
        loadGeneration &+= 1
        let generation = loadGeneration
        isLoading = true
        errorMessage = nil

        do {
            let activeClient = client
            async let libraryFetch = activeClient.library()
            async let inboxFetch = activeClient.inbox()
            let (loadedLibrary, loadedInbox) = try await (libraryFetch, inboxFetch)
            guard generation == loadGeneration else { return }
            libraryView = loadedLibrary
            previewRevision &+= 1
            inboxView = loadedInbox
            if let selectedThemeId,
               !loadedLibrary.themes.contains(where: { $0.id == selectedThemeId })
            {
                self.selectedThemeId = nil
            }
            isLoading = false
        } catch {
            guard generation == loadGeneration else { return }
            CubbyLog.ui.error(
                "LibraryStore failed loading library: \(error.localizedDescription, privacy: .public)"
            )
            errorMessage = error.localizedDescription
            isLoading = false
        }
    }

    public func refresh() async {
        await load()
        if isShowingSearchResults {
            await performSearch(query: searchQuery)
        }
    }

    public func bumpPreviewRevision() {
        previewRevision &+= 1
    }

    /// Updates `searchQuery` and runs a real Rust `CubbyClient.searchVault` query (supporting mixed
    /// English + CJK queries) guarded by a monotonic generation counter so stale responses never
    /// clobber newer keystrokes.
    public func updateSearchQuery(_ rawQuery: String) async {
        searchQuery = rawQuery
        await performSearch(query: rawQuery)
    }

    public func performSearch(query rawQuery: String) async {
        let trimmed = rawQuery.trimmingCharacters(in: .whitespacesAndNewlines)
        searchGeneration &+= 1
        let generation = searchGeneration

        guard !trimmed.isEmpty else {
            searchView = nil
            isSearching = false
            return
        }

        isSearching = true
        errorMessage = nil

        do {
            let result = try await client.searchVault(
                query: trimmed,
                limitPerGroup: 25,
                todayOverride: defaultTodayOverride
            )
            guard generation == searchGeneration else { return }
            searchView = result
            isSearching = false
        } catch {
            guard generation == searchGeneration else { return }
            CubbyLog.ui.error(
                "LibraryStore search failed: \(error.localizedDescription, privacy: .public)"
            )
            errorMessage = error.localizedDescription
            isSearching = false
        }
    }

    // MARK: - Mobile Inbox Triage

    @discardableResult
    public func fileInboxItem(
        relativePath: String,
        title: String?,
        notesMarkdown: String? = nil,
        themeIds: [String] = [],
        tagNames: [String] = [],
        lessonId: String? = nil,
        allowUnassigned: Bool = true
    ) async throws -> [MobileAssetSummary] {
        let trimmedTitle = title?.trimmingCharacters(in: .whitespacesAndNewlines)
        let cleanedTags = tagNames
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
        let input = MobileFileInboxInput(
            relativePaths: [relativePath],
            title: (trimmedTitle?.isEmpty == false) ? trimmedTitle : nil,
            notesMarkdown: notesMarkdown,
            themeIds: themeIds,
            tagNames: cleanedTags,
            lessonId: lessonId,
            groupId: nil,
            createGroupTitle: nil,
            allowUnassigned: allowUnassigned || (themeIds.isEmpty && lessonId == nil)
        )
        let created = try await client.fileInboxItems(input)
        CubbyLog.ui.info(
            "Filed Inbox item into organized Asset(s) count=\(created.count, privacy: .public)"
        )
        await refresh()
        onVaultDidMutate?()
        return created
    }

    public func trashInboxItem(relativePath: String) async throws {
        _ = try await client.trashInboxItems(relativePaths: [relativePath])
        CubbyLog.ui.info("Trashed Inbox item")
        await refresh()
        onVaultDidMutate?()
    }
}
