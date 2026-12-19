import CubbyAppCore
import CubbyClient
import CubbyGemini
import Foundation
import Testing

@MainActor
@Suite("Lesson Reflections & Class Pulse (CubbyAppCore)")
struct ReflectionsAndClassPulseTests {
    @Test("LessonDetailStore CRUD persists reflections with prefilled active Class ID and supports unlinking")
    func lessonReflectionCrudAndUnlink() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-lesson-reflections")
        defer { tempDir.cleanup() }

        let env = makeTestEnvironment(rootURL: tempDir.url)
        defer { env.stopObservingShareStaging() }
        await env.bootstrapIfNeeded()

        let client = try #require(env.client)
        let cls = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Bears",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: []
            )
        )
        _ = try await client.mcpCallToolJSON(
            name: "create_lesson",
            argumentsJSON: #"{"title":"Sound Walk","aims_markdown":"Listen for outdoor sounds."}"#
        )
        let lesson = try #require(try await client.library().lessons.first(where: { $0.title == "Sound Walk" }))

        var mutations = 0
        let detailStore = LessonDetailStore(
            lessonId: lesson.id,
            activeClassId: cls.id,
            client: client,
            onVaultDidMutate: { mutations += 1 }
        )
        await detailStore.load()
        #expect(detailStore.reflections.isEmpty)

        let created = try await detailStore.createReflection(
            classId: cls.id,
            taughtOn: "2026-04-12",
            signals: [.workedWell, .tooLong],
            notes: "Trim closing circle by 5 minutes"
        )
        #expect(created.classId == cls.id)
        #expect(created.className == "K2 Bears")
        #expect(detailStore.reflections.count == 1)
        #expect(detailStore.detail?.summary.reflectionCount == 1)
        #expect(mutations == 1)

        // Update and unlink Class
        let updated = try await detailStore.updateReflection(
            id: created.id,
            classId: nil,
            clearClassId: true,
            taughtOn: "2026-04-13",
            signals: [.needsTweak],
            notes: "Bring clipboards"
        )
        #expect(updated.classId == nil)
        #expect(updated.cohortRelation == .unlinked)
        #expect(updated.taughtOn == "2026-04-13")
        #expect(updated.notes == "Bring clipboards")
        #expect(mutations == 2)

        try await detailStore.deleteReflection(id: created.id)
        #expect(detailStore.reflections.isEmpty)
        #expect(detailStore.detail?.summary.reflectionCount == 0)
        #expect(mutations == 3)
    }

    @Test("Timetable Reflect action prefills Lesson, Slot date, and active Class ID")
    func presentReflectionComposerPrefillsContext() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-slot-reflect")
        defer { tempDir.cleanup() }

        let env = makeTestEnvironment(rootURL: tempDir.url)
        defer { env.stopObservingShareStaging() }
        await env.bootstrapIfNeeded()

        let client = try #require(env.client)
        let classStore = try #require(env.classStore)
        let cls = try await client.createClass(
            CreateMobileClassInput(
                name: "K1 Foxes",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: []
            )
        )
        await classStore.refresh()

        env.presentReflectionComposer(
            lessonId: "lesson-abc",
            lessonTitle: "Rainy Day Instruments",
            taughtOn: "2026-04-18"
        )
        let draft = try #require(env.presentedReflectionDraft)
        #expect(draft.lessonId == "lesson-abc")
        #expect(draft.lessonTitle == "Rainy Day Instruments")
        #expect(draft.defaultTaughtOn == "2026-04-18")
        #expect(draft.defaultClassId == cls.id)
    }

    @Test("ClassStore saves Class Pulse, refreshes via Gemini handoff, and routes Edit back to Class → Roster")
    func classPulseSaveAndGeminiRoundTrip() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-class-pulse-app")
        defer { tempDir.cleanup() }

        let env = makeTestEnvironment(rootURL: tempDir.url)
        defer { env.stopObservingShareStaging() }
        await env.bootstrapIfNeeded()

        let client = try #require(env.client)
        let classStore = try #require(env.classStore)
        let geminiStore = try #require(env.geminiStore)

        _ = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Bears",
                academicYear: "2026-2027",
                coverageRadarTarget: 3,
                initialStudentNames: []
            )
        )
        _ = try await client.mcpCallToolJSON(
            name: "create_theme",
            argumentsJSON: #"{"name":"Weather & Seasons","color":"blue"}"#
        )
        let theme = try #require(try await client.library().themes.first(where: { $0.name == "Weather & Seasons" }))
        await classStore.refresh()
        await classStore.loadThemesForPulseEditor()
        #expect(classStore.availableThemes.contains(where: { $0.id == theme.id }))

        let saved = try await classStore.saveClassPulse(
            bodyMarkdown: "- Best attention before 10:30\n- Loves sensory bins",
            currentThemeId: theme.id,
            themeFocusNote: "Week 2 of 8 — rain & clouds"
        )
        #expect(saved.teacherEdited == true)
        #expect(saved.activeTheme?.name == "Weather & Seasons")
        #expect(saved.themeFocusNote == "Week 2 of 8 — rain & clouds")
        #expect(classStore.classPulse?.bodyMarkdown.contains("sensory bins") == true)

        // Refresh with Gemini switches to Gemini tab with prefilled refresh prompt
        await env.refreshClassPulseWithGemini(pulse: classStore.classPulse, className: "K2 Bears")
        #expect(env.selectedTab == .gemini)
        #expect(geminiStore.draftText.contains("get_planning_insights"))
        #expect(geminiStore.draftText.contains("update_class_teaching_pulse"))
        #expect(geminiStore.draftText.contains("Weather & Seasons"))
        #expect(geminiStore.draftText.contains("Week 2 of 8 — rain & clouds"))
        #expect(geminiStore.includeClassPulse == true)

        // Tapping "Edit Class Pulse" from Planning Chat routes straight to Class → Roster sheet
        env.openClassPulseEditorFromGemini()
        #expect(env.selectedTab == .classroom)
        #expect(env.selectedClassSegment == .roster)
        #expect(env.isClassPulseSheetPresented == true)
    }

    private func makeTestEnvironment(rootURL: URL) -> CubbyAppEnvironment {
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
            geminiTransport: StubPulseGeminiTransport(),
            pdfRenderer: StubOperatePdfRenderer(),
            audioPlayback: StubAudioPlaybackPort(),
            todayOverride: "2026-04-20"
        )
    }
}

private nonisolated final class StubPulseGeminiTransport: GeminiTransport {
    func streamGenerateContent(
        _ request: GeminiStreamRequest
    ) -> AsyncThrowingStream<GeminiStreamEvent, Error> {
        AsyncThrowingStream { continuation in
            continuation.finish(throwing: GeminiTransportError.decodingError("Unused stub transport."))
        }
    }

    func listModels(apiKey: String) async throws -> [String] {
        [GeminiDefaults.defaultModel]
    }

    func generatePDF(apiKey: String, model: String, brief: String) async throws -> Data {
        Data("%PDF-1.4\n%%EOF\n".utf8)
    }
}
