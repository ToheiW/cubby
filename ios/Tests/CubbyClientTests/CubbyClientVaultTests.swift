import CubbyClient
import Foundation
import Testing

@Suite("CubbyClient Real Vault & MCP Integration")
struct CubbyClientVaultTests {
    @Test func `openExisting fails on empty directory and openOrCreate initializes real vault`() async throws {
        let tempDir = try TestTempDirectory(prefix: "cubby-open")
        defer { tempDir.cleanup() }

        let vaultURL = tempDir.url.appendingPathComponent("Vault", isDirectory: true)
        try FileManager.default.createDirectory(at: vaultURL, withIntermediateDirectories: true)

        await #expect(throws: CubbyFfiError.self) {
            _ = try await CubbyClient.openExisting(at: vaultURL)
        }

        let created = try await CubbyClient.openOrCreate(at: vaultURL)
        #expect(FileManager.default.fileExists(atPath: vaultURL.appendingPathComponent("vault.db").path))

        let reopened = try await CubbyClient.openExisting(at: vaultURL)
        let statusA = try await created.syncStatus()
        let statusB = try await reopened.syncStatus()
        #expect(!statusA.vaultId.isEmpty)
        #expect(statusA.vaultId == statusB.vaultId)
    }

    @Test func `coarse read models and calendar mutations round-trip through Rust Vault`() async throws {
        let tempDir = try TestTempDirectory(prefix: "cubby-crud")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)

        let today = try await client.today(dateOverride: "2026-03-16")
        #expect(today.date == "2026-03-16")

        let week = try await client.timetableWeek(weekDate: "2026-03-16")
        #expect(week.weekStartDate == "2026-03-16")

        let prep = try await client.prepChecklist(weekDate: "2026-03-16", todayOverride: "2026-03-16")
        #expect(prep.weekStartDate == "2026-03-16")

        let createdEvent = try await client.createCalendarEvent(
            CreateMobileEventInput(
                title: "Spring Science Fair",
                startDate: "2026-03-18",
                endDate: nil,
                startTime: "09:00",
                endTime: "11:00",
                color: "emerald",
                notes: "Bring volcanic clay"
            )
        )
        #expect(createdEvent.title == "Spring Science Fair")

        let updatedEvent = try await client.updateCalendarEvent(
            UpdateMobileEventInput(
                id: createdEvent.id,
                title: "Spring Science Expo",
                startDate: nil,
                endDate: nil,
                startTime: nil,
                clearStartTime: false,
                endTime: nil,
                clearEndTime: false,
                color: nil,
                notes: "Updated lab tables",
                clearNotes: false
            )
        )
        #expect(updatedEvent.title == "Spring Science Expo")

        let createdTodo = try await client.createCalendarTodo(
            CreateMobileTodoInput(
                title: "Print permission slips",
                notes: nil,
                dueDate: "2026-03-17",
                eventId: createdEvent.id
            )
        )
        #expect(!createdTodo.isCompleted)

        let toggledTodo = try await client.toggleCalendarTodo(todoId: createdTodo.id, completed: true)
        #expect(toggledTodo.isCompleted)

        let month = try await client.calendarMonth(year: 2026, month: 3, todayOverride: "2026-03-16")
        #expect(month.events.contains { $0.id == createdEvent.id && $0.title == "Spring Science Expo" })
        #expect(month.todos.contains { $0.id == createdTodo.id && $0.isCompleted })

        try await client.deleteCalendarTodo(todoId: createdTodo.id)
        try await client.deleteCalendarEvent(eventId: createdEvent.id, deleteLinkedTodos: false)

        let monthAfterDelete = try await client.calendarMonth(
            year: 2026,
            month: 3,
            todayOverride: "2026-03-16"
        )
        #expect(!monthAfterDelete.events.contains { $0.id == createdEvent.id })
        #expect(!monthAfterDelete.todos.contains { $0.id == createdTodo.id })
    }

    @Test func `generated PDF asset persistence, CJK search, and reloadVault succeed`() async throws {
        let tempDir = try TestTempDirectory(prefix: "cubby-pdf-search")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)
        let minimalPdf = Data("%PDF-1.4\n1 0 obj <<>> endobj\ntrailer <<>>\n%%EOF\n".utf8)

        let saved = try await client.saveGeneratedPdfAsset(
            SaveGeneratedPdfAssetInput(
                filename: "animals-worksheet.pdf",
                pdfBytes: minimalPdf,
                title: "动物园 Animals Worksheet",
                notesMarkdown: "Practice animal phonics and tracing.",
                themeIds: [],
                tagNames: ["Phonics"],
                lessonId: nil,
                groupId: nil
            )
        )
        #expect(saved.kind == .pdf)
        let savedPath = try #require(saved.localFilePath)
        #expect(FileManager.default.fileExists(atPath: savedPath))

        let markedReady = try await client.setAssetAlreadyMade(assetId: saved.id, alreadyMade: true)
        #expect(markedReady.asset.alreadyMade)

        let edited = try await client.updateAsset(
            assetId: saved.id,
            title: "动物园 Phonics Sheet",
            notesMarkdown: "Ready for Monday morning."
        )
        #expect(edited.asset.title == "动物园 Phonics Sheet")

        let cjkSearch = try await client.searchVault(query: "动物园")
        #expect(cjkSearch.assets.contains { $0.id == saved.id })

        let englishSearch = try await client.searchVault(query: "Phonics")
        #expect(englishSearch.assets.contains { $0.id == saved.id })

        let library = try await client.library()
        #expect(library.assets.contains { $0.id == saved.id })

        try await client.reloadVault()
        let reloadedDetail = try await client.assetDetail(assetId: saved.id)
        #expect(reloadedDetail.asset.title == "动物园 Phonics Sheet")
    }

    @Test func `embedded mobile MCP exposes destructive hints and executes tools in-process`() async throws {
        let tempDir = try TestTempDirectory(prefix: "cubby-mcp")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)
        #expect(!client.mcpInstructions.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)

        let toolsJSON = try await client.mcpListToolsJSON()
        let toolsData = try #require(toolsJSON.data(using: .utf8))
        let rawTools = try #require(
            try JSONSerialization.jsonObject(with: toolsData) as? [[String: Any]]
        )
        #expect(!rawTools.isEmpty)

        let toolNames = Set(rawTools.compactMap { $0["name"] as? String })
        // EmbeddedMobile mode must omit Mac-only disk-path / CUPS tools.
        #expect(!toolNames.contains("import_files_to_vault"))
        #expect(!toolNames.contains("add_to_inbox"))
        #expect(toolNames.contains("get_vault_overview"))

        // Destructive hint annotations must be surfaced for Ticket 09 confirmation gating.
        let destructiveTools = rawTools.filter { tool in
            let annotations = tool["annotations"] as? [String: Any]
            return (annotations?["destructiveHint"] as? Bool) == true
        }
        #expect(!destructiveTools.isEmpty)

        // Execute an embedded read tool round-trip.
        let callJSON = try await client.mcpCallToolJSON(
            name: "get_vault_overview",
            argumentsJSON: "{}"
        )
        let callData = try #require(callJSON.data(using: .utf8))
        let callResult = try #require(
            try JSONSerialization.jsonObject(with: callData) as? [String: Any]
        )
        #expect((callResult["isError"] as? Bool) == false)
        let content = try #require(callResult["content"] as? [[String: Any]])
        #expect(!content.isEmpty)
    }
}
