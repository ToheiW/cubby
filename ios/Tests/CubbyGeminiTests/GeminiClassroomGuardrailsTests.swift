import CubbyClient
import CubbyGemini
import Foundation
import SQLite3
import Testing

@Suite("Embedded Gemini Classroom Guardrails & Activity Pills")
struct GeminiClassroomGuardrailsTests {
    @Test func `catalog exposes all Phase 2 Classroom tools with updated instructions and concise human labels`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-classroom-catalog")
        defer { workspace.cleanup() }

        let catalog = try await GeminiMCPHost.loadCatalog(client: workspace.client)
        let instructions = GeminiMCPHost.augmentedSystemInstruction(from: workspace.client)

        let expectedLabels: [String: String] = [
            "get_classroom_roster": "Read Class Roster",
            "get_coverage_radar": "Checked Coverage Radar",
            "list_observations": "Read Observations",
            "list_unsorted_notes": "Checked Unsorted Notes",
            "list_monthly_reports": "Read Monthly Reports",
            "get_monthly_report": "Read Monthly Report",
            "list_photo_activities": "Checked Photo Activities",
            "get_semester_photo_report_summary": "Checked Photo Report Coverage",
            "create_observation": "Created Observation",
            "update_observation": "Updated Observation",
            "capture_unsorted_note": "Captured Unsorted Note",
            "triage_unsorted_note": "Triaged Unsorted Note",
            "upsert_collation_group": "Updated Collation Group",
            "save_monthly_report_draft": "Saved Report Draft",
            "delete_observation": "Deleted Observation",
            "dismiss_unsorted_note": "Dismissed Unsorted Note",
        ]

