@testable import CubbyAppCore
import CubbyClient
import Foundation
import Testing

@Suite("Timetable, Prep Checklist & Lesson Detail (Real Rust Vault)")
struct TimetableAndLessonDetailTests {
    @Test func `Today view loads Mon-Fri readiness strip, Calendar Events, Morning Props, and chronological Slots`() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-timetable-today")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)

        // Seed a Monday (2026-04-20) Timetable row, Lesson with Props + PDF Asset, and Calendar Event.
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
            name: "create_lesson",
            argumentsJSON: """
                {
                  "title": "The Five Senses Sound Walk",
                  "aims_markdown": "Identify classroom and outdoor sounds.",
                  "props": ["Tambourine", "Blindfolds"]
                }
                """
        )
        let library = try await client.library()
        let lesson = try #require(library.lessons.first(where: { $0.title == "The Five Senses Sound Walk" }))

        let pdfAsset = try await client.saveGeneratedPdfAsset(
            SaveGeneratedPdfAssetInput(
                filename: "senses-flashcards.pdf",
                pdfBytes: Data("%PDF-1.4\n%%EOF\n".utf8),
                title: "Senses Flashcards",
                notesMarkdown: "Print and laminate before Monday.",
                themeIds: [],
                tagNames: ["Flashcards"],
                lessonId: lesson.id,
                groupId: nil
            )
        )
        try await callRealMCPTool(
            client: client,
            name: "update_asset_prep_config",
            argumentsJSON: """
                {
                  "asset_id": "\(pdfAsset.id)",
                  "steps": ["print", "laminate", "cut"]
                }
                """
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

        _ = try await client.createCalendarEvent(
            CreateMobileEventInput(
                title: "Spring Assembly",
                startDate: "2026-04-20",
                endDate: nil,
                startTime: "08:30",
                endTime: "08:55",
                color: "emerald",
                notes: "Main Hall"
            )
        )

        let store = TimetableStore(client: client, defaultTodayOverride: "2026-04-20")
        await store.load()

        let today = try #require(store.todayView)
        #expect(today.date == "2026-04-20")
        #expect(today.dayName == "Monday")
        #expect(!today.isWeekend)
        #expect(!today.isDayOff)
        #expect(today.weekReadinessStrip.count >= 5)
        #expect(today.calendarEvents.contains { $0.title == "Spring Assembly" })

        let propLabels = Set(today.morningProps.map(\.label))
        #expect(propLabels.contains("Tambourine"))
        #expect(propLabels.contains("Blindfolds"))

        let firstSlot = try #require(today.slots.first)
        #expect(firstSlot.startTime == "09:00")
        #expect(firstSlot.items.contains { $0.targetId == lesson.id })
        #expect(today.prepRemainingCount == 3)
        let active = TeachingDay(slots: today.slots, minute: 9 * 60 + 12)
        let item = try #require(active.current.first?.slot.items.first)
        #expect(item.lesson?.aimsMarkdown == "Identify classroom and outdoor sounds.")
        #expect(item.lessonPreviewAssets.contains { $0.id == pdfAsset.id })
        #expect(active.current.first?.end == 9 * 60 + 45)
        #expect(!store.morningPropsExpanded)
        store.morningPropsExpanded = true
        await store.refresh()
        #expect(store.morningPropsExpanded)
        // Selecting Tomorrow (2026-04-21) auto-expands Morning Props for Tomorrow preview.
        await store.selectDate("2026-04-21")
        #expect(store.morningPropsExpanded)

        // Shifting to another non-tomorrow day resets Morning Props back to collapsed.
        await store.shiftWeek(by: 1)
        #expect(store.todayView?.date == "2026-04-28")
        #expect(!store.isViewingToday)
        #expect(!store.morningPropsExpanded)

        await store.shiftWeek(by: -1)
        #expect(store.todayView?.date == "2026-04-21")

        await store.jumpToToday()
        await store.shiftWeek(by: 1)
        #expect(store.todayView?.date == "2026-04-27")
        await store.shiftWeek(by: -1)
        #expect(store.todayView?.date == "2026-04-20")
        #expect(store.isViewingToday)
    }

    @Test func `Weekend shows Preview Monday prompt and jumps straight to Monday Slots; Day Off shows reason`() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-timetable-weekend")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)

        // Seed Monday 2026-04-20 with a Slot, and mark Tuesday 2026-04-21 as Day Off ("Sports Day").
        try await callRealMCPTool(
            client: client,
            name: "manage_timetable_week",
            argumentsJSON: """
                {
                  "week_date": "2026-04-20",
                  "action": "upsert_row",
                  "start_time": "10:00",
                  "end_time": "10:45",
                  "default_label": "Phonics"
                }
                """
        )
        try await callRealMCPTool(
            client: client,
            name: "manage_timetable_week",
            argumentsJSON: """
                {
                  "week_date": "2026-04-20",
                  "action": "set_day_off",
                  "weekday": "tuesday",
                  "is_day_off": true,
                  "reason": "Spring Field Trip"
                }
                """
        )

        // Saturday 2026-04-18 -> should show Weekend Preview Monday prompt targeting 2026-04-20!
        let store = TimetableStore(client: client, defaultTodayOverride: "2026-04-18")
        await store.load()

        let saturday = try #require(store.todayView)
        #expect(saturday.isWeekend)
        #expect(store.shouldShowWeekendPreviewPrompt)
        #expect(saturday.nextMondayDate == "2026-04-20")

        // 1-tap Preview Monday jumps directly to Monday 2026-04-20's Slots.
        await store.jumpToMondayPreview()
        let monday = try #require(store.todayView)
        #expect(monday.date == "2026-04-20")
        #expect(!monday.isWeekend)
        #expect(monday.slots.contains { $0.effectiveLabel == "Phonics" })

        // Selecting Tuesday 2026-04-21 surfaces the exact Day-Off reason.
        await store.selectDate("2026-04-21")
        let tuesday = try #require(store.todayView)
        #expect(tuesday.isDayOff)
        #expect(store.dayOffBannerReason == "Spring Field Trip")
    }

    @Test func `Extra Saturday demo class appears in week strip and suppresses Weekend Preview banner`() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-timetable-saturday-extra")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)

        try await callRealMCPTool(
            client: client,
            name: "manage_timetable_week",
            argumentsJSON: """
                {
                  "week_date": "2026-04-20",
                  "action": "upsert_row",
                  "start_time": "10:00",
                  "end_time": "10:45",
                  "default_label": "Demo Class"
                }
                """
        )
        try await callRealMCPTool(
            client: client,
            name: "manage_timetable_week",
            argumentsJSON: """
                {
                  "week_date": "2026-04-20",
                  "action": "toggle_extra_day",
                  "weekday": "saturday",
                  "enabled": true
                }
                """
        )

        try await callRealMCPTool(
            client: client,
            name: "create_lesson",
            argumentsJSON: """
                {
                  "title": "Saturday Open House Demo",
                  "aims_markdown": "Welcome prospective families."
                }
                """
        )
        let library = try await client.library()
        let lesson = try #require(library.lessons.first(where: { $0.title == "Saturday Open House Demo" }))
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
                      "weekday": "saturday",
                      "item_kind": "lesson",
                      "item_id": "\(lesson.id)"
                    }
                  ]
                }
                """
        )

        // Friday 2026-04-24: Saturday 2026-04-25 must be present in the week readiness strip.
        let store = TimetableStore(client: client, defaultTodayOverride: "2026-04-24")
        await store.load()

        let friday = try #require(store.todayView)
        #expect(friday.weekReadinessStrip.contains { $0.weekday == 6 && $0.date == "2026-04-25" })

        // Selecting Saturday 2026-04-25 loads the demo class and does NOT show the off-weekend banner.
        await store.selectDate("2026-04-25")
        let saturday = try #require(store.todayView)
        #expect(saturday.date == "2026-04-25")
        #expect(saturday.dayName == "Saturday")
        #expect(saturday.isWeekend)
        #expect(store.isScheduledTeachingDay)
        #expect(!store.shouldShowWeekendPreviewPrompt)
        #expect(saturday.slots.contains { slot in
            slot.items.contains { $0.targetId == lesson.id }
        })
    }

    @Test func `Prep Checklist toggles Print, Laminate, Cut steps and Already Made with real Vault persistence`() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-timetable-prep")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)

        try await callRealMCPTool(
            client: client,
            name: "manage_timetable_week",
            argumentsJSON: """
                {
                  "week_date": "2026-04-20",
                  "action": "upsert_row",
                  "start_time": "09:00",
                  "default_label": "Craft"
                }
                """
        )
        let pdf = try await client.saveGeneratedPdfAsset(
            SaveGeneratedPdfAssetInput(
                filename: "weather-wheel.pdf",
                pdfBytes: Data("%PDF-1.4\n%%EOF\n".utf8),
                title: "Weather Wheel",
                notesMarkdown: "Cut along dotted line.",
                themeIds: [],
                tagNames: ["Craft"],
                lessonId: nil,
                groupId: nil
            )
        )
        try await callRealMCPTool(
            client: client,
            name: "update_asset_prep_config",
            argumentsJSON: """
                {
                  "asset_id": "\(pdf.id)",
                  "steps": ["print", "laminate", "cut"]
                }
                """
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
                      "item_kind": "asset",
                      "item_id": "\(pdf.id)"
                    }
                  ]
                }
                """
        )

        var mutationCallbacks = 0
        let prepStore = PrepStore(
            client: client,
            defaultTodayOverride: "2026-04-20",
            onVaultDidMutate: { mutationCallbacks += 1 }
        )
        await prepStore.load()

        let initialItem = try #require(prepStore.checklist?.items.first(where: { $0.assetId == pdf.id }))
        #expect(initialItem.remainingStepCount == 3)
        #expect(!initialItem.alreadyMade)
        #expect(!initialItem.placements.isEmpty)
        #expect(prepStore.remainingBadgeCount == 3)
        #expect(prepStore.sections.count == 1)
        #expect(prepStore.sections[0].filter == .weekday(1))
        #expect(prepStore.sections[0].rows.first?.sourceTitle == "Weather Wheel")
        #expect(prepStore.sections[0].rows.first?.slotTimePrefix == "09:00 · Craft")

        // Check off Print step -> persists through real CubbyClient.
        await prepStore.togglePrepStep(assetId: pdf.id, step: "print")
        let afterPrint = try #require(prepStore.checklist?.items.first(where: { $0.assetId == pdf.id }))
        #expect(afterPrint.remainingStepCount == 2)
        #expect(afterPrint.steps.first(where: { $0.step == "print" })?.isCompleted == true)
        #expect(prepStore.remainingBadgeCount == 2)

        // Toggle Already Made -> satisfies all remaining steps and hides when hideReady is enabled!
        await prepStore.setAssetAlreadyMade(assetId: pdf.id, alreadyMade: true)
        let afterAlreadyMade = try #require(
            prepStore.checklist?.items.first(where: { $0.assetId == pdf.id })
        )
        #expect(afterAlreadyMade.alreadyMade)
        #expect(afterAlreadyMade.isReady)
        #expect(afterAlreadyMade.remainingStepCount == 0)
        #expect(prepStore.remainingBadgeCount == 0)
        #expect(mutationCallbacks == 2)

        prepStore.hideReady = true
        #expect(prepStore.sections.isEmpty)

        // Re-read fresh from Rust Vault to verify durable persistence.
        let persistedAsset = try await client.assetDetail(assetId: pdf.id)
        #expect(persistedAsset.asset.alreadyMade)
    }

    @Test func `LessonDetailStore orders Props and Assets above editable notes and persists note edits`() async throws {
        // Explicit contract: Props and Assets ALWAYS precede editable Notes.
        #expect(LessonDetailStore.sectionOrder == [.props, .assets, .notes, .reflections])

        let tempDir = try OperateTestTempDir(prefix: "cubby-lesson-detail")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)
        try await callRealMCPTool(
            client: client,
            name: "create_lesson",
            argumentsJSON: """
                {
                  "title": "Weather Song & Movement",
                  "aims_markdown": "Sing sunny and rainy verses.",
                  "props": ["Yellow sun cutout", "Umbrella"]
                }
                """
        )
        let library = try await client.library()
        let lesson = try #require(library.lessons.first(where: { $0.title == "Weather Song & Movement" }))

        let worksheet = try await client.saveGeneratedPdfAsset(
            SaveGeneratedPdfAssetInput(
                filename: "weather-song-sheet.pdf",
                pdfBytes: Data("%PDF-1.4\n%%EOF\n".utf8),
                title: "Weather Song Lyrics",
                notesMarkdown: "Hand out lyrics.",
                themeIds: [],
                tagNames: ["Songs"],
                lessonId: lesson.id,
                groupId: nil
            )
        )

        var didNotifyMutation = false
        let detailStore = LessonDetailStore(
            lessonId: lesson.id,
            client: client,
            onVaultDidMutate: { didNotifyMutation = true }
        )
        await detailStore.load()

        let loaded = try #require(detailStore.detail)
        #expect(loaded.props.map(\.label) == ["Yellow sun cutout", "Umbrella"])
        #expect(detailStore.allLinkedAssets.contains { $0.id == worksheet.id })
        #expect(!detailStore.hasUnsavedChanges)

        detailStore.draftTitle = "Temporary title"
        detailStore.draftAimsMarkdown = "Discard this"
        detailStore.discardEdits()
        #expect(!detailStore.hasUnsavedChanges)
        #expect(!didNotifyMutation)

        let notes = "## Weather\n\n1. **Sing** sunny and rainy verses.\n2. Add scarf wave for wind."
        detailStore.draftAimsMarkdown = notes
        #expect(detailStore.hasUnsavedChanges)

        try await detailStore.saveEdits()
        #expect(!detailStore.hasUnsavedChanges)
        #expect(detailStore.saveConfirmationMessage == "Saved")
        #expect(didNotifyMutation)

        let reloaded = try await client.lessonDetail(lessonId: lesson.id)
        #expect(reloaded.summary.aimsMarkdown == notes)
        #expect(detailStore.detail?.summary.aimsMarkdown == notes)
    }

    @Test func `Lesson navigation carries explicit Timetable Week and Slot and never infers a Slot outside Timetable`() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-lesson-slot-origin")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)

        // Create two distinct Slots (Monday 30 min, Thursday 15 min) for the same Lesson.
        try await callRealMCPTool(
            client: client,
            name: "manage_timetable_week",
            argumentsJSON: """
                {
                  "week_date": "2026-04-20",
                  "action": "upsert_row",
                  "start_time": "09:00",
                  "end_time": "09:30",
                  "default_label": "Morning Patterns"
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
                  "end_time": "11:15",
                  "default_label": "Quick Review"
                }
                """
        )
        try await callRealMCPTool(
            client: client,
            name: "create_lesson",
            argumentsJSON: """
                {
                  "title": "Colour Patterns",
                  "aims_markdown": "Recognise and extend repeating patterns.",
                  "props": ["Red cubes", "Blue cubes"]
                }
                """
        )

        let library = try await client.library()
        let lesson = try #require(library.lessons.first(where: { $0.title == "Colour Patterns" }))
        let week = try await client.timetableWeek(weekDate: "2026-04-20")
        let mondayRow = try #require(week.rows.first(where: { $0.startTime == "09:00" }))
        let thursdayRow = try #require(week.rows.first(where: { $0.startTime == "11:00" }))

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
                      "week_row_id": "\(mondayRow.id)",
                      "weekday": "monday",
                      "item_kind": "lesson",
                      "item_id": "\(lesson.id)"
                    },
                    {
                      "action": "add",
                      "destination": "slot",
                      "week_row_id": "\(thursdayRow.id)",
                      "weekday": "thursday",
                      "item_kind": "lesson",
                      "item_id": "\(lesson.id)"
                    }
                  ]
                }
                """
        )

        let mondayToday = try await client.today(dateOverride: "2026-04-20")
        let mondaySlot = try #require(mondayToday.slots.first(where: { $0.weekRowId == mondayRow.id }))
        let mondayContext = LessonSlotContext(today: mondayToday, slot: mondaySlot)

        let thursdayToday = try await client.today(dateOverride: "2026-04-23")
        let thursdaySlot = try #require(thursdayToday.slots.first(where: { $0.weekRowId == thursdayRow.id }))
        let thursdayContext = LessonSlotContext(today: thursdayToday, slot: thursdaySlot)

        #expect(mondayContext.weekStartDate == "2026-04-20")
        #expect(mondayContext.date == "2026-04-20")
        #expect(mondayContext.durationMinutes == 30)
        #expect(mondayContext.label == "Morning Patterns")

        #expect(thursdayContext.weekStartDate == "2026-04-20")
        #expect(thursdayContext.date == "2026-04-23")
        #expect(thursdayContext.durationMinutes == 15)
        #expect(thursdayContext.label == "Quick Review")

        let env = CubbyAppEnvironment(
            vaultStorage: PrivateVaultStorage(baseDirectoryURL: tempDir.url),
            shareStagingStore: nil
        )

        // 1. Opening from Monday Slot preserves Monday's 30-min Slot context.
        env.presentLesson(lessonId: lesson.id, slotContext: mondayContext)
        #expect(env.presentedLesson?.lessonId == lesson.id)
        #expect(env.presentedLesson?.slotContext == mondayContext)
        let mondayTargetId = env.presentedLesson?.id

        // 2. Opening from Thursday Slot preserves Thursday's 15-min Slot context.
        env.presentLesson(lessonId: lesson.id, slotContext: thursdayContext)
        #expect(env.presentedLesson?.lessonId == lesson.id)
        #expect(env.presentedLesson?.slotContext == thursdayContext)
        let thursdayTargetId = env.presentedLesson?.id
        #expect(mondayTargetId != thursdayTargetId)

        // 3. Opening from Library / direct ID NEVER infers a Slot even though two Slots exist.
        env.presentedLessonId = lesson.id
        #expect(env.presentedLesson?.lessonId == lesson.id)
        #expect(env.presentedLesson?.slotContext == nil)
        #expect(env.presentedLesson?.id != mondayTargetId)
        #expect(env.presentedLesson?.id != thursdayTargetId)

        // Verify PlanningSlotOrigin conversion preserves timing and identity.
        let planningOrigin = thursdayContext.asPlanningSlotOrigin
        #expect(planningOrigin.weekStartDate == "2026-04-20")
        #expect(planningOrigin.weekRowId == thursdayRow.id)
        #expect(planningOrigin.date == "2026-04-23")
        #expect(planningOrigin.startTime == "11:00")
        #expect(planningOrigin.endTime == "11:15")
        #expect(planningOrigin.effectiveLabel == "Quick Review")
    }

    @Test func `Timetable placed item resolves cover thumbnail, content preview, and visual/audio rails`() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-timetable-cards")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)

        try await callRealMCPTool(
            client: client,
            name: "manage_timetable_week",
            argumentsJSON: """
                {
                  "week_date": "2026-04-20",
                  "action": "upsert_row",
                  "start_time": "09:00",
                  "end_time": "09:45",
                  "default_label": "IB · Senses"
                }
                """
        )
        try await callRealMCPTool(
            client: client,
            name: "create_lesson",
            argumentsJSON: """
                {
                  "title": "Mystery Sound Match",
                  "aims_markdown": "  Identify 6 everyday sounds with eyes closed.  ",
                  "props": ["Blindfolds", "Tambourine"]
                }
                """
        )
        let library = try await client.library()
        let lesson = try #require(library.lessons.first(where: { $0.title == "Mystery Sound Match" }))

        let worksheet = try await client.saveGeneratedPdfAsset(
            SaveGeneratedPdfAssetInput(
                filename: "sound-match.pdf",
                pdfBytes: Data("%PDF-1.4\n%%EOF\n".utf8),
                title: "Sound Match Sheet",
                notesMarkdown: "Print 18 copies.",
                themeIds: [],
                tagNames: ["Worksheet"],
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

        let today = try await client.today(dateOverride: "2026-04-20")
        let item = try #require(today.slots.first?.items.first)

        #expect(item.coverThumbnailPath != nil)
        #expect(item.coverThumbnailPath == worksheet.localFilePath)
        #expect(item.contentPreviewMarkdown == "Identify 6 everyday sounds with eyes closed.")
        #expect(item.railVisualAssets.map(\.id) == [worksheet.id])
        #expect(item.railAudioAssets.isEmpty)
        #expect(item.fallbackSymbolName == "book.closed.fill")
    }

    @Test func `Timetable markdown snippet renders headings, bullets, numbered items, and inline styles cleanly`() {
        let source = """
            ## Warm-up

            - Sing **Hello Song**
            - Pass *tambourine*

            1. Match sounds
            2. Share pairs
            """
        let rendered = timetableMarkdownSnippet(source)
        let plain = String(rendered.characters)

        #expect(!plain.contains("##"))
        #expect(!plain.contains("**"))
        #expect(plain.contains("Warm-up\n• Sing Hello Song\n• Pass tambourine\n1. Match sounds\n2. Share pairs"))
    }
}
