import CubbyClient
@testable import CubbyGemini
import Foundation
import SQLite3
import Testing

@Suite("Embedded Gemini MCP Host & Store")
struct GeminiStoreEndToEndTests {
    @Test func `multi-turn non-destructive tool loop creates Lesson, schedules Slot, generates A4 PDF, and emits typed navigation`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-multiturn")
        defer { workspace.cleanup() }

        // Create a real Timetable Week row in the real Rust Vault via MCP so scheduling targets a real row.
        _ = try await workspace.client.mcpCallToolJSON(
            name: "manage_timetable_week",
            argumentsJSON: """
                {
                  "week_date": "2026-04-20",
                  "action": "upsert_row",
                  "start_time": "09:00",
                  "end_time": "09:45",
                  "default_label": "Morning Circle"
                }
                """
        )
        let templateWeek = try await workspace.client.timetableWeek(weekDate: "2026-04-20")
        let firstRowId = try #require(templateWeek.rows.first?.id)

        let keychain = InMemoryGeminiKeychainStore(initialAPIKey: "AIza-test-key")
        let pdfRenderer = StubA4PdfRenderer()

        // Turn 1: create_lesson
        let turn1 = ScriptedGeminiTurn.events([
            .functionCall(
                GeminiFunctionCall(
                    id: "call-lesson",
                    name: "create_lesson",
                    argumentsJSON: """
                        {
                          "title": "Raindrop Rhythm",
                          "aims_markdown": "- Steady beat with rainsticks",
                          "props": ["Rainstick", "Blue scarves"],
                          "tag_names": ["Music"]
                        }
                        """
                )
            ),
            .completed(finishReason: "STOP"),
        ])

