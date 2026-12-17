import CoreGraphics
import CubbyClient
@testable import CubbyGemini
import Foundation
import Testing

@Suite("Context-Aware Gemini Planning, Scoped Drafts, Lifecycle & Banners")
struct ContextAwarePlanningTests {
    private func makeA4PDF(marker: String = "v1") throws -> Data {
        let data = NSMutableData()
        var box = CGRect(x: 0, y: 0, width: 595.28, height: 841.89)
        let consumer = try #require(CGDataConsumer(data: data))
        let context = try #require(CGContext(consumer: consumer, mediaBox: &box, nil))
        context.beginPDFPage(nil)
        context.strokeEllipse(in: CGRect(x: 40, y: 40, width: 30, height: 30))
        context.endPDFPage()
        context.closePDF()
        var bytes = data as Data
        bytes.append(Data("\n% \(marker)\n".utf8))
        return bytes
    }

    @Test func `scoped drafts isolate two Slots, unscheduled Lesson, and general chat, and end restoration on first send`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-scoped-drafts")
        defer { workspace.cleanup() }

        // Seed a Theme, Lesson with Props, and two Timetable Slots in the real Rust Vault.
        _ = try await workspace.client.mcpCallToolJSON(
            name: "create_lesson",
            argumentsJSON: """
                {
                  "title": "Counting Apples",
                  "aims_markdown": "Count 1-5 with red counters.\\nKeep transitions calm.",
                  "props": ["Red wooden apples", "Number mat"]
                }
                """
        )
        let lesson = try #require(try await workspace.client.library().lessons.first)

        _ = try await workspace.client.mcpCallToolJSON(
            name: "manage_timetable_week",
            argumentsJSON: """
                {
                  "week_date": "2026-04-20",
                  "action": "upsert_row",
                  "start_time": "09:00",
                  "end_time": "09:30",
                  "default_label": "Morning Circle"
                }
                """
        )
        _ = try await workspace.client.mcpCallToolJSON(
            name: "manage_timetable_week",
            argumentsJSON: """
                {
                  "week_date": "2026-04-20",
                  "action": "upsert_row",
                  "start_time": "11:00",
                  "end_time": "11:15",
                  "default_label": "Short Transition"
                }
                """
        )
        let week = try await workspace.client.timetableWeek(weekDate: "2026-04-20")
        let monRow = try #require(week.rows.first(where: { $0.startTime == "09:00" }))
        let thuRow = try #require(week.rows.first(where: { $0.startTime == "11:00" }))

        _ = try await workspace.client.mcpCallToolJSON(
            name: "schedule_timetable_items",
            argumentsJSON: """
                {
                  "week_date": "2026-04-20",
                  "operations": [
                    {"action":"add","destination":"slot","week_row_id":"\(monRow.id)","weekday":"monday","item_kind":"lesson","item_id":"\(lesson.id)"},
                    {"action":"add","destination":"slot","week_row_id":"\(thuRow.id)","weekday":"thursday","item_kind":"lesson","item_id":"\(lesson.id)"}
                  ]
                }
                """
        )
        _ = try await workspace.client.mcpCallToolJSON(
            name: "update_timetable_slot",
            argumentsJSON: """
                {
                  "week_date": "2026-04-20",
                  "updates": [
                    {
                      "week_row_id": "\(thuRow.id)",
                      "weekday": "thursday",
                      "freeform_note": "Assembly right after, keep it brisk."
                    }
                  ]
                }
                """
        )

        let mondaySlot = PlanningSlotOrigin(
            weekStartDate: "2026-04-20",
            weekRowId: monRow.id,
            weekday: 1,
            date: "2026-04-20",
            dayName: "Monday",
            startTime: "09:00",
            endTime: "09:30",
            effectiveLabel: "Morning Circle"
        )
        let thursdaySlot = PlanningSlotOrigin(
            weekStartDate: "2026-04-20",
            weekRowId: thuRow.id,
            weekday: 4,
            date: "2026-04-23",
            dayName: "Thursday",
            startTime: "11:00",
            endTime: "11:15",
            effectiveLabel: "Short Transition",
            freeformNote: "Assembly right after, keep it brisk."
        )

