import CubbyAppCore
import CubbyClient
import Foundation
import Testing

@MainActor
@Suite("Tomorrow Preview Tests")
struct TomorrowPreviewTests {
    @Test("Pure date helpers compute tomorrow and detect week-boundary rollovers")
    func dateAndWeekBoundaryHelpers() {
        #expect(TomorrowPreviewPlanner.tomorrowISO(from: "2026-04-22") == "2026-04-23")
        #expect(!TomorrowPreviewPlanner.crossesWeekBoundary(todayISO: "2026-04-22", targetISO: "2026-04-23"))
        #expect(TomorrowPreviewPlanner.isViewingTomorrow(activeDateISO: "2026-04-23", todayISO: "2026-04-22"))
        #expect(!TomorrowPreviewPlanner.isViewingTomorrow(activeDateISO: "2026-04-22", todayISO: "2026-04-22"))

        // Sunday -> next Monday rollover
        #expect(TomorrowPreviewPlanner.tomorrowISO(from: "2026-04-26") == "2026-04-27")
        #expect(TomorrowPreviewPlanner.crossesWeekBoundary(todayISO: "2026-04-26", targetISO: "2026-04-27"))
        #expect(TomorrowPreviewPlanner.weekStartISO(for: "2026-04-26") == "2026-04-20")
        #expect(TomorrowPreviewPlanner.weekStartISO(for: "2026-04-27") == "2026-04-27")

        // Year-end rollover
        #expect(TomorrowPreviewPlanner.tomorrowISO(from: "2026-12-31") == "2027-01-01")
    }

    @Test("Tomorrow preview scopes Slots, required Props, and outstanding Prep Steps (excluding other days & already-made Assets)")
    func midWeekTomorrowPreviewScopingAndPrepToggle() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-tomorrow-midweek")
        defer { tempDir.cleanup() }
        let client = try await CubbyClient.openOrCreate(at: tempDir.url)