        for (toolName, expectedLabel) in expectedLabels {
            #expect(
                catalog.descriptor(for: toolName) != nil,
                "Expected embedded mobile catalog to expose Classroom tool '\(toolName)'"
            )
            #expect(GeminiMCPHost.humanLabel(for: toolName) == expectedLabel)
        }

        // Destructive Class/Student/Report deletions and Photo Coverage writes/deletes must never be exposed.
        for forbidden in [
            "delete_class",
            "delete_student",
            "delete_learning_domain",
            "delete_report_section",
            "delete_monthly_report",
            "create_photo_activity",
            "delete_photo_activity",
            "import_classroom_photo",
            "upsert_photo_tag",
            "forget_student_face_data",
        ] {
            #expect(catalog.descriptor(for: forbidden) == nil)
        }

        // System instructions must include Classroom FieldNotes guidance and guardrails.
        #expect(instructions.contains("get_classroom_roster"))
        #expect(instructions.contains("triage_unsorted_note"))
        #expect(instructions.contains("save_monthly_report_draft"))
        #expect(instructions.contains("delete_observation"))
        #expect(instructions.contains("dismiss_unsorted_note"))
    }

    @Test func `evaluateSafety gates destructive Classroom actions and overwrite_teacher_edited while auto-executing constructive tools`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-classroom-safety")
        defer { workspace.cleanup() }

        let catalog = try await GeminiMCPHost.loadCatalog(client: workspace.client)

        // 1. Destructive Classroom tools must require confirmation.
        for destructiveTool in ["delete_observation", "dismiss_unsorted_note"] {
            let call = GeminiFunctionCall(
                id: "call-\(destructiveTool)",
                name: destructiveTool,
                argumentsJSON: #"{"id":"target-1"}"#
            )
            let decision = GeminiMCPHost.evaluateSafety(for: call, in: catalog)
            guard case .requiresConfirmation(let descriptor) = decision else {
                Issue.record("Expected requiresConfirmation for \(destructiveTool), got \(decision)")
                continue
            }
            #expect(descriptor.name == destructiveTool)
        }

        // 2. save_monthly_report_draft with overwrite_teacher_edited == true MUST require confirmation.
        let overwriteCall = GeminiFunctionCall(
            id: "call-overwrite-true",
            name: "save_monthly_report_draft",
            argumentsJSON: #"{"id":"rep-1","draft_text":"New draft","overwrite_teacher_edited":true}"#
        )
        let overwriteDecision = GeminiMCPHost.evaluateSafety(for: overwriteCall, in: catalog)
        guard case .requiresConfirmation(let overwriteDescriptor) = overwriteDecision else {
            Issue.record("Expected requiresConfirmation for overwrite_teacher_edited=true, got \(overwriteDecision)")
            return
        }
        #expect(overwriteDescriptor.name == "save_monthly_report_draft")

        // 3. save_monthly_report_draft with overwrite_teacher_edited == false or omitted auto-executes.
        for args in [
            #"{"id":"rep-1","draft_text":"Initial draft"}"#,
            #"{"id":"rep-1","draft_text":"Initial draft","overwrite_teacher_edited":false}"#,
        ] {
            let safeCall = GeminiFunctionCall(
                id: "call-safe-draft",
                name: "save_monthly_report_draft",
                argumentsJSON: args
            )
            let decision = GeminiMCPHost.evaluateSafety(for: safeCall, in: catalog)
            guard case .autoExecute(let descriptor) = decision else {
                Issue.record("Expected autoExecute for non-overwriting save_monthly_report_draft, got \(decision)")
                continue
            }
            #expect(descriptor.name == "save_monthly_report_draft")
        }

        // 4. All non-destructive Classroom reads and constructive writes auto-execute.
        let autoTools = [
            "get_classroom_roster",
            "get_coverage_radar",
            "list_observations",
            "list_unsorted_notes",
            "list_monthly_reports",
            "get_monthly_report",
            "list_photo_activities",
            "get_semester_photo_report_summary",
            "create_observation",
            "update_observation",
            "capture_unsorted_note",
            "triage_unsorted_note",
            "upsert_collation_group",
        ]
        for tool in autoTools {
            let call = GeminiFunctionCall(id: "call-\(tool)", name: tool, argumentsJSON: "{}")
            let decision = GeminiMCPHost.evaluateSafety(for: call, in: catalog)
            guard case .autoExecute(let descriptor) = decision else {
                Issue.record("Expected autoExecute for \(tool), got \(decision)")
                continue
            }
            #expect(descriptor.name == tool)
        }

        // 5. Excluded/unknown tools fail closed.
        let unknownCall = GeminiFunctionCall(
            id: "call-unknown",
            name: "delete_student",
            argumentsJSON: #"{"id":"stu-1"}"#
        )
        #expect(GeminiMCPHost.evaluateSafety(for: unknownCall, in: catalog) == .unknownTool("delete_student"))
    }

    @Test func `delete_observation pauses with student name and excerpt, stays intact on Cancel, and deletes on Confirm`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-del-obs")
        defer { workspace.cleanup() }

        let cls = try await workspace.client.createClass(
            CreateMobileClassInput(
                name: "K2 Bears",
                academicYear: nil,
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen"]
            )
        )
        let notesView = try await workspace.client.classNotes(classId: cls.id)
        let maya = try #require(notesView.students.first(where: { $0.shortName == "Maya" }))
        let obs = try await workspace.client.createObservation(
            CreateMobileObservationInput(
                classId: cls.id,
                rawText: "Built a suspension bridge using wooden arches and shared blocks with friends.",
                studentIds: [maya.id],
                domainIds: [],
                isQuote: false,
                isMilestone: true,
                starred: false,
                contextText: "Block corner",
                observedAt: "2026-04-20T09:30:00Z"
            )
        )

        let transport = ScriptedGeminiTransport(turns: [
            .events([
                .functionCall(
                    GeminiFunctionCall(
                        id: "del-obs-1",
                        name: "delete_observation",
                        argumentsJSON: #"{"id":"\#(obs.id)"}"#
                    )
                ),
                .completed(finishReason: "STOP"),
            ]),
            .events([
                .functionCall(
                    GeminiFunctionCall(
                        id: "del-obs-2",
                        name: "delete_observation",
                        argumentsJSON: #"{"id":"\#(obs.id)"}"#
                    )
                ),
                .completed(finishReason: "STOP"),
            ]),
            .events([
                .textDelta("Deleted that observation for Maya."),
                .completed(finishReason: "STOP"),
            ]),
        ])

        var mutationCount = 0
        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "AIza-test-key"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase,
            onVaultDidMutate: { mutationCount += 1 }
        )
        await store.load()

        // 1. Trigger delete_observation -> pauses with student name + excerpt
        store.draftText = "Delete Maya's bridge observation."
        await store.sendDraft()

        guard case .awaitingConfirmation(let pending) = store.turnState else {
            Issue.record("Expected awaitingConfirmation for delete_observation, got \(store.turnState)")
            return
        }
        #expect(pending.toolName == "delete_observation")
        #expect(pending.actionTitle == "Delete Observation?")
        #expect(pending.affectedItems.contains(where: { $0.contains("Maya") && $0.contains("suspension bridge") }))
        #expect(pending.warningDetail?.contains("Observation") == true)
        #expect(mutationCount == 0)

        // 2. Cancel -> observation remains intact
        await store.cancelPendingToolCall()
        #expect(store.turnState == .idle)
        #expect(mutationCount == 0)
        let afterCancel = try await workspace.client.classNotes(classId: cls.id)
        #expect(afterCancel.observations.contains(where: { $0.id == obs.id }))

        // 3. Confirm -> observation is deleted and onVaultDidMutate fires
        store.draftText = "Yes, delete it."
        await store.sendDraft()
        await store.confirmPendingToolCall()
        #expect(store.turnState == .idle)
        #expect(mutationCount == 1)
        let afterConfirm = try await workspace.client.classNotes(classId: cls.id)
        #expect(!afterConfirm.observations.contains(where: { $0.id == obs.id }))
    }

    @Test func `dismiss_unsorted_note pauses with note excerpt, stays intact on Cancel, and dismisses on Confirm`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-dismiss-unsorted")
        defer { workspace.cleanup() }

        let cls = try await workspace.client.createClass(
            CreateMobileClassInput(
                name: "K2 Bears",
                academicYear: nil,
                coverageRadarTarget: 3,
                initialStudentNames: ["Leo Park"]
            )
        )
        let outcome = try await workspace.client.captureQuickNote(
            CaptureMobileQuickNoteInput(
                classId: cls.id,
                rawText: "Reminder to refill paint jars after outdoor play",
                forceUnsorted: true,
                isQuote: false,
                isMilestone: false,
                starred: false,
                contextText: nil,
                observedAt: nil
            )
        )
        guard case .createdUnsortedNote(let note, _, _) = outcome else {
            Issue.record("Expected createdUnsortedNote outcome")
            return
        }

        let transport = ScriptedGeminiTransport(turns: [
            .events([
                .functionCall(
                    GeminiFunctionCall(
                        id: "dismiss-1",
                        name: "dismiss_unsorted_note",
                        argumentsJSON: #"{"id":"\#(note.id)"}"#
                    )
                ),
                .completed(finishReason: "STOP"),
            ]),
            .events([
                .functionCall(
                    GeminiFunctionCall(
                        id: "dismiss-2",
                        name: "dismiss_unsorted_note",
                        argumentsJSON: #"{"id":"\#(note.id)"}"#
                    )
                ),
                .completed(finishReason: "STOP"),
            ]),
            .events([
                .textDelta("Dismissed that scratch note."),
                .completed(finishReason: "STOP"),
            ]),
        ])

        var mutationCount = 0
        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "AIza-test-key"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase,
            onVaultDidMutate: { mutationCount += 1 }
        )
        await store.load()

        store.draftText = "Dismiss the paint jar scratch note."
        await store.sendDraft()

        guard case .awaitingConfirmation(let pending) = store.turnState else {
            Issue.record("Expected awaitingConfirmation for dismiss_unsorted_note, got \(store.turnState)")
            return
        }
        #expect(pending.toolName == "dismiss_unsorted_note")
        #expect(pending.actionTitle == "Dismiss Unsorted Note?")
        #expect(pending.affectedItems.contains(where: { $0.contains("refill paint jars") }))
        #expect(pending.warningDetail?.contains("Unsorted Note") == true)
        #expect(mutationCount == 0)

        await store.cancelPendingToolCall()
        #expect(store.turnState == .idle)
        let afterCancel = try await workspace.client.classNotes(classId: cls.id)
        #expect(afterCancel.unsortedNotes.contains(where: { $0.id == note.id }))

        store.draftText = "Yes, dismiss it."
        await store.sendDraft()
        await store.confirmPendingToolCall()
        #expect(store.turnState == .idle)
        #expect(mutationCount == 1)
        let afterConfirm = try await workspace.client.classNotes(classId: cls.id)
        #expect(!afterConfirm.unsortedNotes.contains(where: { $0.id == note.id }))
    }

    @Test func `save_monthly_report_draft with overwrite_teacher_edited true pauses with clear overwrite warning, preserves on Cancel, replaces on Confirm`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-overwrite-report")
        defer { workspace.cleanup() }

        let cls = try await workspace.client.createClass(
            CreateMobileClassInput(
                name: "K2 Bears",
                academicYear: nil,
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen"]
            )
        )
        let notesView = try await workspace.client.classNotes(classId: cls.id)
        let maya = try #require(notesView.students.first(where: { $0.shortName == "Maya" }))

        let reportId = "rep-maya-april"
        try seedMonthlyReport(
            vaultURL: workspace.client.vaultURL,
            id: reportId,
            classId: cls.id,
            studentId: maya.id,
            periodStart: "2026-04-01",
            periodEnd: "2026-04-30",
            periodLabel: "April 2026",
            status: "draft",
            draftText: "### Overview\nTeacher's carefully edited April narrative.",
            teacherEdited: true
        )
        try await workspace.client.reloadVault()

        let replacementDraft = "### Overview\nGemini replacement April narrative."
        let callArgs = """
            {"id":"\(reportId)","draft_text":"### Overview\\nGemini replacement April narrative.","overwrite_teacher_edited":true}
            """

        let transport = ScriptedGeminiTransport(turns: [
            .events([
                .functionCall(
                    GeminiFunctionCall(
                        id: "overwrite-1",
                        name: "save_monthly_report_draft",
                        argumentsJSON: callArgs
                    )
                ),
                .completed(finishReason: "STOP"),
            ]),
            .events([
                .functionCall(
                    GeminiFunctionCall(
                        id: "overwrite-2",
                        name: "save_monthly_report_draft",
                        argumentsJSON: callArgs
                    )
                ),
                .completed(finishReason: "STOP"),
            ]),
            .events([
                .textDelta("Replaced Maya's April 2026 report draft."),
                .completed(finishReason: "STOP"),
            ]),
        ])

        var mutationCount = 0
        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "AIza-test-key"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase,
            onVaultDidMutate: { mutationCount += 1 }
        )
        await store.load()

        store.draftText = "Replace Maya's April report draft."
        await store.sendDraft()

        guard case .awaitingConfirmation(let pending) = store.turnState else {
            Issue.record("Expected awaitingConfirmation for overwrite_teacher_edited=true, got \(store.turnState)")
            return
        }
        #expect(pending.toolName == "save_monthly_report_draft")
        #expect(pending.actionTitle == "Replace Edited Report Draft?")
        #expect(pending.affectedItems.contains(where: { $0.contains("Maya") && $0.contains("April 2026") }))
        #expect(pending.warningDetail?.lowercased().contains("manually edited") == true)
        #expect(mutationCount == 0)

        // Cancel -> teacher's edited draft remains untouched
        await store.cancelPendingToolCall()
        #expect(store.turnState == .idle)
        #expect(mutationCount == 0)
        let timelineAfterCancel = try await workspace.client.studentTimeline(studentId: maya.id)
        let reportAfterCancel = try #require(timelineAfterCancel.monthlyReports.first(where: { $0.id == reportId }))
        #expect(reportAfterCancel.draftText.contains("Teacher's carefully edited April narrative"))
        #expect(reportAfterCancel.teacherEdited)

        // Confirm -> draft is replaced and onVaultDidMutate fires
        store.draftText = "Yes, replace it."
        await store.sendDraft()
        await store.confirmPendingToolCall()
        #expect(store.turnState == .idle)
        #expect(mutationCount == 1)
        let timelineAfterConfirm = try await workspace.client.studentTimeline(studentId: maya.id)
        let reportAfterConfirm = try #require(timelineAfterConfirm.monthlyReports.first(where: { $0.id == reportId }))
        #expect(reportAfterConfirm.draftText == replacementDraft)
        #expect(!reportAfterConfirm.teacherEdited)
    }

    @Test func `constructive Classroom tools auto-execute with live activity pills and trigger vault mutation callback`() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "cubby-constructive-class")
        defer { workspace.cleanup() }

        let cls = try await workspace.client.createClass(
            CreateMobileClassInput(
                name: "K2 Bears",
                academicYear: nil,
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen", "Leo Park"]
            )
        )
        let notesView = try await workspace.client.classNotes(classId: cls.id)
        let maya = try #require(notesView.students.first(where: { $0.shortName == "Maya" }))
        let unsortedOutcome = try await workspace.client.captureQuickNote(
            CaptureMobileQuickNoteInput(
                classId: cls.id,
                rawText: "Maya counted 15 shells at the sensory table",
                forceUnsorted: true,
                isQuote: false,
                isMilestone: false,
                starred: false,
                contextText: nil,
                observedAt: nil
            )
        )
        guard case .createdUnsortedNote(let unsorted, _, _) = unsortedOutcome else {
            Issue.record("Expected createdUnsortedNote outcome")
            return
        }
        let reportId = "rep-maya-may"
        try seedMonthlyReport(
            vaultURL: workspace.client.vaultURL,
            id: reportId,
            classId: cls.id,
            studentId: maya.id,
            periodStart: "2026-05-01",
            periodEnd: "2026-05-31",
            periodLabel: "May 2026",
            status: "todo",
            draftText: "",
            teacherEdited: false
        )
        try await workspace.client.reloadVault()

        let transport = ScriptedGeminiTransport(turns: [
            .events([
                .functionCall(
                    GeminiFunctionCall(
                        id: "c-radar",
                        name: "get_coverage_radar",
                        argumentsJSON: "{}"
                    )
                ),
                .functionCall(
                    GeminiFunctionCall(
                        id: "c-obs",
                        name: "create_observation",
                        argumentsJSON: #"{"quick_text":"@Leo shared markers during art"}"#
                    )
                ),
                .functionCall(
                    GeminiFunctionCall(
                        id: "c-triage",
                        name: "triage_unsorted_note",
                        argumentsJSON: """
                            {"note_id":"\(unsorted.id)","observations":[{"raw_text":"Counted 15 shells at the sensory table.","student_ids":["\(maya.id)"]}]}
                            """
                    )
                ),
                .functionCall(
                    GeminiFunctionCall(
                        id: "c-draft",
                        name: "save_monthly_report_draft",
                        argumentsJSON: """
                            {"id":"\(reportId)","draft_text":"### Overview\\nMaya showed strong numeracy growth."}
                            """
                    )
                ),
                .completed(finishReason: "STOP"),
            ]),
            .events([
                .textDelta("All set—checked the radar, logged Leo's observation, triaged Maya's note, and saved her May draft."),
                .completed(finishReason: "STOP"),
            ]),
        ])

        var mutationCount = 0
        let store = GeminiStore(
            client: workspace.client,
            transport: transport,
            keychain: InMemoryGeminiKeychainStore(initialAPIKey: "AIza-test-key"),
            pdfRenderer: StubA4PdfRenderer(),
            chatDatabase: workspace.chatDatabase,
            onVaultDidMutate: { mutationCount += 1 }
        )
        await store.load()

        store.draftText = "Check coverage, log Leo's note, triage Maya's unsorted note, and draft Maya's May report."
        await store.sendDraft()

        #expect(store.turnState == .idle)
        // 3 mutating tools (create_observation, triage_unsorted_note, save_monthly_report_draft); get_coverage_radar is read-only.
        #expect(mutationCount == 3)

        let reply = try #require(store.messages.last(where: { $0.role == .model }))
        #expect(reply.toolActivities.map(\.displayLabel) == [
            "Checked Coverage Radar",
            "Created Observation",
            "Triaged Unsorted Note",
            "Saved Report Draft",
        ])
        #expect(reply.toolActivities.allSatisfy { $0.succeeded })

        // Verify real Vault mutations persisted.
        let updatedNotes = try await workspace.client.classNotes(classId: cls.id)
        #expect(updatedNotes.unsortedNotes.isEmpty)
        #expect(updatedNotes.observations.count == 2)
    }
}