        let transport = ScriptedGeminiTransport(turns: [
            .events([.textDelta("Here is your brisk 15-minute activity!"), .completed(finishReason: "STOP")])
        ])
        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "AIza-test"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase
        )
        await store.load()

        // 1. Monday 30-min Slot draft
        #expect(await store.openContextualDraft(lessonId: lesson.id, slot: mondaySlot))
        store.draftText = "Plan a 30-minute Monday version"
        await store.selectAudience(.nursery)
        #expect(store.planningContext?.slot?.durationMinutes == 30)

        // 2. Thursday 15-min Slot draft (independent!)
        #expect(await store.openContextualDraft(lessonId: lesson.id, slot: thursdaySlot))
        #expect(store.draftText.isEmpty)
        #expect(store.audience == .auto)
        #expect(store.planningContext?.slot?.durationMinutes == 15)
        #expect(store.planningContext?.slot?.freeformNote == "Assembly right after, keep it brisk.")
        store.applyShortcut(.fiveMinuteActivity)
        store.draftText += " Keep props minimal."

        // 3. Unscheduled Lesson draft (no Slot — MUST NOT infer Monday or Thursday!)
        #expect(await store.openContextualDraft(lessonId: lesson.id, slot: nil))
        #expect(store.draftText.isEmpty)
        #expect(store.planningContext?.slot == nil)
        store.draftText = "Prepare before scheduling"
        store.removePlanningContext()
        #expect(store.isContextRemoved)

        // 4. General tab draft (completely separate)
        #expect(await store.openGeneralDraft())
        #expect(store.draftText.isEmpty)
        #expect(store.planningContext == nil)
        store.draftText = "General weekly reflection"

        // Zero network traffic occurred during all draft opens/edits!
        #expect(transport.recordedRequests.isEmpty)

        // Reopen Monday draft -> restored with audience!
        #expect(await store.openContextualDraft(lessonId: lesson.id, slot: mondaySlot))
        #expect(store.draftText == "Plan a 30-minute Monday version")
        #expect(store.audience == .nursery)

        // Reopen unscheduled draft -> context removal preserved (NEVER silently reattached)!
        #expect(await store.openContextualDraft(lessonId: lesson.id, slot: nil))
        #expect(store.draftText == "Prepare before scheduling")
        #expect(store.isContextRemoved)
        #expect(store.planningContext == nil)

        // Explicit Undo restores Planning Context cleanly on demand
        await store.restorePlanningContext()
        #expect(!store.isContextRemoved)
        #expect(store.planningContext?.lessonId == lesson.id)
        store.removePlanningContext()
        #expect(store.isContextRemoved)

        // Reopen Thursday draft -> restored, then SEND first message!
        #expect(await store.openContextualDraft(lessonId: lesson.id, slot: thursdaySlot))
        #expect(store.draftText.contains("Keep props minimal."))
        #expect(store.activeShortcut == .fiveMinuteActivity)
        await store.sendDraft()

        // Verify outbound request contains Thursday's 15-minute timing, Props as requirements, and Lesson title!
        let sentRequest = try #require(transport.recordedRequests.first)
        let sentText = sentRequest.contents.flatMap(\.parts).compactMap { part -> String? in
            if case .text(let s) = part { return s }
            return nil
        }.joined(separator: "\n")
        #expect(sentText.contains("Counting Apples"))
        #expect(sentText.contains("15 minutes"))
        #expect(sentText.contains("Assembly right after, keep it brisk."))
        #expect(sentText.contains("Red wooden apples"))
        #expect(sentText.contains("do not assume these are already on hand"))

        // Contextual chat title uses "Lesson title · Request type"
        let createdThread = try #require(store.threads.first)
        #expect(createdThread.title == "Counting Apples · Five-minute activity")

        // Sending the first message ends draft restoration for Thursday Slot (fresh composer on next open)
        #expect(await store.openContextualDraft(lessonId: lesson.id, slot: thursdaySlot))
        #expect(store.draftText.isEmpty)
        // Monday and general drafts are still intact!
        #expect(await store.openContextualDraft(lessonId: lesson.id, slot: mondaySlot))
        #expect(store.draftText == "Plan a 30-minute Monday version")
        #expect(await store.openGeneralDraft())
        #expect(store.draftText == "General weekly reflection")
    }

    @Test func `planning context includes grouped metadata under ADR-0006, sends only selected files, detects local edits, and preserves sent history`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-context-groups")
        defer { workspace.cleanup() }

        // Seed a Lesson + standalone Asset + Asset Group with group-owned Tag
        _ = try await workspace.client.mcpCallToolJSON(
            name: "create_lesson",
            argumentsJSON: #"{"title":"Pattern Explorers","aims_markdown":"Build AB patterns.","props":["Pattern blocks"]}"#
        )
        let lesson = try #require(try await workspace.client.library().lessons.first)

        let pdfBytesA = try makeA4PDF(marker: "standalone-sheet")
        let pdfBytesB = try makeA4PDF(marker: "group-member-1")
        let pdfBytesC = try makeA4PDF(marker: "group-member-2")

        let standalone = try await workspace.client.saveGeneratedPdfAsset(
            SaveGeneratedPdfAssetInput(
                filename: "pattern-warmup.pdf",
                pdfBytes: pdfBytesA,
                title: "Pattern Warmup",
                notesMarkdown: "Use at circle time",
                themeIds: [],
                tagNames: ["Math"],
                lessonId: lesson.id,
                groupId: nil
            )
        )
        let member1 = try await workspace.client.saveGeneratedPdfAsset(
            SaveGeneratedPdfAssetInput(
                filename: "cards-a.pdf",
                pdfBytes: pdfBytesB,
                title: "Pattern Cards A",
                notesMarkdown: "Red and blue strips",
                themeIds: [],
                tagNames: [],
                lessonId: nil,
                groupId: nil
            )
        )
        let member2 = try await workspace.client.saveGeneratedPdfAsset(
            SaveGeneratedPdfAssetInput(
                filename: "cards-b.pdf",
                pdfBytes: pdfBytesC,
                title: "Pattern Cards B",
                notesMarkdown: "Green and yellow strips",
                themeIds: [],
                tagNames: [],
                lessonId: nil,
                groupId: nil
            )
        )
        _ = try await workspace.client.mcpCallToolJSON(
            name: "manage_asset_group",
            argumentsJSON: """
                {
                  "title": "Pattern Card Pack",
                  "add_asset_ids": ["\(member1.id)", "\(member2.id)"],
                  "tag_names": ["PrintablePack"]
                }
                """
        )
        let createdGroup = try #require(try await workspace.client.library().assetGroups.first)
        _ = try await workspace.client.mcpCallToolJSON(
            name: "update_lesson",
            argumentsJSON: """
                {
                  "lesson_id": "\(lesson.id)",
                  "link_group_ids": ["\(createdGroup.id)"]
                }
                """
        )

        let transport = ScriptedGeminiTransport(turns: [
            // Round 1: Gemini inspects the unselected standalone asset on demand
            .events([
                .functionCall(
                    GeminiFunctionCall(
                        id: "inspect-1",
                        name: "inspect_item",
                        argumentsJSON: #"{"kind":"asset","id":"\#(standalone.id)"}"#
                    )
                ),
                .completed(finishReason: "STOP"),
            ]),
            // Round 2: final reply
            .events([
                .textDelta("Adapted using Pattern Cards A and Pattern Warmup!"),
                .completed(finishReason: "STOP"),
            ]),
        ])

        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "AIza-test"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase
        )
        await store.load()

        #expect(await store.openContextualDraft(lessonId: lesson.id, slot: nil))
        let initialCtx = try #require(store.planningContext)
        #expect(initialCtx.standaloneAssets.count == 1)
        #expect(initialCtx.assetGroups.count == 1)
        #expect(initialCtx.assetGroups[0].title == "Pattern Card Pack")
        #expect(initialCtx.assetGroups[0].tags.contains("PrintablePack"))
        #expect(initialCtx.assetGroups[0].members.count == 2)

        // Select ONLY one member inside the group (Pattern Cards A)
        store.toggleContextAssetSelection(member1.id)
        store.draftText = "Make an easier version of Pattern Cards A"

        // Simulate a synced local edit to the Lesson BEFORE Send!
        _ = try await workspace.client.updateLesson(
            lessonId: lesson.id,
            title: nil,
            aimsMarkdown: "Build AB and AAB patterns with large foam shapes."
        )

        await store.sendDraft()

        // Notice emitted AND typed instructions preserved!
        #expect(store.contextUpdateNotice == PlanningContextAssembler.updatedDraftNotice)
        let firstRequest = try #require(transport.recordedRequests.first)
        let firstUserTurn = try #require(firstRequest.contents.first)

        // Verify updated Lesson aims reached Gemini AND ONLY member1's bytes were attached!
        let promptText = firstUserTurn.parts.compactMap { part -> String? in
            if case .text(let s) = part { return s }
            return nil
        }.joined(separator: "\n")
        #expect(promptText.contains("Build AB and AAB patterns with large foam shapes."))
        #expect(promptText.contains("Pattern Card Pack"))
        #expect(promptText.contains("PrintablePack"))
        #expect(promptText.contains("Pattern Warmup"))

        let inlinePayloads = firstUserTurn.parts.compactMap { part -> Data? in
            if case .inlineData(let att) = part { return att.data }
            return nil
        }
        #expect(inlinePayloads == [pdfBytesB])

        // On-demand inspect_item activity pill shows Asset name ("Inspected Pattern Warmup")
        let reply = try #require(store.messages.last(where: { $0.role == .model }))
        #expect(reply.toolActivities.contains(where: {
            $0.toolName == "inspect_item" && $0.displayLabel.contains("Pattern Warmup")
        }))

        // Edit the Lesson again AFTER Send -> persisted sentContext in DB stays immutable!
        _ = try await workspace.client.updateLesson(
            lessonId: lesson.id,
            title: "Completely Renamed Lesson",
            aimsMarkdown: "Changed after send."
        )
        let reopened = GeminiStore(
            client: workspace.client,
            transport: ScriptedGeminiTransport(turns: []),
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "AIza-test"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase
        )
        await reopened.load()
        let savedUserMessage = try #require(reopened.messages.first(where: { $0.role == .user }))
        #expect(savedUserMessage.sentContext?.lessonTitle == "Pattern Explorers")
        #expect(savedUserMessage.sentContext?.aimsMarkdown == "Build AB and AAB patterns with large foam shapes.")
    }

    @Test func `background completion banner, confirmation banner dismissal without consent, conflict resolution, and offline guards`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-lifecycle-banners")
        defer { workspace.cleanup() }

        let todo = try await workspace.client.createCalendarTodo(
            CreateMobileTodoInput(
                title: "Buy finger paint",
                notes: nil,
                dueDate: "2026-04-22",
                eventId: nil
            )
        )

        let (stream, reply) = AsyncThrowingStream<GeminiStreamEvent, Error>.makeStream()
        let transport = ScriptedGeminiTransport(turns: [
            .controlled(stream),
            .events([
                .functionCall(
                    GeminiFunctionCall(
                        id: "del-paint",
                        name: "delete_calendar_todo",
                        argumentsJSON: #"{"id":"\#(todo.id)"}"#
                    )
                ),
                .completed(finishReason: "STOP"),
            ]),
        ])

        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "AIza-test"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase
        )
        await store.load()

        // 1. Offline blocks Send and reconnect does NOT auto-send
        store.isOffline = true
        store.draftText = "Draft while offline"
        #expect(!store.canSendDraft)
        await store.sendDraft()
        #expect(transport.recordedRequests.isEmpty)
        #expect(store.draftText == "Draft while offline")

        store.isOffline = false
        #expect(store.canSendDraft)
        #expect(transport.recordedRequests.isEmpty) // No auto-send on reconnect!

        // 2. Start request, dismiss sheet -> keeps running, conflict blocks switching, emits completion banner
        store.setPresentationMode(.geminiTab)
        let sendTask = Task { @MainActor in
            await store.sendDraft()
        }
        for _ in 0..<200 where transport.recordedRequests.isEmpty {
            try await Task.sleep(for: .milliseconds(10))
        }
        store.setPresentationMode(.hidden)

        // Attempting to open a different chat raises a conflict WITHOUT cancelling!
        let openedImmediately = await store.openContextualDraft(lessonId: "some-lesson", slot: nil)
        #expect(!openedImmediately)
        #expect(store.activeRequestConflict != nil)
        #expect(store.isBusy)

        // Dismissing conflict changes nothing
        store.dismissConflict()
        #expect(store.activeRequestConflict == nil)
        #expect(store.isBusy)

        // Finish stream while hidden -> emits completion banner
        reply.yield(.textDelta("All done!"))
        reply.yield(.completed(finishReason: "STOP"))
        reply.finish()
        await sendTask.value

        let completionBanner = try #require(store.activeBanner)
        #expect(completionBanner.actionLabel == "View")
        #expect(await store.openBanner(completionBanner))
        #expect(store.activeBanner == nil)

        // 3. Paused confirmation while hidden -> confirmation banner; dismissing banner NEVER consents!
        store.setPresentationMode(.hidden)
        store.draftText = "Delete the paint todo"
        await store.sendDraft()

        #expect(store.isAwaitingConfirmation)
        let confirmBanner = try #require(store.activeBanner)
        #expect(confirmBanner.message == "Gemini needs your confirmation")
        #expect(confirmBanner.actionLabel == "Review")

        // Dismiss banner -> Todo MUST still exist and turnState MUST remain .awaitingConfirmation!
        store.dismissBanner()
        #expect(store.activeBanner == nil)
        #expect(store.isAwaitingConfirmation)
        let monthStillThere = try await workspace.client.calendarMonth(year: 2026, month: 4)
        #expect(monthStillThere.todos.contains(where: { $0.id == todo.id }))

        // Switching while awaiting confirmation requires conflict resolution
        let switched = await store.openGeneralDraft()
        #expect(!switched)
        #expect(store.activeRequestConflict?.isAwaitingConfirmation == true)

        // Explicit Cancel & Continue cancels pending tool (without deleting Todo!) and opens general draft
        await store.resolveConflictCancelAndContinue()
        #expect(!store.isAwaitingConfirmation)
        #expect(store.activeThreadId == nil)
        let monthAfterCancel = try await workspace.client.calendarMonth(year: 2026, month: 4)
        #expect(monthAfterCancel.todos.contains(where: { $0.id == todo.id }))

        // Stale banner from cancelled request must NOT redirect!
        #expect(!(await store.openBanner(confirmBanner)))
    }

    @Test func `missing Slot and missing selected file preserve draft without substituting, and embedded save_generated_file_asset respects preview-by-default`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-missing-and-mcp")
        defer { workspace.cleanup() }

        _ = try await workspace.client.mcpCallToolJSON(
            name: "create_lesson",
            argumentsJSON: #"{"title":"Sensory Bins","aims_markdown":"Explore textures.","props":["Dry rice"]}"#
        )
        let lesson = try #require(try await workspace.client.library().lessons.first)

        let missingSlot = PlanningSlotOrigin(
            weekStartDate: "2026-04-20",
            weekRowId: "nonexistent-row",
            weekday: 2,
            date: "2026-04-21",
            dayName: "Tuesday",
            startTime: "10:00",
            endTime: "10:30"
        )

        let pdfBytes = try makeA4PDF(marker: "mcp-intercept")
        let transport = ScriptedGeminiTransport(turns: [
            // Model tries calling save_generated_file_asset without explicit save request -> must become preview!
            .events([
                .functionCall(
                    GeminiFunctionCall(
                        id: "save-bypass",
                        name: "save_generated_file_asset",
                        argumentsJSON: """
                            {
                              "title": "Texture Checklist",
                              "filename": "texture-checklist.pdf",
                              "content_base64": "\(pdfBytes.base64EncodedString())"
                            }
                            """
                    )
                ),
                .completed(finishReason: "STOP"),
            ]),
            .events([
                .textDelta("Created a preview checklist for you."),
                .completed(finishReason: "STOP"),
            ]),
        ])

        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "AIza-test"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase
        )
        await store.load()

        // Opening with a Slot that no longer exists preserves draft and explains without substituting!
        #expect(await store.openContextualDraft(lessonId: lesson.id, slot: missingSlot))
        #expect(store.planningContext?.slot == nil)
        #expect(store.unavailableSourceNotice != nil)
        store.draftText = "Make a texture checklist"
        await store.sendDraft()

        // Freeform contextual title uses "Lesson title · <shortened first message>"
        #expect(store.threads.first?.title == "Sensory Bins · Make a texture checklist")

        // Embedded save_generated_file_asset was intercepted into Temporary Preview (ZERO Vault Assets!)
        #expect(try await workspace.client.library().assets.isEmpty)
        let reply = try #require(store.messages.last(where: { $0.role == .model }))
        let materialId = try #require(reply.previewMaterialIds.first)
        #expect(store.previewMaterial(id: materialId)?.title == "Texture Checklist")

        // General chat attach without destination throws lessonDestinationRequired before writing!
        #expect(await store.openGeneralDraft())
        let generalTransport = ScriptedGeminiTransport(turns: [
            .events([
                .functionCall(
                    GeminiFunctionCall(
                        id: "gen-pdf",
                        name: "generate_pdf_asset",
                        argumentsJSON: #"{"title":"General Sheet","brief":"One simple tracing line."}"#
                    )
                ),
                .completed(finishReason: "STOP"),
            ]),
            .events([.textDelta("Which lesson should I attach this to?"), .completed(finishReason: "STOP")]),
        ])
        generalTransport.pdfResponse = pdfBytes
        let generalStore = GeminiStore(
            client: workspace.client,
            transport: generalTransport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "AIza-test"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase
        )
        await generalStore.load()
        #expect(await generalStore.openGeneralDraft())
        generalStore.draftText = "Make a worksheet and attach it to the lesson"
        await generalStore.sendDraft()

        // Ambiguous destination: ZERO Vault Assets written!
        #expect(try await workspace.client.library().assets.isEmpty)
        let genReply = try #require(generalStore.messages.last(where: { $0.role == .model }))
        let genMatId = try #require(genReply.previewMaterialIds.first)
        await #expect(throws: GeminiPreviewError.lessonDestinationRequired) {
            _ = try await generalStore.attachPreviewToLesson(materialId: genMatId, lessonId: nil)
        }
        // Still zero Assets after cancelled/unresolved destination!
        #expect(try await workspace.client.library().assets.isEmpty)
    }

    @Test func `late response from cancelled first request never clobbers newer draft or thread, and newly missing Lesson at Send preserves draft`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-late-response")
        defer { workspace.cleanup() }

        let (firstStream, firstReply) = AsyncThrowingStream<GeminiStreamEvent, Error>.makeStream()
        let transport = ScriptedGeminiTransport(turns: [
            .controlled(firstStream),
            .events([.textDelta("Second reply wins"), .completed(finishReason: "STOP")]),
        ])

        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "AIza-test"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase
        )
        await store.load()
        store.setPresentationMode(.hidden)

        // Start delayed first request
        store.draftText = "First delayed request"
        let firstTask = Task { @MainActor in
            await store.sendDraft()
        }
        for _ in 0..<200 where transport.recordedRequests.isEmpty {
            try await Task.sleep(for: .milliseconds(10))
        }

        // Cancel first request, start a new chat, type & send a second request, then type a newer draft
        store.cancelCurrentTurn()
        #expect(await store.openGeneralDraft())
        store.draftText = "Second fresh request"
        await store.sendDraft()
        let secondThreadId = try #require(store.activeThreadId)
        store.draftText = "Newer follow-up draft"

        // Now let the late first response arrive!
        firstReply.yield(.textDelta("Late stale response"))
        firstReply.yield(.completed(finishReason: "STOP"))
        firstReply.finish()
        await firstTask.value

        // Newer draft, thread, and messages MUST remain untouched!
        #expect(store.activeThreadId == secondThreadId)
        #expect(store.draftText == "Newer follow-up draft")
        #expect(store.messages.last?.text == "Second reply wins")
        #expect(store.activeBanner?.identity.threadId == secondThreadId)

        // Verify newly unavailable selected file at Send time pauses, restores draft, and does not send!
        _ = try await workspace.client.mcpCallToolJSON(
            name: "create_lesson",
            argumentsJSON: #"{"title":"Water Play","aims_markdown":"Pour and measure."}"#
        )
        let lesson = try #require(try await workspace.client.library().lessons.first)
        let pdfBytes = try makeA4PDF(marker: "ephemeral")
        let asset = try await workspace.client.saveGeneratedPdfAsset(
            SaveGeneratedPdfAssetInput(
                filename: "water-sheet.pdf",
                pdfBytes: pdfBytes,
                title: "Water Sheet",
                notesMarkdown: "",
                themeIds: [],
                tagNames: [],
                lessonId: lesson.id,
                groupId: nil
            )
        )

        #expect(await store.openContextualDraft(lessonId: lesson.id, slot: nil))
        store.toggleContextAssetSelection(asset.id)
        store.draftText = "Adapt this water sheet"
        #expect(store.unavailableSourceNotice == nil)

        // Delete the file on disk right before Send
        if let localPath = asset.localFilePath {
            try FileManager.default.removeItem(atPath: localPath)
        }
        let requestsBefore = transport.recordedRequests.count
        await store.sendDraft()

        // Must pause without sending, preserve typed draft, and explain what became unavailable!
        #expect(transport.recordedRequests.count == requestsBefore)
        #expect(store.draftText == "Adapt this water sheet")
        #expect(store.unavailableSourceNotice?.contains("Water Sheet") == true)
        #expect(store.turnState == .idle)
    }
}
