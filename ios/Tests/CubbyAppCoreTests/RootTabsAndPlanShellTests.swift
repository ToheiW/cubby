import CubbyAppCore
import CubbyClient
import Foundation
import Testing

@MainActor
@Suite("Root 5-Tab Shell & Plan/Class Segment Tests")
struct RootTabsAndPlanShellTests {
    @Test("CubbyTab defines the 5-tab Phase 2 order and titles")
    func cubbyTabOrderAndTitles() {
        #expect(CubbyTab.allCases == [.plan, .classroom, .gemini, .library, .calendar])
        #expect(CubbyTab.allCases.map(\.title) == ["Plan", "Class", "Gemini", "Library", "Calendar"])
    }

    @Test("PlanSegment formats Prep label with remaining count when non-zero")
    func planSegmentPrepLabelFormatting() {
        #expect(PlanSegment.allCases == [.timetable, .prep])
        #expect(PlanSegment.timetable.segmentTitle(remainingPrepCount: 4) == "Timetable")
        #expect(PlanSegment.prep.segmentTitle(remainingPrepCount: 0) == "Prep")
        #expect(PlanSegment.prep.segmentTitle(remainingPrepCount: 4) == "Prep · 4")
    }

    @Test("ClassSegment defines Notes, Photos, and Roster segments")
    func classSegmentOrderAndTitles() {
        #expect(ClassSegment.allCases == [.notes, .photos, .roster])
        #expect(ClassSegment.notes.title == "Notes")
        #expect(ClassSegment.photos.title == "Photos")
        #expect(ClassSegment.roster.title == "Roster")
    }

    @Test("Environment boots on Plan -> Timetable, propagates Prep badge count, and routes Gemini timetable links")
    func environmentBootSegmentSwitchingAndBadgeCount() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-root-tabs")
        defer { tempDir.cleanup() }
        let env = CubbyAppEnvironment(
            vaultStorage: PrivateVaultStorage(baseDirectoryURL: tempDir.url),
            keychainStore: StubOperateKeychainStore(),
            shareStagingStore: nil,
            peerDiscovery: StubOperatePeerDiscovery(),
            backgroundTaskRunner: StubOperateBackgroundRunner(),
            peerGateway: StubOperateSyncGateway(),
            geminiTransport: StubOperateGeminiTransport(),
            pdfRenderer: StubOperatePdfRenderer(),
            audioPlayback: StubAudioPlaybackPort(),
            todayOverride: "2026-04-20"
        )
        defer { env.stopObservingShareStaging() }

        await env.bootstrapIfNeeded()
        #expect(env.selectedTab == .plan)
        #expect(env.selectedPlanSegment == .timetable)
        #expect(env.selectedClassSegment == .notes)

        let client = try #require(env.client)
        let prepStore = try #require(env.prepStore)
        let timetableStore = try #require(env.timetableStore)

        // Seed a timetable row and printable lesson asset with prep steps so Prep badge > 0.
        try await callRealMCPTool(
            client: client,
            name: "manage_timetable_week",
            argumentsJSON: """
                {
                  "week_date": "2026-04-20",
                  "action": "upsert_row",
                  "start_time": "09:00",
                  "default_label": "Morning Circle"
                }
                """
        )
        try await callRealMCPTool(
            client: client,
            name: "create_lesson",
            argumentsJSON: """
                {
                  "title": "Counting Bears",
                  "aims_markdown": "Count to 10."
                }
                """
        )
        let library = try await client.library()
        let lesson = try #require(library.lessons.first(where: { $0.title == "Counting Bears" }))
        _ = try await client.saveGeneratedPdfAsset(
            SaveGeneratedPdfAssetInput(
                filename: "counting-bears.pdf",
                pdfBytes: Data("%PDF-1.4\n%%EOF\n".utf8),
                title: "Counting Bears Sheet",
                notesMarkdown: "",
                themeIds: [],
                tagNames: [],
                lessonId: lesson.id,
                groupId: nil
            )
        )
        let week = try await client.timetableWeek(weekDate: "2026-04-20")
        let rowId = try #require(week.rows.first?.id)
        try await callRealMCPTool(
            client: client,
            name: "schedule_timetable_items",
            argumentsJSON: """
                {
                  "week_date": "2026-04-20",
                  "operations": [
                    {
                      "action": "add",
                      "destination": "slot",
                      "week_row_id": "\(rowId)",
                      "weekday": "monday",
                      "item_kind": "lesson",
                      "item_id": "\(lesson.id)"
                    }
                  ]
                }
                """
        )

        await prepStore.load()
        #expect(prepStore.remainingBadgeCount > 0)
        #expect(PlanSegment.prep.segmentTitle(remainingPrepCount: prepStore.remainingBadgeCount) == "Prep · \(prepStore.remainingBadgeCount)")

        // Segment switching inside Plan and Class
        env.selectedPlanSegment = .prep
        #expect(env.selectedPlanSegment == .prep)
        env.selectedTab = .classroom
        env.selectedClassSegment = .roster
        #expect(env.selectedTab == .classroom)
        #expect(env.selectedClassSegment == .roster)

        // Gemini timetable navigation routes back to Plan -> Timetable
        await env.handleGeminiNavigation(.openTimetableDay(isoDate: "2026-04-22"))
        #expect(env.selectedTab == .plan)
        #expect(env.selectedPlanSegment == .timetable)
        #expect(timetableStore.todayView?.date == "2026-04-22")

        // Day-scoped print count, batch completion, and weekday range formatting
        #expect(prepStore.remainingPrintCount(for: .weekday(1)) == 1)
        #expect(prepStore.remainingPrintCount(for: .weekday(2)) == 0)
        #expect(CubbyISODate.weekdayRangeLabel(weekStartISO: "2026-04-20", lastWeekday: 5) == "Apr 20 – 24")
        #expect(CubbyISODate.weekdayRangeLabel(weekStartISO: "2026-04-20", lastWeekday: 6) == "Apr 20 – 25")

        let mondaySection = try #require(prepStore.sections.first(where: { $0.filter == .weekday(1) }))
        let batchSucceeded = await prepStore.markSectionReady(mondaySection)
        #expect(batchSucceeded)
        #expect(prepStore.remainingBadgeCount == 0)
    }
}
