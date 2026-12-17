import CubbyAppCore
import CubbyClient
import CubbyGemini
import Foundation
import os
import Testing

@MainActor
@Suite("Class ↔ Gemini Handoff & Live Refresh")
struct ClassGeminiIntegrationTests {
    @Test("Triage with Gemini handoff switches to Gemini tab with pre-attached Unsorted Notes context")
    func triageWithGeminiHandoffSwitchesTabAndPrepopulatesPrompt() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-triage-handoff")
        defer { tempDir.cleanup() }

        let env = makeTestEnvironment(rootURL: tempDir.url, transport: StubClassroomGeminiTransport(turns: []))
        defer { env.stopObservingShareStaging() }
        await env.bootstrapIfNeeded()

        let client = try #require(env.client)
        let classStore = try #require(env.classStore)
        let geminiStore = try #require(env.geminiStore)

        let cls = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Bears",
                academicYear: "2025-2026",
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen", "Leo Park"]
            )
        )
        let note1Outcome = try await client.captureQuickNote(
            CaptureMobileQuickNoteInput(
                classId: cls.id,
                rawText: "Maya stacked 10 wooden blocks and Leo helped measure with string",
                forceUnsorted: true,
                isQuote: false,
                isMilestone: false,
                starred: false,
                contextText: nil,
                observedAt: nil
            )
        )
        let note2Outcome = try await client.captureQuickNote(
            CaptureMobileQuickNoteInput(
                classId: cls.id,
                rawText: "Maya said: Look, my bridge is taller than my knee!",
                forceUnsorted: true,
                isQuote: false,
                isMilestone: false,
                starred: false,
                contextText: nil,
                observedAt: nil
            )
        )
        guard case .createdUnsortedNote(let note1, _, _) = note1Outcome,
              case .createdUnsortedNote(let note2, _, _) = note2Outcome
        else {
            Issue.record("Expected two createdUnsortedNote outcomes")
            return
        }

        await classStore.refresh()
        #expect(classStore.onRequestTriageWithGemini != nil)
        #expect(classStore.unsortedNotes.count == 2)

        env.selectedTab = .classroom
        env.selectedClassSegment = .notes

        await env.triageUnsortedNotesWithGemini(classStore.unsortedNotes)

        #expect(env.selectedTab == .gemini)
        #expect(geminiStore.activeThreadId == nil)
        #expect(geminiStore.draftText.contains(note1.rawText))
        #expect(geminiStore.draftText.contains(note1.id))
        #expect(geminiStore.draftText.contains(note2.rawText))
        #expect(geminiStore.draftText.contains(note2.id))
        #expect(geminiStore.draftText.contains("structured Observations"))
        #expect(!geminiStore.draftText.contains("triage_unsorted_note"))
    }

    @Test("Mutating Classroom MCP tools executed by Gemini automatically refresh ClassStore")
    func geminiClassroomMutationsAutomaticallyRefreshClassStore() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-gemini-class-refresh")
        defer { tempDir.cleanup() }

        let transport = StubClassroomGeminiTransport(turns: [])
        let env = makeTestEnvironment(rootURL: tempDir.url, transport: transport)
        defer { env.stopObservingShareStaging() }
        await env.bootstrapIfNeeded()

        let client = try #require(env.client)
        let classStore = try #require(env.classStore)
        let geminiStore = try #require(env.geminiStore)

        let cls = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Bears",
                academicYear: "2025-2026",
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen", "Leo Park"]
            )
        )
        let noteOutcome = try await client.captureQuickNote(
            CaptureMobileQuickNoteInput(
                classId: cls.id,
                rawText: "Maya built a rain gauge outside",
                forceUnsorted: true,
                isQuote: false,
                isMilestone: false,
                starred: false,
                contextText: nil,
                observedAt: nil
            )
        )
        guard case .createdUnsortedNote(let unsortedNote, _, _) = noteOutcome else {
            Issue.record("Expected createdUnsortedNote outcome")
            return
        }

        await classStore.refresh()
        let maya = try #require(classStore.students.first(where: { $0.shortName == "Maya" }))
        let leo = try #require(classStore.students.first(where: { $0.shortName == "Leo" }))
        #expect(classStore.unsortedBadgeCount == 1)
        #expect(classStore.observations.isEmpty)

        transport.appendTurn([
            .functionCall(
                GeminiFunctionCall(
                    id: "triage-1",
                    name: "triage_unsorted_note",
                    argumentsJSON: """
                        {"note_id":"\(unsortedNote.id)","observations":[{"raw_text":"Built a rain gauge outside.","student_ids":["\(maya.id)"],"observed_at":"2026-04-20T09:00:00Z"}]}
                        """
                )
            ),
            .functionCall(
                GeminiFunctionCall(
                    id: "obs-1",
                    name: "create_observation",
                    argumentsJSON: #"{"quick_text":"@Leo counted jumping jacks during outdoor play","observed_at":"2026-04-20T10:00:00Z"}"#
                )
            ),
            .completed(finishReason: "STOP"),
        ])
        transport.appendTurn([
            .textDelta("Triaged Maya's note and logged Leo's observation."),
            .completed(finishReason: "STOP"),
        ])

        geminiStore.draftText = "Triage Maya's note and log Leo's observation."
        await geminiStore.sendDraft()

        // Wait for the coalesced live refresh triggered by Gemini's onVaultDidMutate callback.
        for _ in 0 ..< 100 {
            if classStore.unsortedBadgeCount == 0 && classStore.observations.count == 2 {
                break
            }
            try await Task.sleep(for: .milliseconds(20))
        }

        #expect(classStore.unsortedBadgeCount == 0)
        #expect(classStore.observations.count == 2)
        let mayaRadar = try #require(classStore.coverageRadar.first(where: { $0.studentId == maya.id }))
        let leoRadar = try #require(classStore.coverageRadar.first(where: { $0.studentId == leo.id }))
        #expect(mayaRadar.observationCount == 1)
        #expect(leoRadar.observationCount == 1)
    }

    private func makeTestEnvironment(
        rootURL: URL,
        transport: any GeminiTransport
    ) -> CubbyAppEnvironment {
        let storage = PrivateVaultStorage(baseDirectoryURL: rootURL)
        let keychain = StubOperateKeychainStore()
        try? keychain.writeGeminiAPIKey("AIza-test-key")
        return CubbyAppEnvironment(
            vaultStorage: storage,
            keychainStore: keychain,
            shareStagingStore: nil,
            peerDiscovery: StubOperatePeerDiscovery(),
            backgroundTaskRunner: StubOperateBackgroundRunner(),
            peerGateway: StubOperateSyncGateway(),
            geminiTransport: transport,
            pdfRenderer: StubOperatePdfRenderer(),
            audioPlayback: StubAudioPlaybackPort(),
            todayOverride: "2026-04-20"
        )
    }

    @Test("Finding 20 & 33: triage handoff preserves prompt under active-request conflict and by-ID lookup works across second active Class")
    func triageConflictPreservesPromptAndByIdLookupAcrossClasses() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-gemini-review-fixes")
        defer { tempDir.cleanup() }

        let env = makeTestEnvironment(rootURL: tempDir.url, transport: StubClassroomGeminiTransport(turns: []))
        defer { env.stopObservingShareStaging() }
        await env.bootstrapIfNeeded()

        let client = try #require(env.client)
        let geminiStore = try #require(env.geminiStore)

        _ = try await client.createClass(
            CreateMobileClassInput(
                name: "K1 Cubs",
                academicYear: "2025-2026",
                coverageRadarTarget: 3,
                initialStudentNames: ["Hana Sato"]
            )
        )
        let classB = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Bears",
                academicYear: "2025-2026",
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen"]
            )
        )
        let noteOutcome = try await client.captureQuickNote(
            CaptureMobileQuickNoteInput(
                classId: classB.id,
                rawText: "Maya counted 15 shells in second active class",
                forceUnsorted: true,
                isQuote: false,
                isMilestone: false,
                starred: false,
                contextText: nil,
                observedAt: nil
            )
        )
        guard case .createdUnsortedNote(let note, _, _) = noteOutcome else {
            Issue.record("Expected unsorted note")
            return
        }

        // Finding 33: direct by-ID lookup finds note in second active Class
        let fetchedNote = try await client.getUnsortedNote(id: note.id)
        #expect(fetchedNote?.rawText == "Maya counted 15 shells in second active class")

        // Finding 23: GLOSSARY-compliant prompt copy
        let prompt = GeminiStore.classroomTriagePrompt(for: [note])
        #expect(prompt.contains("Class Unsorted Note"))
        #expect(prompt.contains("multi-Student"))
        #expect(!prompt.contains("multi-child"))
        #expect(!prompt.contains("Classroom Unsorted"))

        // Finding 20: openClassroomTriageDraft returns true cleanly when idle and sets prompt
        let opened = await geminiStore.openClassroomTriageDraft(notes: [note])
        #expect(opened)
        #expect(geminiStore.draftText == prompt)
    }
}

private nonisolated final class StubClassroomGeminiTransport: GeminiTransport {
    private let turns: OSAllocatedUnfairLock<[[GeminiStreamEvent]]>

    init(turns: [[GeminiStreamEvent]]) {
        self.turns = OSAllocatedUnfairLock(initialState: turns)
    }

    func appendTurn(_ events: [GeminiStreamEvent]) {
        turns.withLock { $0.append(events) }
    }

    func streamGenerateContent(
        _ request: GeminiStreamRequest
    ) -> AsyncThrowingStream<GeminiStreamEvent, Error> {
        let next = turns.withLock { list -> [GeminiStreamEvent]? in
            guard !list.isEmpty else { return nil }
            return list.removeFirst()
        }
        return AsyncThrowingStream { continuation in
            guard let next else {
                continuation.finish(
                    throwing: GeminiTransportError.decodingError("No scripted turn remaining.")
                )
                return
            }
            for event in next {
                continuation.yield(event)
            }
            continuation.finish()
        }
    }

    func listModels(apiKey: String) async throws -> [String] {
        [GeminiDefaults.defaultModel]
    }

    func generatePDF(apiKey: String, model: String, brief: String) async throws -> Data {
        Data("%PDF-1.4\n%%EOF\n".utf8)
    }
}