private func seedMonthlyReport(
    vaultURL: URL,
    id: String,
    classId: String,
    studentId: String,
    periodStart: String,
    periodEnd: String,
    periodLabel: String,
    status: String,
    draftText: String,
    teacherEdited: Bool
) throws {
    let dbPath = vaultURL.appendingPathComponent("vault.db").path
    var db: OpaquePointer?
    guard sqlite3_open(dbPath, &db) == SQLITE_OK, let db else {
        throw NSError(domain: "GeminiClassroomGuardrailsTests", code: 1)
    }
    defer { sqlite3_close(db) }
    let escapedDraft = draftText.replacingOccurrences(of: "'", with: "''")
    let escapedLabel = periodLabel.replacingOccurrences(of: "'", with: "''")
    let now = "2026-04-20T12:00:00Z"
    let editedFlag = teacherEdited ? 1 : 0
    let sql = """
    INSERT INTO monthly_reports (
        id, class_id, student_id, period_start, period_end, period_label,
        status, draft_text, teacher_edited, created_at, updated_at
    ) VALUES (
        '\(id)', '\(classId)', '\(studentId)', '\(periodStart)', '\(periodEnd)', '\(escapedLabel)',
        '\(status)', '\(escapedDraft)', \(editedFlag), '\(now)', '\(now)'
    );
    """
    var errMsg: UnsafeMutablePointer<CChar>?
    let rc = sqlite3_exec(db, sql, nil, nil, &errMsg)
    if rc != SQLITE_OK {
        let message = errMsg.map { String(cString: $0) } ?? "SQLite error \(rc)"
        sqlite3_free(errMsg)
        throw NSError(domain: "GeminiClassroomGuardrailsTests", code: Int(rc), userInfo: [NSLocalizedDescriptionKey: message])
    }
}
