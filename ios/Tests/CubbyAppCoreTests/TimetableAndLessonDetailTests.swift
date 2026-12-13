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
        await store.selectDate("2026-04-21")
        #expect(!store.morningPropsExpanded)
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
        let store = TimetableStore(
            client: client,
            defaultTodayOverride: "2026-04-20",
            onVaultDidMutate: { mutationCallbacks += 1 }
        )
        await store.load()
        await store.openPrepChecklist()

        let initialItem = try #require(store.prepChecklist?.items.first(where: { $0.assetId == pdf.id }))
        #expect(initialItem.remainingStepCount == 3)
        #expect(!initialItem.alreadyMade)

        // Check off Print step -> persists through real CubbyClient.
        await store.togglePrepStep(assetId: pdf.id, step: "print")
        let afterPrint = try #require(store.prepChecklist?.items.first(where: { $0.assetId == pdf.id }))
        #expect(afterPrint.remainingStepCount == 2)
        #expect(afterPrint.steps.first(where: { $0.step == "print" })?.isCompleted == true)

        // Toggle Already Made -> satisfies all remaining steps!
        await store.setAssetAlreadyMade(assetId: pdf.id, alreadyMade: true)
        let afterAlreadyMade = try #require(
            store.prepChecklist?.items.first(where: { $0.assetId == pdf.id })
        )
        #expect(afterAlreadyMade.alreadyMade)
        #expect(afterAlreadyMade.isReady)
        #expect(afterAlreadyMade.remainingStepCount == 0)
        #expect(store.todayView?.prepRemainingCount == 0)
        #expect(mutationCallbacks == 2)

        // Re-read fresh from Rust Vault to verify durable persistence.
        let persistedAsset = try await client.assetDetail(assetId: pdf.id)
        #expect(persistedAsset.asset.alreadyMade)
    }

    @Test func `LessonDetailStore orders Props and Assets above editable notes and persists note edits`() async throws {
        // Explicit contract: Props and Assets ALWAYS precede editable Notes.
        #expect(LessonDetailStore.sectionOrder == [.props, .assets, .notes])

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
}
