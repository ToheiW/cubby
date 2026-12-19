import CubbyClient
import CubbyGemini
import Foundation
import Testing

@Suite("Planning Insights, Reflections & Class Pulse (ADR-0021)")
struct PlanningInsightsAndPulseTests {
    @Test func `tool group mapping, labels, and core tool budget reflect ADR-0021`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-planning-tools")
        defer { workspace.cleanup() }

        let catalog = try await GeminiMCPHost.loadCatalog(client: workspace.client)

        let expectedLabels: [String: String] = [
            "list_lesson_reflections": "Read Lesson Reflections",
            "add_lesson_reflection": "Added Lesson Reflection",
            "update_lesson_reflection": "Updated Lesson Reflection",
            "delete_lesson_reflection": "Deleted Lesson Reflection",
            "get_planning_insights": "Checked Planning Insights",
            "update_class_teaching_pulse": "Updated Class Pulse",
        ]
        for (name, label) in expectedLabels {
            #expect(catalog.descriptor(for: name) != nil, "Missing MCP tool \(name)")
            #expect(GeminiMCPHost.humanLabel(for: name) == label)
        }

        // Group assignments per spec §5.2
        #expect(GeminiToolGroup.group(for: "add_lesson_reflection") == .vaultWrite)
        #expect(GeminiToolGroup.group(for: "update_lesson_reflection") == .vaultWrite)
        #expect(GeminiToolGroup.group(for: "delete_lesson_reflection") == .vaultWrite)
        #expect(GeminiToolGroup.group(for: "update_class_teaching_pulse") == .classroom)
        #expect(GeminiToolGroup.group(for: "get_planning_insights") == nil)
        #expect(GeminiToolGroup.group(for: "list_lesson_reflections") == nil)