        // Create two timetable rows in week 2026-04-20
        try await callRealMCPTool(
            client: client,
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
        try await callRealMCPTool(
            client: client,
            name: "manage_timetable_week",
            argumentsJSON: """
                {
                  "week_date": "2026-04-20",
                  "action": "upsert_row",
                  "start_time": "11:00",
                  "end_time": "11:45",
                  "default_label": "Afternoon Art"
                }
                """
        )

        // Create Monday lesson + Tuesday lessons with distinct props
        try await callRealMCPTool(
            client: client,
            name: "create_lesson",
            argumentsJSON: """
                {
                  "title": "Monday Drums",
                  "aims_markdown": "Keep rhythm.",
                  "props": ["Wooden drumsticks"]
                }
                """
        )
        try await callRealMCPTool(
            client: client,
            name: "create_lesson",
            argumentsJSON: """
                {
                  "title": "Tuesday Leaves",
                  "aims_markdown": "Sort autumn leaves.",
                  "props": ["Magnifying glasses"]
                }
                """
        )
        try await callRealMCPTool(
            client: client,
            name: "create_lesson",
            argumentsJSON: """
                {
                  "title": "Tuesday Clay",
                  "aims_markdown": "Sculpt bowls.",
                  "props": ["Rolling pins"]
                }
                """
        )

        let library = try await client.library()
        let mondayLesson = try #require(library.lessons.first(where: { $0.title == "Monday Drums" }))
        let tuesdayLeaves = try #require(library.lessons.first(where: { $0.title == "Tuesday Leaves" }))
        let tuesdayClay = try #require(library.lessons.first(where: { $0.title == "Tuesday Clay" }))

        // Attach printable PDFs: Monday asset, Tuesday outstanding asset, Tuesday already-made asset
        _ = try await client.saveGeneratedPdfAsset(
            SaveGeneratedPdfAssetInput(
                filename: "monday-drums.pdf",
                pdfBytes: Data("%PDF-1.4\n%%EOF\n".utf8),
                title: "Monday Drum Chart",
                notesMarkdown: "",
                themeIds: [],
                tagNames: [],
                lessonId: mondayLesson.id,
                groupId: nil
            )
        )
        let tuesdayOutstanding = try await client.saveGeneratedPdfAsset(
            SaveGeneratedPdfAssetInput(
                filename: "leaf-sorting.pdf",
                pdfBytes: Data("%PDF-1.4\n%%EOF\n".utf8),
                title: "Leaf Sorting Mat",
                notesMarkdown: "",
                themeIds: [],
                tagNames: [],
                lessonId: tuesdayLeaves.id,
                groupId: nil
            )
        )
        let tuesdayAlreadyMade = try await client.saveGeneratedPdfAsset(
            SaveGeneratedPdfAssetInput(
                filename: "clay-cards.pdf",
                pdfBytes: Data("%PDF-1.4\n%%EOF\n".utf8),
                title: "Clay Step Cards",
                notesMarkdown: "",
                themeIds: [],
                tagNames: [],
                lessonId: tuesdayClay.id,
                groupId: nil
            )
        )
        _ = try await client.setAssetAlreadyMade(assetId: tuesdayAlreadyMade.id, alreadyMade: true)

        let week = try await client.timetableWeek(weekDate: "2026-04-20")
        let morningRow = try #require(week.rows.first(where: { $0.startTime == "09:00" }))
        let afternoonRow = try #require(week.rows.first(where: { $0.startTime == "11:00" }))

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
                      "week_row_id": "\(morningRow.id)",
                      "weekday": "monday",
                      "item_kind": "lesson",
                      "item_id": "\(mondayLesson.id)"
                    },
                    {
                      "action": "add",
                      "destination": "slot",
                      "week_row_id": "\(afternoonRow.id)",
                      "weekday": "tuesday",
                      "item_kind": "lesson",
                      "item_id": "\(tuesdayClay.id)"
                    },
                    {
                      "action": "add",
                      "destination": "slot",
                      "week_row_id": "\(morningRow.id)",
                      "weekday": "tuesday",
                      "item_kind": "lesson",
                      "item_id": "\(tuesdayLeaves.id)"
                    }
                  ]
                }
                """
        )

        var mutationCount = 0
        let store = TimetableStore(client: client, defaultTodayOverride: "2026-04-20") {
            mutationCount += 1
        }
        await store.load()
        #expect(store.isViewingToday)
        #expect(!store.isViewingTomorrow)
        #expect(!store.tomorrowCrossesWeekBoundary)
        // Cold launch on Today should avoid fetching the week prep checklist unconditionally.
        #expect(store.dayPrepChecklist == nil)

        // Jump to Tomorrow (Tuesday 2026-04-21)
        await store.jumpToTomorrowPreview()
        #expect(store.isViewingTomorrow)
        #expect(!store.isViewingToday)
        #expect(store.todayView?.date == "2026-04-21")

        // Slots ordered chronologically
        let slotTimes = store.orderedSlotsForActiveDay.map(\.startTime)
        #expect(slotTimes == ["09:00", "11:00"])

        // Required props scoped strictly to Tuesday (excluding Monday's drumsticks)
        let propLabels = store.requiredPropsForActiveDay.map(\.label)
        #expect(propLabels.contains("Magnifying glasses"))
        #expect(propLabels.contains("Rolling pins"))
        #expect(!propLabels.contains("Wooden drumsticks"))

        // Outstanding prep scoped strictly to Tuesday's unready asset (excluding Monday & already-made)
        let outstandingIds = store.outstandingPrepItemsForActiveDay.map(\.assetId)
        #expect(outstandingIds == [tuesdayOutstanding.id])

        // Check off all remaining prep steps on Tuesday's outstanding asset via TimetableStore
        let stepsToComplete = try #require(store.outstandingPrepItemsForActiveDay.first?.steps)
            .filter { !$0.isCompleted && !$0.satisfiedByAlreadyMade }
        #expect(!stepsToComplete.isEmpty)
        for step in stepsToComplete {
            let toggled = await store.togglePrepStepForActiveDay(
                assetId: tuesdayOutstanding.id,
                step: step.step
            )
            #expect(toggled)
        }
        #expect(mutationCount == stepsToComplete.count)
        #expect(store.outstandingPrepItemsForActiveDay.isEmpty)
        #expect(store.outstandingPrepStepCountForActiveDay == 0)

        // Jump back to Today (Monday 2026-04-20)
        await store.jumpToToday()
        #expect(store.isViewingToday)
        #expect(!store.isViewingTomorrow)
        #expect(store.todayView?.date == "2026-04-20")
    }

    @Test("Sunday tomorrow preview crosses week boundary and loads next Monday's Timetable Week and Prep")
    func sundayToNextMondayWeekRollover() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-tomorrow-rollover")
        defer { tempDir.cleanup() }
        let client = try await CubbyClient.openOrCreate(at: tempDir.url)

        // Seed NEXT week (2026-04-27), not current week (2026-04-20)
        try await callRealMCPTool(
            client: client,
            name: "manage_timetable_week",
            argumentsJSON: """
                {
                  "week_date": "2026-04-27",
                  "action": "upsert_row",
                  "start_time": "09:30",
                  "default_label": "Next Week Circle"
                }
                """
        )
        try await callRealMCPTool(
            client: client,
            name: "create_lesson",
            argumentsJSON: """
                {
                  "title": "Next Monday Shells",
                  "aims_markdown": "Observe shell spirals.",
                  "props": ["Sea shells tray"]
                }
                """
        )
        let library = try await client.library()
        let nextLesson = try #require(library.lessons.first(where: { $0.title == "Next Monday Shells" }))
        let nextAsset = try await client.saveGeneratedPdfAsset(
            SaveGeneratedPdfAssetInput(
                filename: "shells.pdf",
                pdfBytes: Data("%PDF-1.4\n%%EOF\n".utf8),
                title: "Shell Identification Sheet",
                notesMarkdown: "",
                themeIds: [],
                tagNames: [],
                lessonId: nextLesson.id,
                groupId: nil
            )
        )

        let nextWeek = try await client.timetableWeek(weekDate: "2026-04-27")
        let nextRowId = try #require(nextWeek.rows.first?.id)
        try await callRealMCPTool(
            client: client,
            name: "schedule_timetable_items",
            argumentsJSON: """
                {
                  "week_date": "2026-04-27",
                  "operations": [
                    {
                      "action": "add",
                      "destination": "slot",
                      "week_row_id": "\(nextRowId)",
                      "weekday": "monday",
                      "item_kind": "lesson",
                      "item_id": "\(nextLesson.id)"
                    }
                  ]
                }
                """
        )

        // Start on Sunday 2026-04-26
        let store = TimetableStore(client: client, defaultTodayOverride: "2026-04-26")
        await store.load()
        #expect(store.tomorrowISO == "2026-04-27")
        #expect(store.tomorrowCrossesWeekBoundary)

        // Jump to Tomorrow (Monday 2026-04-27)
        await store.jumpToTomorrowPreview()
        #expect(store.isViewingTomorrow)
        #expect(store.todayView?.date == "2026-04-27")
        #expect(store.todayView?.weekStartDate == "2026-04-27")
        #expect(store.dayPrepChecklist?.weekStartDate == "2026-04-27")
        #expect(store.orderedSlotsForActiveDay.count == 1)
        #expect(store.requiredPropsForActiveDay.map(\.label).contains("Sea shells tray"))
        #expect(store.outstandingPrepItemsForActiveDay.map(\.assetId) == [nextAsset.id])
    }

    @Test("Tomorrow preview handles Day Off gracefully with next teaching day hint")
    func tomorrowIsDayOff() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-tomorrow-dayoff")
        defer { tempDir.cleanup() }
        let client = try await CubbyClient.openOrCreate(at: tempDir.url)

        try await callRealMCPTool(
            client: client,
            name: "manage_timetable_week",
            argumentsJSON: """
                {
                  "week_date": "2026-04-20",
                  "action": "set_day_off",
                  "weekday": "tuesday",
                  "is_day_off": true,
                  "reason": "Staff Inset Day"
                }
                """
        )

        let store = TimetableStore(client: client, defaultTodayOverride: "2026-04-20")
        await store.load()
        await store.jumpToTomorrowPreview()

        #expect(store.isViewingTomorrow)
        #expect(store.todayView?.date == "2026-04-21")
        #expect(store.todayView?.isDayOff == true)
        #expect(store.dayOffBannerReason == "Staff Inset Day")
        #expect(store.orderedSlotsForActiveDay.isEmpty)
        #expect(store.requiredPropsForActiveDay.isEmpty)
        #expect(store.outstandingPrepItemsForActiveDay.isEmpty)

        // Tuesday Day Off should suggest Wednesday (next non-day-off teaching day in the same week).
        let tuesdayDay = try #require(store.todayView)
        #expect(TomorrowPreviewPlanner.nextTeachingDayDate(for: tuesdayDay) == "2026-04-22")

        // Marking Friday Day Off (no remaining teaching days in the week) falls back to next Monday.
        try await callRealMCPTool(
            client: client,
            name: "manage_timetable_week",
            argumentsJSON: """
                {
                  "week_date": "2026-04-20",
                  "action": "set_day_off",
                  "weekday": "friday",
                  "is_day_off": true,
                  "reason": "Public Holiday"
                }
                """
        )
        await store.selectDate("2026-04-24")
        let fridayDay = try #require(store.todayView)
        #expect(fridayDay.isDayOff)
        #expect(TomorrowPreviewPlanner.nextTeachingDayDate(for: fridayDay) == "2026-04-27")
    }
}
