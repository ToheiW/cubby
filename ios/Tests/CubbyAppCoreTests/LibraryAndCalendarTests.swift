import CubbyAppCore
import CubbyClient
import Foundation
import Testing

@Suite("Library Search, Inbox Triage & Calendar Grid (Real Rust Vault)")
struct LibraryAndCalendarTests {
    @Test func `Library supports mixed English and Chinese (CJK) search, segmented browsing, and Inbox triage`() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-library-triage")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)

        // Create a colored Theme and a Lesson in the real Rust Vault.
        try await callRealMCPTool(
            client: client,
            name: "create_theme",
            argumentsJSON: """
                {
                  "name": "Animals & Nature",
                  "icon": "paw",
                  "color": "emerald"
                }
                """
        )
        let initialLib = try await client.library()
        let theme = try #require(initialLib.themes.first(where: { $0.name == "Animals & Nature" }))

        try await callRealMCPTool(
            client: client,
            name: "create_lesson",
            argumentsJSON: """
                {
                  "title": "动物园 Zoo Sound Safari",
                  "aims_markdown": "Match animal calls in English and 中文.",
                  "theme_ids": ["\(theme.id)"]
                }
                """
        )

        // Stage two files into the real Inbox (one to file as an Asset, one to trash).
        let sourceA = tempDir.url.appendingPathComponent("animal-cards.pdf")
        try Data("%PDF-1.4\n%%EOF\n".utf8).write(to: sourceA)
        _ = try await client.ingestStagedInboxFile(
            stagedPath: sourceA.path,
            suggestedFilename: "动物卡片 Animal Cards.pdf"
        )

        let sourceB = tempDir.url.appendingPathComponent("duplicate-draft.pdf")
        try Data("%PDF-1.4\n%%EOF\n".utf8).write(to: sourceB)
        _ = try await client.ingestStagedInboxFile(
            stagedPath: sourceB.path,
            suggestedFilename: "duplicate-draft.pdf"
        )

        var mutationCount = 0
        let store = LibraryStore(
            client: client,
            onVaultDidMutate: { mutationCount += 1 }
        )
        await store.load()

        #expect(store.inboxCount == 2)
        #expect(store.themes.contains { $0.id == theme.id })
        #expect(store.lessons.contains { $0.title == "动物园 Zoo Sound Safari" })

        // Mixed CJK + English search hits the real Rust search engine.
        await store.updateSearchQuery("动物园")
        #expect(store.isShowingSearchResults)
        #expect(store.searchView?.lessons.contains { $0.title == "动物园 Zoo Sound Safari" } == true)

        await store.updateSearchQuery("Safari")
        #expect(store.searchView?.lessons.contains { $0.title == "动物园 Zoo Sound Safari" } == true)

        // Clearing search returns to clean browsing mode.
        await store.updateSearchQuery("")
        #expect(!store.isShowingSearchResults)
        #expect(store.searchView == nil)

        // Mobile triage: file the first Inbox item into an organized Asset under our Theme.
        let inboxItems = try #require(store.inboxView?.items)
        let cardItem = try #require(inboxItems.first(where: { $0.filename.contains("Animal Cards") }))
        let duplicateItem = try #require(inboxItems.first(where: { $0.filename == "duplicate-draft.pdf" }))

        let filedAssets = try await store.fileInboxItem(
            relativePath: cardItem.relativePath,
            title: "动物卡片 Flashcards",
            themeIds: [theme.id],
            tagNames: ["Flashcards"]
        )
        #expect(filedAssets.count == 1)
        #expect(store.inboxCount == 1)
        #expect(store.standaloneAssets.contains { $0.title == "动物卡片 Flashcards" })

        // Theme filtering works cleanly across segments.
        store.selectedThemeId = theme.id
        #expect(store.standaloneAssets.contains { $0.title == "动物卡片 Flashcards" })
        #expect(store.lessons.contains { $0.title == "动物园 Zoo Sound Safari" })