        let transport = ScriptedGeminiTransport(turns: [turn1])
        var vaultMutationCount = 0
        var navigatedDestinations: [GeminiResultDestination] = []

        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: keychain,
            pdfRenderer: pdfRenderer,
            chatDatabase: workspace.chatDatabase,
            onVaultDidMutate: { vaultMutationCount += 1 },
            onNavigate: { destination in navigatedDestinations.append(destination) }
        )
        await store.load()

        // Run first turn to obtain real Lesson ID from Vault, then run follow-up turn scheduling + PDF.
        // Better yet: test a real multi-turn loop in ONE sendPrompt by dynamically scripting turns!
        // First let's create a Theme + Lesson + PDF + Schedule in one single multi-turn assistant turn:
        // Wait: to schedule a newly created Lesson in turn 2 inside one sendPrompt, we can inspect
        // existing Lesson ID or pre-create the Lesson, OR test BOTH:
        // Turn 1 -> create_lesson + render_html_to_pdf_asset
        // Turn 2 -> get_timetable_week + schedule_timetable_items (using a known Lesson or Asset)
        // Let's seed one Lesson or extract from real tool! Even simpler: let's have Turn 1 create a Lesson,
        // and let's check the Vault AND also run a second prompt that schedules that Lesson and renders an A4 PDF!
        // Wait: let's test a 3-round single-prompt loop where:
        //   Round 1: get_vault_overview + create_lesson
        //   Round 2: render_html_to_pdf_asset
        //   Round 3: final assistant text
        // AND in a second prompt (using the real persisted lessonId):
        //   Round 1: schedule_timetable_items on Tuesday 2026-04-21
        //   Round 2: final assistant text
        transport.appendTurn(
            .events([
                .functionCall(
                    GeminiFunctionCall(
                        id: "call-pdf",
                        name: GeminiMCPHost.renderHTMLToPDFAssetToolName,
                        argumentsJSON: """
                            {
                              "title": "Raindrop Tracing Worksheet",
                              "html": "<h1>Trace the Raindrops</h1><p>Preschool fine motor practice</p>",
                              "filename": "raindrop-tracing.pdf",
                              "notes_markdown": "Print on A4 cardstock.",
                              "tag_names": ["Worksheet"]
                            }
                            """
                    )
                ),
                .completed(finishReason: "STOP"),
            ])
        )
        transport.appendTurn(
            .events([
                .textDelta("Created **Raindrop Rhythm** "),
                .textDelta("and generated your A4 tracing worksheet PDF."),
                .completed(finishReason: "STOP"),
            ])
        )

        store.draftText = "Create a Raindrop Rhythm lesson and save an A4 tracing worksheet directly to my Vault."
        await store.sendDraft()

        #expect(store.turnState == .idle)
        #expect(store.draftText.isEmpty)
        #expect(vaultMutationCount == 2)
        #expect(pdfRenderer.renderedHTMLDocuments.count == 1)
        #expect(pdfRenderer.renderedHTMLDocuments[0].contains("Trace the Raindrops"))

        // Verify real persisted Vault state via CubbyClient.
        let library = try await workspace.client.library()
        let createdLesson = try #require(library.lessons.first(where: { $0.title == "Raindrop Rhythm" }))
        let createdPDF = try #require(
            library.assets.first(where: { $0.title == "Raindrop Tracing Worksheet" })
        )
        #expect(createdPDF.kind == .pdf)
        #expect(createdPDF.filename == "raindrop-tracing.pdf")
        let pdfPath = try #require(createdPDF.localFilePath)
        let savedBytes = try Data(contentsOf: URL(fileURLWithPath: pdfPath))
        #expect(savedBytes == pdfRenderer.stubPDFData)

        // Verify quiet collapsible tool-activity pills (zero raw JSON) and inline result cards.
        let firstReply = try #require(store.messages.last(where: { $0.role == .model }))
        #expect(firstReply.toolActivities.count == 2)
        #expect(firstReply.toolActivities[0].displayLabel == "Created Lesson")
        #expect(firstReply.toolActivities[0].succeeded)
        #expect(firstReply.toolActivities[1].displayLabel == "Generated A4 PDF")
        #expect(firstReply.toolActivities[1].succeeded)
        #expect(!firstReply.toolActivities[0].pillText.contains("{"))
        #expect(firstReply.resultCards.contains(where: {
            $0.destination == .openLesson(lessonId: createdLesson.id)
        }))
        #expect(firstReply.resultCards.contains(where: {
            $0.destination == .openAssetQuickLook(assetId: createdPDF.id)
        }))

        // Second prompt: schedule the real created Lesson on Tuesday 2026-04-21 in the real Rust Vault.
        transport.appendTurn(
            .events([
                .functionCall(
                    GeminiFunctionCall(
                        id: "call-schedule",
                        name: "schedule_timetable_items",
                        argumentsJSON: """
                            {
                              "week_date": "2026-04-20",
                              "operations": [
                                {
                                  "action": "add",
                                  "destination": "slot",
                                  "week_row_id": "\(firstRowId)",
                                  "weekday": "tuesday",
                                  "item_kind": "lesson",
                                  "item_id": "\(createdLesson.id)"
                                }
                              ]
                            }
                            """
                    )
                ),
                .completed(finishReason: "STOP"),
            ])
        )
        transport.appendTurn(
            .events([
                .textDelta("Scheduled Raindrop Rhythm for Tuesday morning."),
                .completed(finishReason: "STOP"),
            ])
        )

        store.draftText = "Put Raindrop Rhythm on Tuesday morning."
        await store.sendDraft()

        #expect(store.turnState == .idle)
        #expect(vaultMutationCount == 3)

        // Verify real Rust Timetable persistence.
        let updatedWeek = try await workspace.client.timetableWeek(weekDate: "2026-04-20")
        let tuesdaySlots = updatedWeek.rows.flatMap(\.slots).filter { $0.weekday == 2 }
        #expect(tuesdaySlots.contains(where: { slot in
            slot.items.contains(where: { $0.targetId == createdLesson.id })
        }))

        let secondReply = try #require(store.messages.last(where: { $0.role == .model }))
        let timetableCard = try #require(secondReply.resultCards.first(where: {
            $0.destination == .openTimetableDay(isoDate: "2026-04-21")
        }))

        // Tap all three Cubby Result Cards and verify exact typed GeminiResultDestination emission.
        for card in firstReply.resultCards {
            store.openResultCard(card)
        }
        store.openResultCard(timetableCard)

        #expect(navigatedDestinations == [
            .openLesson(lessonId: createdLesson.id),
            .openAssetQuickLook(assetId: createdPDF.id),
            .openTimetableDay(isoDate: "2026-04-21"),
        ])
    }

    @Test func `destructive_hint true tool hard-pauses before execution, leaves Vault intact on Cancel, and executes only after Confirm`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-destructive")
        defer { workspace.cleanup() }

        // Seed a real Todo inside the real Rust Vault.
        let todo = try await workspace.client.createCalendarTodo(
            CreateMobileTodoInput(
                title: "Order washable glue sticks",
                notes: "Classroom supply",
                dueDate: "2026-04-22",
                eventId: nil
            )
        )

        let keychain = InMemoryGeminiKeychainStore(initialAPIKey: "AIza-test-key")
        let pdfRenderer = StubA4PdfRenderer()
        let transport = ScriptedGeminiTransport(turns: [
            // First attempt -> teacher will tap Cancel
            .events([
                .functionCall(
                    GeminiFunctionCall(
                        id: "del-1",
                        name: "delete_calendar_todo",
                        argumentsJSON: #"{"id":"\#(todo.id)"}"#
                    )
                ),
                .completed(finishReason: "STOP"),
            ]),
            // Second attempt -> teacher will tap Confirm, followed by model wrap-up
            .events([
                .functionCall(
                    GeminiFunctionCall(
                        id: "del-2",
                        name: "delete_calendar_todo",
                        argumentsJSON: #"{"id":"\#(todo.id)"}"#
                    )
                ),
                .completed(finishReason: "STOP"),
            ]),
            .events([
                .textDelta("Done—removed that Todo from your calendar."),
                .completed(finishReason: "STOP"),
            ]),
        ])

        var mutationCount = 0
        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: keychain,
            pdfRenderer: pdfRenderer,
            chatDatabase: workspace.chatDatabase,
            onVaultDidMutate: { mutationCount += 1 }
        )
        await store.load()

        // 1. Trigger destructive tool call -> MUST pause in .awaitingConfirmation!
        store.draftText = "Delete the glue sticks todo."
        await store.sendDraft()

        guard case .awaitingConfirmation(let pendingCancel) = store.turnState else {
            Issue.record("Expected awaitingConfirmation state, got \(store.turnState)")
            return
        }
        #expect(pendingCancel.toolName == "delete_calendar_todo")
        #expect(pendingCancel.affectedItems.contains(where: { $0.contains("Order washable glue sticks") }))

        // Todo MUST still exist in real Rust Vault prior to confirmation!
        let beforeCancelMonth = try await workspace.client.calendarMonth(year: 2026, month: 4)
        #expect(beforeCancelMonth.todos.contains(where: { $0.id == todo.id }))
        #expect(mutationCount == 0)

        // 2. Tap Cancel -> MUST NOT execute mcpCallToolJSON; Todo MUST remain intact!
        await store.cancelPendingToolCall()
        #expect(store.turnState == .idle)
        #expect(mutationCount == 0)

        let afterCancelMonth = try await workspace.client.calendarMonth(year: 2026, month: 4)
        #expect(afterCancelMonth.todos.contains(where: { $0.id == todo.id }))

        // 3. Trigger again and tap Confirm -> MUST execute real MCP delete_calendar_todo!
        store.draftText = "Yes, really delete the glue sticks todo."
        await store.sendDraft()

        #expect(store.background.step == nil)
        guard case .awaitingConfirmation(let pendingConfirm) = store.turnState else {
            Issue.record("Expected awaitingConfirmation before confirm")
            return
        }
        #expect(pendingConfirm.toolName == "delete_calendar_todo")

        // Still intact until Confirm is tapped!
        let stillThere = try await workspace.client.calendarMonth(year: 2026, month: 4)
        #expect(stillThere.todos.contains(where: { $0.id == todo.id }))

        await store.confirmPendingToolCall()
        #expect(store.turnState == .idle)
        #expect(mutationCount == 1)

        let afterConfirmMonth = try await workspace.client.calendarMonth(year: 2026, month: 4)
        #expect(!afterConfirmMonth.todos.contains(where: { $0.id == todo.id }))
    }

    @Test func `trash_inbox_items pauses with exact relative paths and unknown desktop-only tools fail closed`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-inbox-gate")
        defer { workspace.cleanup() }

        // Drop a real file into the Vault's Inbox directory.
        let inboxFileURL = workspace.storage.inboxDirectoryURL.appendingPathComponent("duplicate-scan.pdf")
        try Data("%PDF-1.4 dup".utf8).write(to: inboxFileURL)

        let keychain = InMemoryGeminiKeychainStore(initialAPIKey: "AIza-test-key")
        let pdfRenderer = StubA4PdfRenderer()
        let transport = ScriptedGeminiTransport(turns: [
            // Round 1: tries a disallowed desktop-only tool first (must fail closed without executing)
            .events([
                .functionCall(
                    GeminiFunctionCall(
                        id: "bad-1",
                        name: "submit_print_batch",
                        argumentsJSON: #"{"plan_token":"fake"}"#
                    )
                ),
                .completed(finishReason: "STOP"),
            ]),
            // Round 2: requests destructive trash_inbox_items
            .events([
                .functionCall(
                    GeminiFunctionCall(
                        id: "trash-1",
                        name: "trash_inbox_items",
                        argumentsJSON: #"{"relative_paths":["duplicate-scan.pdf"]}"#
                    )
                ),
                .completed(finishReason: "STOP"),
            ]),
        ])

        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: keychain,
            pdfRenderer: pdfRenderer,
            chatDatabase: workspace.chatDatabase
        )
        await store.load()

        store.draftText = "Clean up duplicate-scan.pdf from Inbox."
        await store.sendDraft()

        // First call was fail-closed blocked, second call paused on confirmation naming the exact file!
        guard case .awaitingConfirmation(let pending) = store.turnState else {
            Issue.record("Expected awaitingConfirmation for trash_inbox_items, got \(store.turnState)")
            return
        }
        #expect(pending.toolName == "trash_inbox_items")
        #expect(pending.affectedItems == ["duplicate-scan.pdf"])

        let reply = try #require(store.messages.last(where: { $0.role == .model }))
        #expect(reply.toolActivities.contains(where: { $0.toolName == "submit_print_batch" && !$0.succeeded }))
        #expect(FileManager.default.fileExists(atPath: inboxFileURL.path))

        await store.cancelPendingToolCall()
        #expect(store.turnState == .idle)
        #expect(FileManager.default.fileExists(atPath: inboxFileURL.path))
    }

    @Test func `cooperative cancellation mid-stream stops active stream cleanly`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-cancel")
        defer { workspace.cleanup() }

        let keychain = InMemoryGeminiKeychainStore(initialAPIKey: "AIza-test-key")
        let pdfRenderer = StubA4PdfRenderer()
        let transport = ScriptedGeminiTransport(turns: [
            .hangAfterFirstEvent(.textDelta("Starting a long lesson plan..."))
        ])

        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: keychain,
            pdfRenderer: pdfRenderer,
            chatDatabase: workspace.chatDatabase
        )
        await store.load()

        store.draftText = "Write a detailed week plan"
        let sendTask = Task { @MainActor in
            await store.sendDraft()
        }

        // Wait briefly until first streamed delta appears on MainActor.
        for _ in 0 ..< 100 {
            if store.messages.last(where: { $0.role == .model })?.text.contains("Starting") == true {
                break
            }
            try await Task.sleep(for: .milliseconds(10))
        }

        #expect(store.turnState == .streaming)
        #expect(store.background.step == .thinking)
        store.cancelCurrentTurn()
        #expect(store.background.step == nil)
        await sendTask.value

        #expect(store.turnState == .idle)
        #expect(transport.didObserveCancellation)
    }

    @Test func `local SQLite chat history persists across reload strictly outside vault_db`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-chatdb")
        defer { workspace.cleanup() }

        // Guardrail: GeminiChatDatabase must reject vault.db / CubbyVault paths.
        #expect(throws: GeminiChatDatabaseError.self) {
            _ = try GeminiChatDatabase(databaseURL: workspace.storage.vaultDatabaseURL)
        }

        let initialSyncStatus = try await workspace.client.syncStatus()
        let keychain = InMemoryGeminiKeychainStore(initialAPIKey: "AIza-test-key")
        let pdfRenderer = StubA4PdfRenderer()
        let transport = ScriptedGeminiTransport(turns: [
            .events([
                .functionCall(
                    GeminiFunctionCall(
                        id: "overview-1",
                        name: "get_vault_overview",
                        argumentsJSON: "{}"
                    )
                ),
                .completed(finishReason: "STOP"),
            ]),
            .events([
                .textDelta("Your Vault is ready for Monday morning!"),
                .completed(finishReason: "STOP"),
            ]),
        ])

        let store1 = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: keychain,
            pdfRenderer: pdfRenderer,
            chatDatabase: workspace.chatDatabase
        )
        await store1.load()

        store1.draftText = "Give me a quick overview."
        await store1.sendDraft()
        #expect(store1.turnState == .idle)
        #expect(store1.threads.count == 1)

        let threadId = try #require(store1.activeThreadId)

        // Reload in a brand-new GeminiStore instance backed by the same local chat SQLite DB.
        let store2 = GeminiStore(
            client: workspace.client,
            transport: ScriptedGeminiTransport(turns: []),
            keychain: keychain,
            pdfRenderer: pdfRenderer,
            chatDatabase: workspace.chatDatabase
        )
        await store2.load()

        #expect(store2.threads.count == 1)
        #expect(store2.activeThreadId == threadId)
        #expect(store2.messages.count == 2)
        #expect(store2.messages[0].text == "Give me a quick overview.")
        #expect(store2.messages[1].text == "Your Vault is ready for Monday morning!")
        #expect(store2.messages[1].toolActivities.count == 1)
        #expect(store2.messages[1].toolActivities[0].toolName == "get_vault_overview")

        // Verify gemini-chat.sqlite lives under CubbyLocal/ strictly outside CubbyVault/.
        #expect(FileManager.default.fileExists(atPath: workspace.storage.geminiChatDatabaseURL.path))
        #expect(
            !workspace.storage.geminiChatDatabaseURL.path.hasPrefix(
                workspace.storage.vaultDirectoryURL.path
            )
        )

        // Verify vault.db has ZERO chat tables and ZERO sync outbox noise from read-only chat!
        let afterSyncStatus = try await workspace.client.syncStatus()
        #expect(afterSyncStatus.latestOutboxSeq == initialSyncStatus.latestOutboxSeq)

        let vaultTables = try listSQLiteTableNames(at: workspace.storage.vaultDatabaseURL)
        #expect(!vaultTables.contains("gemini_threads"))
        #expect(!vaultTables.contains("gemini_messages"))
    }

    @Test func `offline error preserves draft prompt and attachment and succeeds on retry`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-offline")
        defer { workspace.cleanup() }

        let keychain = InMemoryGeminiKeychainStore(initialAPIKey: "AIza-test-key")
        let pdfRenderer = StubA4PdfRenderer()
        let transport = ScriptedGeminiTransport(turns: [
            .fail(.offline("The Internet connection appears to be offline.")),
            .events([
                .textDelta("Here is your circle-time activity from the worksheet photo."),
                .completed(finishReason: "STOP"),
            ]),
        ])

        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: keychain,
            pdfRenderer: pdfRenderer,
            chatDatabase: workspace.chatDatabase,
            retryPolicy: .immediate
        )
        await store.load()

        let photo = ComposerImageAttachment(
            mimeType: "image/jpeg",
            data: Data([0xFF, 0xD8, 0xFF, 0xE0]),
            displayName: "whiteboard.jpg"
        )
        store.draftText = "Turn this whiteboard sketch into a lesson"
        store.addAttachment(photo)

        await store.sendDraft()

        // Must enter retryable offline failure AND preserve the teacher's exact draft + attachment!
        guard case .failed(let failure) = store.turnState else {
            Issue.record("Expected offline failure state, got \(store.turnState)")
            return
        }
        #expect(failure.isOffline)
        #expect(failure.isRetryable)
        #expect(store.draftText == "Turn this whiteboard sketch into a lesson")
        #expect(store.pendingAttachments == [photo])
        #expect(store.messages.isEmpty)

        // Retry once back online -> succeeds cleanly with preserved multimodal attachment!
        await store.retryLastTurn()
        #expect(store.turnState == .idle)
        #expect(store.draftText.isEmpty)
        #expect(store.pendingAttachments.isEmpty)
        #expect(store.messages.count == 2)
        #expect(store.messages[0].attachments.count == 1)

        let retriedRequest = try #require(transport.recordedRequests.last)
        let lastUserTurn = try #require(retriedRequest.contents.last)
        #expect(lastUserTurn.parts.contains(where: {
            if case .inlineData(let att) = $0 {
                return att.mimeType == "image/jpeg" && att.data == photo.data
            }
            return false
        }))
    }

    @Test func `missing API key shows clean setup state without blocking offline Vault browsing`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-nokey")
        defer { workspace.cleanup() }

        let keychain = InMemoryGeminiKeychainStore(initialAPIKey: nil)
        let pdfRenderer = StubA4PdfRenderer()
        let transport = ScriptedGeminiTransport(turns: [])

        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: keychain,
            pdfRenderer: pdfRenderer,
            chatDatabase: workspace.chatDatabase
        )
        await store.load()

        #expect(!store.hasConfiguredAPIKey)
        #expect(store.turnState == .idle)

        // Offline browsing of Vault tabs continues to work without any Gemini API key.
        let today = try await workspace.client.today()
        #expect(!today.date.isEmpty)

        // Attempting to send without a key never hits network transport.
        store.draftText = "Hello"
        await store.sendDraft()
        #expect(transport.recordedRequests.isEmpty)
        if case .failed(let failure) = store.turnState {
            #expect(failure.isUnauthorized)
        } else {
            Issue.record("Expected unauthorized failure when API key is missing")
        }

        // Saving a key updates Keychain and clears the setup/auth state cleanly.
        try store.saveAPIKey("AIza-new-key")
        #expect(store.hasConfiguredAPIKey)
        #expect(try keychain.readGeminiAPIKey() == "AIza-new-key")
        #expect(store.turnState == .idle)
    }

    @Test func `delete_calendar_event pauses with event title and linked-todo warning and enforces bounded tool loop`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-event-loop")
        defer { workspace.cleanup() }

        let event = try await workspace.client.createCalendarEvent(
            CreateMobileEventInput(
                title: "Spring Family Picnic",
                startDate: "2026-05-08",
                endDate: nil,
                startTime: "10:00",
                endTime: "12:00",
                color: "emerald",
                notes: "Bring picnic blankets"
            )
        )

        let keychain = InMemoryGeminiKeychainStore(initialAPIKey: "AIza-test-key")
        let pdfRenderer = StubA4PdfRenderer()
        let transport = ScriptedGeminiTransport(turns: [
            // Turn 1: requests delete_calendar_event with deleteLinkedTodos = true
            .events([
                .functionCall(
                    GeminiFunctionCall(
                        id: "del-evt-1",
                        name: "delete_calendar_event",
                        argumentsJSON: #"{"id":"\#(event.id)","deleteLinkedTodos":true}"#
                    )
                ),
                .completed(finishReason: "STOP"),
            ]),
            // Turn 2 (after Confirm): final text
            .events([
                .textDelta("Removed Spring Family Picnic."),
                .completed(finishReason: "STOP"),
            ]),
            // Turns 3-4: infinite loop test capped at maxToolRounds = 2
            .events([
                .functionCall(GeminiFunctionCall(id: "loop-1", name: "get_vault_overview", argumentsJSON: "{}")),
                .completed(finishReason: "STOP"),
            ]),
            .events([
                .functionCall(GeminiFunctionCall(id: "loop-2", name: "get_vault_overview", argumentsJSON: "{}")),
                .completed(finishReason: "STOP"),
            ]),
        ])

        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: keychain,
            pdfRenderer: pdfRenderer,
            chatDatabase: workspace.chatDatabase,
            maxToolRounds: 2
        )
        await store.load()

        store.draftText = "Delete the picnic event and its linked todos."
        await store.sendDraft()

        guard case .awaitingConfirmation(let pending) = store.turnState else {
            Issue.record("Expected awaitingConfirmation for delete_calendar_event")
            return
        }
        #expect(pending.toolName == "delete_calendar_event")
        #expect(pending.affectedItems.contains(where: { $0.contains("Spring Family Picnic") }))
        #expect(pending.warningDetail?.contains("permanently deleted") == true)

        // Confirm deletes the real Calendar Event.
        await store.confirmPendingToolCall()
        #expect(store.turnState == .idle)
        let mayCalendar = try await workspace.client.calendarMonth(year: 2026, month: 5)
        #expect(!mayCalendar.events.contains(where: { $0.id == event.id }))

        // Verify bounded tool-loop protection terminates cleanly after maxToolRounds = 2.
        store.draftText = "Keep checking overview forever."
        await store.sendDraft()
        #expect(store.turnState == .idle)
        let boundedReply = try #require(store.messages.last(where: { $0.role == .model }))
        #expect(boundedReply.toolActivities.count == 2)
        #expect(boundedReply.text.contains("Stopped after 2 tool steps"))
    }

    @Test func `new-chat offline rollback preserves activeThreadId nil and retry creates a separate thread instead of appending into an older thread`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-newchat-rollback")
        defer { workspace.cleanup() }

        let keychain = InMemoryGeminiKeychainStore(initialAPIKey: "AIza-test-key")
        let pdfRenderer = StubA4PdfRenderer()
        let transport = ScriptedGeminiTransport(turns: [
            // Turn 1: creates existing thread T1
            .events([.textDelta("Reply in thread 1."), .completed(finishReason: "STOP")]),
            // Turn 2: New Chat hits offline error
            .fail(.offline("Offline")),
            // Turn 3: Retry succeeds into a brand-new thread T2
            .events([.textDelta("Reply in thread 2."), .completed(finishReason: "STOP")]),
        ])

        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: keychain,
            pdfRenderer: pdfRenderer,
            chatDatabase: workspace.chatDatabase,
            retryPolicy: .immediate
        )
        await store.load()

        // Create thread T1
        store.draftText = "First thread prompt"
        await store.sendDraft()
        let thread1Id = try #require(store.activeThreadId)
        #expect(store.threads.count == 1)

        // Start a brand-new chat while T1 exists, then fail offline
        store.startNewThread()
        #expect(store.activeThreadId == nil)
        #expect(store.messages.isEmpty)

        store.draftText = "Second thread prompt"
        await store.sendDraft()

        // Must stay on nil activeThreadId (NEVER hijack T1!) with draft preserved
        #expect(store.activeThreadId == nil)
        #expect(store.draftText == "Second thread prompt")
        #expect(store.messages.isEmpty)

        // Retry must create a brand-new thread T2 != T1, leaving T1 untouched!
        await store.retryLastTurn()
        #expect(store.turnState == .idle)
        let thread2Id = try #require(store.activeThreadId)
        #expect(thread2Id != thread1Id)
        #expect(store.threads.count == 2)

        let thread1Messages = try await workspace.chatDatabase.loadMessages(threadId: thread1Id)
        #expect(thread1Messages.count == 2)
        #expect(thread1Messages[0].text == "First thread prompt")
    }

    @Test func `stale cancelled turn never clobbers an immediate resend`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-stale-cancel")
        defer { workspace.cleanup() }

        let keychain = InMemoryGeminiKeychainStore(initialAPIKey: "AIza-test-key")
        let pdfRenderer = StubA4PdfRenderer()
        let transport = ScriptedGeminiTransport(turns: [
            .hangAfterFirstEvent(.textDelta("Hanging first turn...")),
            .events([.textDelta("Fresh second turn answer."), .completed(finishReason: "STOP")]),
        ])

        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: keychain,
            pdfRenderer: pdfRenderer,
            chatDatabase: workspace.chatDatabase
        )
        await store.load()

        store.draftText = "First hanging prompt"
        let firstTask = Task { @MainActor in
            await store.sendDraft()
        }

        for _ in 0 ..< 100 {
            if store.messages.last(where: { $0.role == .model })?.text.contains("Hanging") == true {
                break
            }
            try await Task.sleep(for: .milliseconds(10))
        }

        // Cancel first turn and IMMEDIATELY start a new thread + send second prompt while firstTask unwinds.
        store.cancelCurrentTurn()
        store.startNewThread()
        store.draftText = "Second prompt"
        await store.sendDraft()
        await firstTask.value

        #expect(store.turnState == .idle)
        #expect(store.activeThreadId != nil)
        #expect(store.messages.count == 2)
        #expect(store.messages[0].text == "Second prompt")
        #expect(store.messages[1].text == "Fresh second turn answer.")
    }

    @Test func `mid-turn offline error after a tool round is cleanly retryable without re-running round 0`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-midturn-retry")
        defer { workspace.cleanup() }

        let keychain = InMemoryGeminiKeychainStore(initialAPIKey: "AIza-test-key")
        let pdfRenderer = StubA4PdfRenderer()
        let transport = ScriptedGeminiTransport(turns: [
            // Round 0: succeeds and runs get_vault_overview
            .events([
                .functionCall(GeminiFunctionCall(id: "ov-1", name: "get_vault_overview", argumentsJSON: "{}")),
                .completed(finishReason: "STOP"),
            ]),
            // Round 1: drops offline
            .fail(.offline("Connection lost mid-turn")),
            // Retry of Round 1: succeeds
            .events([
                .textDelta("Recovered after brief drop!"),
                .completed(finishReason: "STOP"),
            ]),
        ])

        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: keychain,
            pdfRenderer: pdfRenderer,
            chatDatabase: workspace.chatDatabase,
            retryPolicy: .immediate
        )
        await store.load()

        store.draftText = "Check my vault overview"
        await store.sendDraft()

        guard case .failed(let failure) = store.turnState else {
            Issue.record("Expected mid-turn offline failure, got \(store.turnState)")
            return
        }
        #expect(failure.isOffline)
        #expect(failure.isRetryable)

        await store.retryLastTurn()
        #expect(store.turnState == .idle)
        #expect(store.messages.count == 2)
        let reply = try #require(store.messages.last(where: { $0.role == .model }))
        // Tool executed exactly ONCE (not duplicated on retry) and final text recovered!
        #expect(reply.toolActivities.count == 1)
        #expect(reply.text == "Recovered after brief drop!")
    }

    @Test func `PdfRendererError cancelled propagates as cooperative cancellation rather than failed tool pill`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-pdf-cancel")
        defer { workspace.cleanup() }

        let keychain = InMemoryGeminiKeychainStore(initialAPIKey: "AIza-test-key")
        let pdfRenderer = StubA4PdfRenderer()
        pdfRenderer.errorToThrow = PdfRendererError.cancelled

        let transport = ScriptedGeminiTransport(turns: [
            .events([
                .functionCall(
                    GeminiFunctionCall(
                        id: "pdf-cancel-1",
                        name: GeminiMCPHost.renderHTMLToPDFAssetToolName,
                        argumentsJSON: #"{"title":"Cancelled Sheet","html":"<h1>Hi</h1>"}"#
                    )
                ),
                .completed(finishReason: "STOP"),
            ])
        ])

        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: keychain,
            pdfRenderer: pdfRenderer,
            chatDatabase: workspace.chatDatabase
        )
        await store.load()

        store.draftText = "Make a worksheet PDF"
        await store.sendDraft()

        #expect(store.turnState == .idle)
        let reply = store.messages.last(where: { $0.role == .model })
        #expect(reply == nil || reply?.toolActivities.isEmpty == true)
        #expect(transport.recordedRequests.count == 1)
    }

    @Test func `photo-only user turns preserve strict role alternation in history`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-photo-history")
        defer { workspace.cleanup() }

        let keychain = InMemoryGeminiKeychainStore(initialAPIKey: "AIza-test-key")
        let pdfRenderer = StubA4PdfRenderer()
        let transport = ScriptedGeminiTransport(turns: [
            .events([.textDelta("I see a phonics worksheet!"), .completed(finishReason: "STOP")]),
            .events([.textDelta("Here is a matching circle-time game."), .completed(finishReason: "STOP")]),
        ])

        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: keychain,
            pdfRenderer: pdfRenderer,
            chatDatabase: workspace.chatDatabase
        )
        await store.load()

        // Turn 1: photo-only message (empty text!)
        store.addAttachment(
            ComposerImageAttachment(
                mimeType: "image/jpeg",
                data: Data([0xFF, 0xD8, 0xFF]),
                displayName: "worksheet.jpg"
            )
        )
        await store.sendDraft()
        #expect(store.turnState == .idle)

        // Turn 2: follow-up text prompt -> outgoing history MUST start with `.user` and strictly alternate!
        store.draftText = "Suggest a game for it"
        await store.sendDraft()
        #expect(store.turnState == .idle)

        let secondRequest = try #require(transport.recordedRequests.last)
        let roles = secondRequest.contents.map(\.role)
        #expect(roles == [.user, .model, .user])
    }

    // MARK: - SQLite Introspection Helper

    private func listSQLiteTableNames(at url: URL) throws -> Set<String> {
        var db: OpaquePointer?
        guard sqlite3_open_v2(url.path, &db, SQLITE_OPEN_READONLY, nil) == SQLITE_OK,
            let handle = db
        else {
            throw GeminiChatDatabaseError.openFailed("Could not inspect vault.db")
        }
        defer { sqlite3_close_v2(handle) }

        var stmt: OpaquePointer?
        let sql = "SELECT name FROM sqlite_master WHERE type = 'table';"
        guard sqlite3_prepare_v2(handle, sql, -1, &stmt, nil) == SQLITE_OK else {
            throw GeminiChatDatabaseError.executionFailed("Could not query sqlite_master")
        }
        defer { sqlite3_finalize(stmt) }

        var names: Set<String> = []
        while sqlite3_step(stmt) == SQLITE_ROW {
            if let cString = sqlite3_column_text(stmt, 0) {
                names.insert(String(cString: cString))
            }
        }
        return names
    }
}