        // Core tools with no optional groups enabled must stay <= 10 (including enable_tool_group & PDF tools)
        let coreDeclarations = catalog.geminiDeclarations(enabledGroups: [])
        let coreNames = Set(coreDeclarations.map(\.name))
        #expect(coreNames.count <= 10)
        #expect(coreNames.contains("get_planning_insights"))
        #expect(coreNames.contains("list_lesson_reflections"))
        #expect(!coreNames.contains("add_lesson_reflection"))
        #expect(!coreNames.contains("delete_lesson_reflection"))
        #expect(!coreNames.contains("update_class_teaching_pulse"))
    }

    @Test func `evaluateSafety gates delete_lesson_reflection and overwriting update_class_teaching_pulse`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-planning-safety")
        defer { workspace.cleanup() }

        let catalog = try await GeminiMCPHost.loadCatalog(client: workspace.client)

        let deleteCall = GeminiFunctionCall(
            id: "del-1",
            name: "delete_lesson_reflection",
            argumentsJSON: #"{"id":"ref-1"}"#
        )
        guard case .requiresConfirmation(let deleteDesc) = GeminiMCPHost.evaluateSafety(for: deleteCall, in: catalog) else {
            Issue.record("Expected delete_lesson_reflection to require confirmation")
            return
        }
        #expect(deleteDesc.name == "delete_lesson_reflection")
        #expect(GeminiMCPHost.confirmationTitle(for: "delete_lesson_reflection") == "Delete Lesson Reflection?")

        let overwriteCall = GeminiFunctionCall(
            id: "pulse-ow-1",
            name: "update_class_teaching_pulse",
            argumentsJSON: #"{"body_markdown":"- Short games","overwrite_teacher_edited":true}"#
        )
        guard case .requiresConfirmation(let owDesc) = GeminiMCPHost.evaluateSafety(for: overwriteCall, in: catalog) else {
            Issue.record("Expected update_class_teaching_pulse(overwrite_teacher_edited: true) to require confirmation")
            return
        }
        #expect(owDesc.name == "update_class_teaching_pulse")
        #expect(GeminiMCPHost.confirmationTitle(for: "update_class_teaching_pulse") == "Replace Edited Class Pulse?")

        for args in [
            #"{"body_markdown":"- Short games"}"#,
            #"{"body_markdown":"- Short games","overwrite_teacher_edited":false}"#,
        ] {
            let safeCall = GeminiFunctionCall(
                id: "pulse-safe",
                name: "update_class_teaching_pulse",
                argumentsJSON: args
            )
            guard case .autoExecute = GeminiMCPHost.evaluateSafety(for: safeCall, in: catalog) else {
                Issue.record("Expected autoExecute for update_class_teaching_pulse args=\(args)")
                return
            }
        }
    }

    @Test @MainActor func `delete_lesson_reflection and teacher-edited pulse overwrite pause for native confirmation`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-planning-confirm")
        defer { workspace.cleanup() }

        let cls = try await workspace.client.createClass(
            CreateMobileClassInput(
                name: "K2 Bears",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: []
            )
        )
        _ = try await workspace.client.mcpCallToolJSON(
            name: "create_lesson",
            argumentsJSON: #"{"title":"Leaf Sorting","aims_markdown":"Sort leaves by size and shape."}"#
        )
        let lesson = try #require(try await workspace.client.library().lessons.first)
        let reflection = try await workspace.client.createLessonReflection(
            CreateMobileLessonReflectionInput(
                lessonId: lesson.id,
                classId: cls.id,
                taughtOn: "2026-04-10",
                signals: [.workedWell],
                notes: "Loved magnifying glasses"
            )
        )
        _ = try await workspace.client.upsertClassPulse(
            UpsertMobileClassPulseInput(
                classId: cls.id,
                bodyMarkdown: "- Original teacher pulse",
                currentThemeId: nil,
                clearCurrentTheme: false,
                themeFocusNote: nil,
                clearThemeFocusNote: false,
                source: .teacher,
                overwriteTeacherEdited: true
            )
        )

        // 1. Delete reflection: pause -> Cancel keeps row
        let cancelTransport = ScriptedGeminiTransport(turns: [
            .events([
                .functionCall(GeminiFunctionCall(
                    id: "del-call",
                    name: "delete_lesson_reflection",
                    argumentsJSON: "{\"id\":\"\(reflection.id)\",\"lesson_id\":\"\(lesson.id)\"}"
                )),
                .completed(finishReason: "STOP"),
            ]),
        ])
        let store = GeminiStore(
            client: workspace.client,
            transport: cancelTransport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "test-key"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase
        )
        await store.load()
        store.draftText = "Delete that reflection"
        await store.sendDraft()

        guard case .awaitingConfirmation(let pendingDel) = store.turnState else {
            Issue.record("Expected awaitingConfirmation for delete_lesson_reflection")
            return
        }
        #expect(pendingDel.toolName == "delete_lesson_reflection")
        #expect(pendingDel.affectedItems.first?.contains("magnifying glasses") == true)
        await store.cancelPendingToolCall()
        let stillThere = try await workspace.client.lessonReflections(lessonId: lesson.id)
        #expect(stillThere.count == 1)

        // 2. Overwrite teacher-edited Class Pulse: Cancel keeps original -> Confirm replaces
        let pulseCancelTransport = ScriptedGeminiTransport(turns: [
            .events([
                .functionCall(GeminiFunctionCall(
                    id: "pulse-ow",
                    name: "update_class_teaching_pulse",
                    argumentsJSON: "{\"class_id\":\"\(cls.id)\",\"body_markdown\":\"- Refreshed pulse\",\"overwrite_teacher_edited\":true}"
                )),
                .completed(finishReason: "STOP"),
            ]),
            .events([.textDelta("Updated the Class Pulse."), .completed(finishReason: "STOP")]),
        ])
        let pulseStore = GeminiStore(
            client: workspace.client,
            transport: pulseCancelTransport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "test-key"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase
        )
        await pulseStore.load()
        pulseStore.startNewThread()
        pulseStore.draftText = "Update class pulse overwrite"
        await pulseStore.sendDraft()
        guard case .awaitingConfirmation(let pendingPulse) = pulseStore.turnState else {
            Issue.record("Expected awaitingConfirmation for update_class_teaching_pulse overwrite")
            return
        }
        #expect(pendingPulse.toolName == "update_class_teaching_pulse")
        #expect(pendingPulse.warningDetail?.contains("manually edited") == true)
        await pulseStore.cancelPendingToolCall()
        let kept = try await workspace.client.classPulse(classId: cls.id)
        #expect(kept?.bodyMarkdown == "- Original teacher pulse")
        #expect(kept?.teacherEdited == true)
        #expect(pulseStore.messages.last?.text == "Cancelled: Replace Edited Class Pulse? Your manually edited Class Pulse was kept unchanged.")

        // Confirm flow
        let confirmTransport = ScriptedGeminiTransport(turns: [
            .events([
                .functionCall(GeminiFunctionCall(
                    id: "pulse-ow-confirm",
                    name: "update_class_teaching_pulse",
                    argumentsJSON: "{\"class_id\":\"\(cls.id)\",\"body_markdown\":\"- Refreshed pulse\",\"overwrite_teacher_edited\":true}"
                )),
                .completed(finishReason: "STOP"),
            ]),
            .events([.textDelta("Done!"), .completed(finishReason: "STOP")]),
        ])
        let confirmStore = GeminiStore(
            client: workspace.client,
            transport: confirmTransport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "test-key"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase
        )
        await confirmStore.load()
        confirmStore.startNewThread()
        confirmStore.draftText = "Update class pulse overwrite"
        await confirmStore.sendDraft()
        guard case .awaitingConfirmation = confirmStore.turnState else {
            Issue.record("Expected awaitingConfirmation before confirm")
            return
        }
        await confirmStore.confirmPendingToolCall()
        let replaced = try await workspace.client.classPulse(classId: cls.id)
        #expect(replaced?.bodyMarkdown == "- Refreshed pulse")
        #expect(replaced?.teacherEdited == false)
    }

    @Test @MainActor func `PlanningContext bundles latest 2 Lesson Reflections and Class Pulse pill defaults ON and toggles OFF`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-planning-context-pulse")
        defer { workspace.cleanup() }

        let cls = try await workspace.client.createClass(
            CreateMobileClassInput(
                name: "K2 Bears",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: []
            )
        )
        _ = try await workspace.client.mcpCallToolJSON(
            name: "create_theme",
            argumentsJSON: #"{"name":"Insects & Gardens","color":"emerald"}"#
        )
        let theme = try #require(try await workspace.client.library().themes.first(where: { $0.name == "Insects & Gardens" }))
        _ = try await workspace.client.upsertClassPulse(
            UpsertMobileClassPulseInput(
                classId: cls.id,
                bodyMarkdown: "- Short 10-minute circle hooks\n- High interest in bugs",
                currentThemeId: theme.id,
                clearCurrentTheme: false,
                themeFocusNote: "Week 3 of 8",
                clearThemeFocusNote: false,
                source: .teacher,
                overwriteTeacherEdited: true
            )
        )
        _ = try await workspace.client.mcpCallToolJSON(
            name: "create_lesson",
            argumentsJSON: """
                {"title":"Butterfly Hunt","aims_markdown":"Spot colors in the garden.","theme_ids":["\(theme.id)"]}
                """
        )
        let lesson = try #require(try await workspace.client.library().lessons.first(where: { $0.title == "Butterfly Hunt" }))
        _ = try await workspace.client.createLessonReflection(
            CreateMobileLessonReflectionInput(
                lessonId: lesson.id,
                classId: cls.id,
                taughtOn: "2026-01-01",
                signals: [.tooLong],
                notes: "Oldest reflection"
            )
        )
        _ = try await workspace.client.createLessonReflection(
            CreateMobileLessonReflectionInput(
                lessonId: lesson.id,
                classId: cls.id,
                taughtOn: "2026-04-01",
                signals: [.workedWell],
                notes: "Second newest"
            )
        )
        _ = try await workspace.client.createLessonReflection(
            CreateMobileLessonReflectionInput(
                lessonId: lesson.id,
                classId: cls.id,
                taughtOn: "2026-04-12",
                signals: [.needsTweak],
                notes: "Most recent"
            )
        )

        let assembly = await PlanningContextAssembler.assemble(
            client: workspace.client,
            vaultId: "v1",
            lessonId: lesson.id,
            slotOrigin: nil,
            selectedAssetIds: [],
            previousFingerprint: nil,
            activeClassId: cls.id
        )
        let snapshot = try #require(assembly.snapshot)
        #expect(snapshot.lessonTotalReflectionCount == 3)
        #expect(snapshot.lessonRecentReflections.count == 2)
        #expect(snapshot.lessonRecentReflections.map(\.notes) == ["Most recent", "Second newest"])
        let formattedLesson = snapshot.formattedPromptContext()
        #expect(formattedLesson.contains("[Recent Lesson Reflections — Soft Hints (showing latest 2 of 3)]"))
        #expect(formattedLesson.contains("Most recent"))
        #expect(!formattedLesson.contains("Oldest reflection"))
        #expect(formattedLesson.contains("K2 Bears (current)"))

        // General new chat: Class Pulse defaults ON, attaches soft-hint framing when ON, omits when OFF
        let transport = ScriptedGeminiTransport(turns: [
            .events([.textDelta("Reply 1"), .completed(finishReason: "STOP")]),
            .events([.textDelta("Reply 2"), .completed(finishReason: "STOP")]),
        ])
        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "test-key"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase
        )
        await store.load()
        #expect(store.availableClassPulse != nil)
        #expect(store.includeClassPulse == true)
        #expect(store.availableClassPulse?.activeThemeName == "Insects & Gardens")

        store.draftText = "Suggest a warm-up game"
        await store.sendDraft()
        let firstSent = transport.recordedRequests[0].contents.flatMap(\.parts).compactMap { part -> String? in
            if case .text(let t) = part { return t }
            return nil
        }.joined(separator: "\n")
        #expect(firstSent.contains("[Class Pulse — Soft Planning Hints]"))
        #expect(firstSent.contains("Insects & Gardens"))
        #expect(firstSent.contains("Week 3 of 8"))
        #expect(firstSent.contains("Short 10-minute circle hooks"))
        #expect(store.messages.first?.sentClassPulse != nil)

        // Start a new general chat and toggle Class Pulse OFF
        await store.openGeneralDraft()
        #expect(store.includeClassPulse == true)
        store.toggleIncludeClassPulse()
        #expect(store.includeClassPulse == false)
        store.draftText = "Help me draft a staff email"
        await store.sendDraft()
        let secondSent = transport.recordedRequests[1].contents.flatMap(\.parts).compactMap { part -> String? in
            if case .text(let t) = part { return t }
            return nil
        }.joined(separator: "\n")
        #expect(!secondSent.contains("[Class Pulse — Soft Planning Hints]"))
        #expect(store.messages.first?.sentClassPulse == nil)
    }

    @Test func `legacy persisted JSON decodes cleanly without new reflection or Class Pulse fields`() throws {
        let oldDraftJSON = """
        {"scope":{"general":{}},"text":"Hi","audienceRawValue":"auto","selectedAssetIds":[],"isContextRemoved":false,"updatedAt":0}
        """
        let draft = try JSONDecoder().decode(PlanningDraftState.self, from: Data(oldDraftJSON.utf8))
        #expect(draft.includeClassPulse == true)

        let oldSnapshotJSON = """
        {"vaultId":"v","lessonId":"l","lessonTitle":"T","aimsMarkdown":"","themeIds":[],"themeNames":[],"lessonTags":[],"requiredProps":[],"standaloneAssets":[],"assetGroups":[],"selectedAssetIds":[],"capturedAt":0}
        """
        let snapshot = try JSONDecoder().decode(PlanningContextSnapshot.self, from: Data(oldSnapshotJSON.utf8))
        #expect(snapshot.lessonRecentReflections.isEmpty)
        #expect(snapshot.lessonTotalReflectionCount == 0)

        let oldMessageJSON = """
        {"id":"m1","threadId":"t1","role":"user","text":"Hello","createdAt":0}
        """
        let message = try JSONDecoder().decode(GeminiChatMessage.self, from: Data(oldMessageJSON.utf8))
        #expect(message.sentClassPulse == nil)
    }
}