        // Trashing the second Inbox item drops the Emerald badge count to 0.
        try await store.trashInboxItem(relativePath: duplicateItem.relativePath)
        #expect(store.inboxCount == 0)
        #expect(mutationCount == 2)
    }

    @Test func `Library search surfaces Asset Group, Calendar Event, and Todo hits with hasAnySearchHits parity`() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-library-group-search")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)

        let pdf = try await client.saveGeneratedPdfAsset(
            SaveGeneratedPdfAssetInput(
                filename: "leaf-template.pdf",
                pdfBytes: Data("%PDF-1.4\n%%EOF\n".utf8),
                title: "Leaf Template",
                notesMarkdown: "Cut along veins.",
                themeIds: [],
                tagNames: [],
                lessonId: nil,
                groupId: nil
            )
        )
        try await callRealMCPTool(
            client: client,
            name: "manage_asset_group",
            argumentsJSON: """
                {
                  "title": "Autumn Leaf Craft Kit",
                  "add_asset_ids": ["\(pdf.id)"]
                }
                """
        )
        _ = try await client.createCalendarEvent(
            CreateMobileEventInput(
                title: "Harvest Showcase",
                startDate: "2026-10-15",
                endDate: nil,
                startTime: "10:00",
                endTime: "11:00",
                color: "amber",
                notes: nil
            )
        )
        _ = try await client.createCalendarTodo(
            CreateMobileTodoInput(
                title: "Order orange construction paper",
                notes: nil,
                dueDate: "2026-10-12",
                eventId: nil
            )
        )

        let store = LibraryStore(client: client, defaultTodayOverride: "2026-10-10")
        await store.load()

        // Searching exclusively for an Asset Group title must report hits and populate assetGroups.
        await store.updateSearchQuery("Autumn Leaf Craft Kit")
        #expect(store.hasAnySearchHits)
        #expect(store.searchView?.assetGroups.contains { $0.title == "Autumn Leaf Craft Kit" } == true)

        // Searching for a Calendar Event hit populates calendarEvents.
        await store.updateSearchQuery("Harvest Showcase")
        #expect(store.hasAnySearchHits)
        #expect(store.searchView?.calendarEvents.contains { $0.title == "Harvest Showcase" } == true)

        // Searching for a Todo hit populates calendarTodos.
        await store.updateSearchQuery("construction paper")
        #expect(store.hasAnySearchHits)
        #expect(store.searchView?.calendarTodos.contains { $0.title == "Order orange construction paper" } == true)
    }

    @Test func `Calendar grid aligns Mon-Sun, highlights Today, shows Event and Todo dots, overdue state, and linked Event pills`() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-calendar-grid")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)

        // Seed March 2026 (2026-03-01 is Sunday, so Mon-Sun grid has 6 leading days).
        let event = try await client.createCalendarEvent(
            CreateMobileEventInput(
                title: "Spring Concert",
                startDate: "2026-03-20",
                endDate: "2026-03-20",
                startTime: "14:00",
                endTime: "15:30",
                color: "emerald",
                notes: "Auditorium"
            )
        )
        let overdueTodo = try await client.createCalendarTodo(
            CreateMobileTodoInput(
                title: "Send costume reminder",
                notes: "Check sizes",
                dueDate: "2026-03-10",
                eventId: event.id
            )
        )
        let upcomingTodo = try await client.createCalendarTodo(
            CreateMobileTodoInput(
                title: "Reserve sound system",
                notes: nil,
                dueDate: "2026-03-19",
                eventId: event.id
            )
        )

        var mutationCount = 0
        let store = CalendarStore(
            client: client,
            todayOverride: "2026-03-15",
            onVaultDidMutate: { mutationCount += 1 }
        )
        await store.load(year: 2026, month: 3)

        #expect(store.monthTitle == "March 2026")
        let grid = store.monthGridDays
        #expect(grid.count % 7 == 0)

        // 2026-03-01 is Sunday -> index 6 (column 7 of Mon..Sun)!
        let marchFirstIndex = try #require(grid.firstIndex(where: { $0.isoDate == "2026-03-01" }))
        #expect(marchFirstIndex == 6)

        // Today (2026-03-15) is highlighted.
        let todayCell = try #require(grid.first(where: { $0.isoDate == "2026-03-15" }))
        #expect(todayCell.isToday)

        // Event dot on 2026-03-20 and overdue Todo dot on 2026-03-10.
        let eventCell = try #require(grid.first(where: { $0.isoDate == "2026-03-20" }))
        #expect(eventCell.marker?.eventCount == 1)
        #expect(eventCell.marker?.eventColors.contains("emerald") == true)

        let overdueCell = try #require(grid.first(where: { $0.isoDate == "2026-03-10" }))
        #expect(overdueCell.marker?.openTodoCount == 1)
        #expect(overdueCell.marker?.hasOverdueTodo == true)

        // Overdue Todo sorts first and carries the linked Calendar Event title pill!
        #expect(store.overdueTodos.map(\.id) == [overdueTodo.id])
        #expect(store.activeTodos.first?.id == overdueTodo.id)
        #expect(store.activeTodos.first?.isOverdue == true)
        #expect(store.activeTodos.first?.eventTitle == "Spring Concert")
        #expect(store.activeTodos.contains { $0.id == upcomingTodo.id && $0.eventTitle == "Spring Concert" })

        // Toggling overdue Todo completes it and clears overdue flag in real Rust Vault.
        await store.toggleTodo(overdueTodo)
        #expect(store.overdueTodos.isEmpty)
        #expect(store.completedTodos.contains { $0.id == overdueTodo.id && $0.isCompleted })

        // Creating a new Todo persists immediately.
        let created = try await store.createTodo(
            title: "Print concert programs",
            dueDate: "2026-03-18",
            eventId: event.id
        )
        #expect(store.activeTodos.contains { $0.id == created.id && $0.eventTitle == "Spring Concert" })
        #expect(mutationCount == 2)
    }
}
