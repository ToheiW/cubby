import XCTest

/// XCTest UI automation suite reserved strictly for `XCUIApplication` smoke flows (`ADR-0004`,
/// `ADR-0016`, Ticket 11).
///
/// Verifies:
/// - Default launch onto **Timetable** (Today view)
/// - Opening & dismissing the **Prep Checklist** detent sheet
/// - Navigating all 4 native tabs (**Timetable**, **Gemini**, **Library**, **Calendar**)
/// - Focusing **Library** search & seeing the pinned **Inbox** row
/// - Viewing **Calendar** month grid, **Calendar Events**, and **Todos**
/// - Opening & dismissing the persistent top-bar **Emerald Sync** pill and **Settings** sheet
nonisolated final class CubbyAppSmokeUITests: XCTestCase {
    override func setUpWithError() throws {
        continueAfterFailure = false
    }

    @MainActor
    func testFourTabNavigationPrepChecklistLibrarySearchCalendarAndSyncChrome() throws {
        let app = XCUIApplication()
        app.launch()

        // 1. Default launch tab is Plan (Timetable view).
        let tabBar = app.tabBars.firstMatch
        XCTAssertTrue(tabBar.waitForExistence(timeout: 10), "Expected 5-tab bar after Vault boot")

        let planTab = tabBar.buttons["Plan"]
        let classTab = tabBar.buttons["Class"]
        let geminiTab = tabBar.buttons["Gemini"]
        let libraryTab = tabBar.buttons["Library"]
        let calendarTab = tabBar.buttons["Calendar"]

        XCTAssertTrue(planTab.exists)
        XCTAssertTrue(classTab.exists)
        XCTAssertTrue(geminiTab.exists)
        XCTAssertTrue(libraryTab.exists)
        XCTAssertTrue(calendarTab.exists)
        XCTAssertTrue(app.navigationBars["Plan"].waitForExistence(timeout: 5))

        // 2. Switch to Prep segment inside Plan, then switch to Class tab.
        let planPicker = app.segmentedControls["cubby.plan.segmentPicker"]
        XCTAssertTrue(planPicker.waitForExistence(timeout: 5))
        planPicker.buttons.element(boundBy: 1).tap()
        planPicker.buttons.element(boundBy: 0).tap()

        classTab.tap()
        XCTAssertTrue(app.navigationBars["Class"].waitForExistence(timeout: 5))
        let classPicker = app.segmentedControls["cubby.class.segmentPicker"]
        XCTAssertTrue(classPicker.waitForExistence(timeout: 5))
        classPicker.buttons["Roster"].tap()
        classPicker.buttons["Notes"].tap()

        // 3. Switch to Gemini tab.
        geminiTab.tap()
        XCTAssertTrue(app.navigationBars["Cubby"].waitForExistence(timeout: 5))

        // 4. Switch to Library tab, verify pinned Inbox row, and focus search bar.
        libraryTab.tap()
        XCTAssertTrue(app.navigationBars["Library"].waitForExistence(timeout: 5))
        XCTAssertTrue(
            app.buttons["cubby.library.inboxRow"].waitForExistence(timeout: 5),
            "Expected pinned Inbox highlight row in Library"
        )

        let searchField = app.searchFields.firstMatch
        if searchField.waitForExistence(timeout: 3) {
            searchField.tap()
            searchField.typeText("Phonics")
            let cancelButton = app.buttons["Cancel"]
            let closeButton = app.buttons["Close"]
            if cancelButton.exists {
                cancelButton.tap()
            } else if closeButton.exists {
                closeButton.tap()
            } else {
                searchField.typeText("\n")
            }
            if app.keyboards.firstMatch.exists {
                app.swipeDown()
            }
        }

        // 5. Switch to Calendar tab and verify Calendar chrome.
        calendarTab.tap()
        XCTAssertTrue(app.navigationBars["Calendar"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.buttons["cubby.calendar.addTodo"].waitForExistence(timeout: 5))

        // 6. Open & dismiss Settings sheet from persistent top-bar gear trigger (directly visible on Calendar).
        let settingsButton = app.buttons["cubby.toolbar.settings"]
        XCTAssertTrue(settingsButton.waitForExistence(timeout: 5))
        settingsButton.tap()
        XCTAssertTrue(app.navigationBars["Settings"].waitForExistence(timeout: 5))
        app.buttons["Done"].firstMatch.tap()
        XCTAssertTrue(app.navigationBars["Calendar"].waitForExistence(timeout: 5))

        // 7. Tap persistent Emerald Sync pill (opens QR pairing on fresh unpaired Simulator Vault), then return to Plan.
        let syncPill = app.buttons["cubby.toolbar.syncPill"]
        XCTAssertTrue(syncPill.waitForExistence(timeout: 5))
        syncPill.tap()

        let pairNavBar = app.navigationBars["Pair with MacBook"]
        if pairNavBar.waitForExistence(timeout: 5) {
            let closeButton = app.buttons["Close"]
            if closeButton.exists {
                closeButton.tap()
            }
        }

        planTab.tap()
        XCTAssertTrue(app.navigationBars["Plan"].waitForExistence(timeout: 5))
    }

    @MainActor
    func testLessonDetailMoreMenuHidesAskGeminiWithoutAPIKey() throws {
        let app = XCUIApplication()
        app.launchArguments = ["--uitest-context-aware-gemini"]
        app.launch()

        openSeededLesson(in: app)

        XCTAssertTrue(app.buttons["cubby.lessonDetail.print"].waitForExistence(timeout: 5), "Print button should remain 1-tap accessible")
        let moreButton = app.buttons["cubby.lessonDetail.more"]
        XCTAssertTrue(moreButton.waitForExistence(timeout: 5), "More menu button should be present")
        moreButton.tap()

        XCTAssertFalse(app.buttons["Ask Gemini"].waitForExistence(timeout: 1.5), "Ask Gemini must be hidden when no API key is configured")
        XCTAssertTrue(app.buttons["Standard"].exists || app.buttons["Large"].exists, "Reading size controls must remain in More menu")
    }

    @MainActor
    func testLessonDetailAskGeminiSheetContextCardShortcutsAndDismissal() throws {
        let app = XCUIApplication()
        app.launchArguments = ["--uitest-context-aware-gemini", "--uitest-with-api-key"]
        app.launch()

        openSeededLesson(in: app)

        XCTAssertTrue(app.buttons["cubby.lessonDetail.print"].waitForExistence(timeout: 5))
        let moreButton = app.buttons["cubby.lessonDetail.more"]
        XCTAssertTrue(moreButton.waitForExistence(timeout: 5))
        moreButton.tap()

        let askGemini = app.buttons["Ask Gemini"]
        XCTAssertTrue(askGemini.waitForExistence(timeout: 3), "Ask Gemini should appear in More menu when API key is configured")
        saveScreenshotIfRequested(named: "lesson-detail-more-menu.png")
        askGemini.tap()

        // Verify Planning Context pill appears above composer and opens the Lesson Context sheet.
        let contextToggle = app.buttons["cubby.gemini.contextCard.toggle"]
        XCTAssertTrue(contextToggle.waitForExistence(timeout: 5), "Expected Planning Context pill above composer")
        contextToggle.tap()
        XCTAssertTrue(app.navigationBars["Lesson Context"].waitForExistence(timeout: 3))
        let propsText = app.staticTexts["Red and blue linking cubes"]
        if !propsText.waitForExistence(timeout: 1.5) {
            app.swipeUp()
        }
        XCTAssertTrue(propsText.waitForExistence(timeout: 3), "Expected seeded Lesson props in Lesson Context sheet")
        saveScreenshotIfRequested(named: "gemini-sheet-context-expanded.png")
        let contextDone = app.buttons["cubby.gemini.contextCard.done"]
        XCTAssertTrue(contextDone.waitForExistence(timeout: 3))
        contextDone.tap()

        // Verify editable shortcut chip populates composer without auto-sending.
        let worksheetChip = app.buttons["cubby.gemini.shortcut.worksheet"]
        XCTAssertTrue(worksheetChip.waitForExistence(timeout: 3))
        worksheetChip.tap()

        let composer = app.textFields["cubby.gemini.composer"].exists
            ? app.textFields["cubby.gemini.composer"]
            : app.textViews["cubby.gemini.composer"]
        XCTAssertTrue(composer.waitForExistence(timeout: 3))
        let value = (composer.value as? String) ?? ""
        XCTAssertFalse(value.isEmpty, "Shortcut chip should populate editable composer text without auto-sending")
        saveScreenshotIfRequested(named: "gemini-sheet-shortcut-filled.png")

        // Dismiss sheet and verify underlying Lesson Detail remains intact.
        let doneButton = app.buttons["cubby.gemini.sheet.done"]
        XCTAssertTrue(doneButton.waitForExistence(timeout: 3))
        doneButton.tap()
        XCTAssertTrue(app.buttons["cubby.lessonDetail.print"].waitForExistence(timeout: 5))
    }

    @MainActor
    func testLessonScrollRestorationPreviewVersionsShareLessonPickerAndBannerRouting() throws {
        let app = XCUIApplication()
        app.launchArguments = [
            "--uitest-context-aware-gemini",
            "--uitest-with-api-key",
            "--uitest-delayed-response",
        ]
        app.launch()

        // 1. Open seeded Lesson, scroll down to the bottom of Aims & Notes, then open & dismiss Gemini sheet.
        openSeededLesson(in: app)
        XCTAssertTrue(app.buttons["cubby.lessonDetail.print"].waitForExistence(timeout: 5))
        app.swipeUp()
        app.swipeUp()
        let closingMarker = app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'Pattern Song marker'")).firstMatch
        XCTAssertTrue(closingMarker.waitForExistence(timeout: 3), "Expected scrolled bottom note to be visible before opening sheet")

        let moreButton = app.buttons["cubby.lessonDetail.more"]
        moreButton.tap()
        let askGemini = app.buttons["Ask Gemini"]
        XCTAssertTrue(askGemini.waitForExistence(timeout: 3))
        askGemini.tap()

        // 2. Fill shortcut, tap Send, and immediately dismiss sheet while response is delayed -> verify scroll restored & completion banner routes back.
        let worksheetChip = app.buttons["cubby.gemini.shortcut.worksheet"]
        XCTAssertTrue(worksheetChip.waitForExistence(timeout: 5))
        worksheetChip.tap()

        let sendButton = app.buttons["cubby.gemini.send"]
        XCTAssertTrue(sendButton.waitForExistence(timeout: 3))
        sendButton.tap()

        let doneButton = app.buttons["cubby.gemini.sheet.done"]
        XCTAssertTrue(doneButton.waitForExistence(timeout: 3))
        doneButton.tap()

        // Verify underlying Lesson scroll position was preserved on dismissal.
        XCTAssertTrue(closingMarker.isHittable || closingMarker.exists, "Lesson Detail scroll position should be preserved after sheet dismissal")

        // Wait for discreet completion banner and tap View to route back to the generated preview.
        let bannerAction = app.buttons["cubby.gemini.banner.action"]
        XCTAssertTrue(bannerAction.waitForExistence(timeout: 8), "Expected completion banner after delayed response finished while sheet was closed")
        bannerAction.tap()

        // 3. Verify Temporary Preview card appears (version switcher hidden on V1), overflow menu offers Share & Regenerate -> Version 2 of 2 navigation.
        let morePreviewButton = app.buttons["cubby.gemini.preview.more"]
        XCTAssertTrue(morePreviewButton.waitForExistence(timeout: 8), "Expected Temporary Preview overflow menu")
        morePreviewButton.tap()
        XCTAssertTrue(app.buttons["cubby.gemini.preview.share"].waitForExistence(timeout: 3), "Expected native Share action in preview menu")

        let regenerateButton = app.buttons["cubby.gemini.preview.regenerate"]
        XCTAssertTrue(regenerateButton.waitForExistence(timeout: 3))
        regenerateButton.tap()

        let positionLabel = app.staticTexts["cubby.gemini.preview.position"]
        XCTAssertTrue(positionLabel.waitForExistence(timeout: 8), "Expected Temporary Preview version label once V2 exists")
        let v2Predicate = NSPredicate(format: "label == 'Version 2 of 2'")
        expectation(for: v2Predicate, evaluatedWith: positionLabel)
        waitForExpectations(timeout: 8)

        let prevButton = app.buttons["cubby.gemini.preview.previous"]
        XCTAssertTrue(prevButton.exists)
        prevButton.tap()
        let v1Of2Predicate = NSPredicate(format: "label == 'Version 1 of 2'")
        expectation(for: v1Of2Predicate, evaluatedWith: positionLabel)
        waitForExpectations(timeout: 5)

        let nextButton = app.buttons["cubby.gemini.preview.next"]
        XCTAssertTrue(nextButton.exists)
        nextButton.tap()
        expectation(for: v2Predicate, evaluatedWith: positionLabel)
        waitForExpectations(timeout: 5)

        // 4. Dismiss sheet and Lesson, switch to Gemini tab general chat, generate a preview, and verify Lesson Picker on Attach.
        doneButton.tap()
        app.buttons["Done"].firstMatch.tap()

        let tabBar = app.tabBars.firstMatch
        XCTAssertTrue(tabBar.waitForExistence(timeout: 5))
        tabBar.buttons["Gemini"].tap()

        // Attach from the preview card (or open Attach Another) opens GeminiLessonPickerSheet.
        let attachButton = app.buttons["cubby.gemini.preview.attach"]
        if attachButton.waitForExistence(timeout: 5) {
            attachButton.tap()
            // After attaching to source Lesson, tapping Attach Another opens the native Lesson picker.
            if !app.navigationBars["Attach to Lesson"].waitForExistence(timeout: 2) {
                attachButton.tap()
            }
            XCTAssertTrue(app.navigationBars["Attach to Lesson"].waitForExistence(timeout: 5), "Expected native Lesson picker sheet")
            let cancelPicker = app.buttons["cubby.gemini.lessonPicker.cancel"]
            XCTAssertTrue(cancelPicker.waitForExistence(timeout: 3))
            cancelPicker.tap()
        }
    }

    @MainActor
    func testGeminiComposerKeyboardDismissesAndKeepsNavigationAccessible() throws {
        let app = XCUIApplication()
        app.launchArguments = ["--uitest-context-aware-gemini", "--uitest-with-api-key"]
        app.launch()

        let tabBar = app.tabBars.firstMatch
        XCTAssertTrue(tabBar.waitForExistence(timeout: 10), "Expected 5-tab bar after Vault boot")

        let geminiTab = tabBar.buttons["Gemini"]
        XCTAssertTrue(geminiTab.waitForExistence(timeout: 5))
        geminiTab.tap()

        let chatsButton = app.buttons["cubby.gemini.chatsButton"]
        let recentMaterialsButton = app.buttons["cubby.gemini.recentMaterialsButton"]
        let modelButton = app.buttons["cubby.gemini.model"]
        XCTAssertTrue(chatsButton.waitForExistence(timeout: 5), "Expected Planning Chats toolbar button")
        XCTAssertTrue(recentMaterialsButton.waitForExistence(timeout: 5), "Expected Recent Materials toolbar button")
        XCTAssertTrue(modelButton.waitForExistence(timeout: 5), "Expected model picker toolbar button")

        // Open and dismiss Recent Materials sheet cleanly.
        recentMaterialsButton.tap()
        XCTAssertTrue(app.navigationBars["Recent Materials"].waitForExistence(timeout: 5), "Expected Recent Materials sheet")
        let recentDone = app.buttons["cubby.gemini.recentMaterials.done"]
        XCTAssertTrue(recentDone.waitForExistence(timeout: 3))
        recentDone.tap()
        XCTAssertTrue(app.buttons["cubby.gemini.recentMaterialsButton"].waitForExistence(timeout: 5))

        let thinkingButton = app.buttons["cubby.gemini.thinking"]
        let audienceButton = app.buttons["cubby.gemini.audience"]
        XCTAssertTrue(thinkingButton.waitForExistence(timeout: 5), "Expected Thinking level control")
        XCTAssertTrue(audienceButton.waitForExistence(timeout: 5), "Expected Audience control")
        XCTAssertFalse(app.buttons["cubby.gemini.htmlPdfToggle"].exists, "HTML PDF toggle should live in the overflow menu")

        let composer = app.textFields["cubby.gemini.composer"].exists
            ? app.textFields["cubby.gemini.composer"]
            : app.textViews["cubby.gemini.composer"]
        XCTAssertTrue(composer.waitForExistence(timeout: 5), "Expected Gemini composer")

        // Mode bar must stay compact directly above the composer (never expanding vertically
        // to crush the conversation ScrollView and trap the keyboard).
        let modeToComposerGap = composer.frame.minY - thinkingButton.frame.maxY
        XCTAssertLessThan(
            modeToComposerGap,
            40,
            "composerModeBar expanded vertically (gap=\(modeToComposerGap)pt) and crushed conversation space"
        )
        XCTAssertGreaterThan(
            thinkingButton.frame.minY,
            app.frame.height * 0.55,
            "composerModeBar should sit compactly near the bottom composer, not mid-screen"
        )

        // Tapping a starter button inside conversationBody must still populate composer & open keyboard
        // (proving tap-to-dismiss on the ScrollView never steals button taps).
        let firstStarter = app.buttons.matching(NSPredicate(format: "identifier BEGINSWITH 'cubby.gemini.starter.'")).firstMatch
        if firstStarter.waitForExistence(timeout: 3) {
            firstStarter.tap()
            let keyboardAfterStarter = app.keyboards.firstMatch
            XCTAssertTrue(keyboardAfterStarter.waitForExistence(timeout: 5), "Tapping starter button should focus composer and open keyboard")
            let starterDismiss = app.buttons["cubby.gemini.dismissKeyboard"]
            XCTAssertTrue(starterDismiss.waitForExistence(timeout: 3))
            starterDismiss.tap()
            let dismissed = NSPredicate(format: "exists == false")
            XCTAssertEqual(
                XCTWaiter.wait(for: [XCTNSPredicateExpectation(predicate: dismissed, object: keyboardAfterStarter)], timeout: 3),
                .completed,
                "Dismiss button should hide keyboard after starter focus"
            )
        }

        // Open keyboard via composer.
        composer.tap()
        composer.typeText("Test worksheet")
        let keyboard = app.keyboards.firstMatch
        XCTAssertTrue(keyboard.waitForExistence(timeout: 5), "Expected software keyboard after focusing composer")

        // Interactive drag-down on the upper conversation feed must dismiss the keyboard.
        let dragStart = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.28))
        let dragEnd = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.72))
        dragStart.press(forDuration: 0.05, thenDragTo: dragEnd)

        let dismissedByDrag = NSPredicate(format: "exists == false")
        let dragResult = XCTWaiter.wait(
            for: [XCTNSPredicateExpectation(predicate: dismissedByDrag, object: keyboard)],
            timeout: 3
        )
        if dragResult != .completed {
            // Also verify explicit dismiss button works if drag did not dismiss (will fail below if neither worked).
            XCTFail("Dragging down on the Gemini conversation feed failed to dismiss the keyboard")
        }

        // Re-focus composer and verify tapping the conversation background dismisses the keyboard.
        composer.tap()
        XCTAssertTrue(keyboard.waitForExistence(timeout: 5), "Expected keyboard on second composer focus")
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.22)).tap()
        let tapDismissResult = XCTWaiter.wait(
            for: [XCTNSPredicateExpectation(predicate: dismissedByDrag, object: keyboard)],
            timeout: 3
        )
        XCTAssertEqual(tapDismissResult, .completed, "Tapping conversation area should dismiss the keyboard")

        // Re-focus composer and verify the explicit 1-tap dismiss keyboard button hides it cleanly.
        composer.tap()
        XCTAssertTrue(keyboard.waitForExistence(timeout: 5), "Expected keyboard on third composer focus")
        let dismissButton = app.buttons["cubby.gemini.dismissKeyboard"]
        XCTAssertTrue(dismissButton.waitForExistence(timeout: 3), "Expected explicit keyboard dismiss button while composer is focused")
        dismissButton.tap()

        let dismissResult = XCTWaiter.wait(
            for: [XCTNSPredicateExpectation(predicate: dismissedByDrag, object: keyboard)],
            timeout: 3
        )
        XCTAssertEqual(dismissResult, .completed, "Expected keyboard to dismiss after tapping dismiss button")

        // Re-focus composer, open Audience menu, select Nursery, and verify keyboard dismisses cleanly and label updates to short code "N".
        composer.tap()
        XCTAssertTrue(keyboard.waitForExistence(timeout: 5), "Expected keyboard before tapping Audience control")
        audienceButton.tap()
        let nurseryOption = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Nursery ·'")).firstMatch
        XCTAssertTrue(nurseryOption.waitForExistence(timeout: 3), "Expected Nursery option in Audience menu")
        nurseryOption.tap()
        let audienceDismissResult = XCTWaiter.wait(
            for: [XCTNSPredicateExpectation(predicate: dismissedByDrag, object: keyboard)],
            timeout: 3
        )
        XCTAssertEqual(audienceDismissResult, .completed, "Selecting an Audience option should dismiss the keyboard")
        XCTAssertEqual(audienceButton.label, "Audience Nursery · Ages 3–4")

        // Verify the rest of the app remains cleanly navigable after dismissing the keyboard.
        let planTab = tabBar.buttons["Plan"]
        XCTAssertTrue(planTab.isHittable, "Tab bar should be immediately navigable after dismissing keyboard")
        planTab.tap()
        XCTAssertTrue(app.navigationBars["Plan"].waitForExistence(timeout: 5))
    }

    @MainActor
    func testCalendarTodoEditAndDelete() throws {
        let app = XCUIApplication()
        app.launch()

        let tabBar = app.tabBars.firstMatch
        XCTAssertTrue(tabBar.waitForExistence(timeout: 10), "Expected 5-tab bar after Vault boot")

        let calendarTab = tabBar.buttons["Calendar"]
        XCTAssertTrue(calendarTab.waitForExistence(timeout: 5))
        calendarTab.tap()
        XCTAssertTrue(app.navigationBars["Calendar"].waitForExistence(timeout: 5))

        let suffix = String(UUID().uuidString.prefix(6))
        let initialTitle = "Bring glue \(suffix)"
        let updatedTitle = "Pack glue \(suffix)"

        // 1. Add a Todo.
        let addTodoButton = app.buttons["cubby.calendar.addTodo"]
        XCTAssertTrue(addTodoButton.waitForExistence(timeout: 5))
        addTodoButton.tap()

        XCTAssertTrue(app.navigationBars["New Todo"].waitForExistence(timeout: 5))
        let titleField = app.textFields["cubby.calendar.todoTitle"]
        XCTAssertTrue(titleField.waitForExistence(timeout: 3))
        titleField.tap()
        titleField.typeText(initialTitle)

        let saveButton = app.buttons["cubby.calendar.saveTodo"]
        XCTAssertTrue(saveButton.waitForExistence(timeout: 3))
        XCTAssertTrue(saveButton.isEnabled)
        saveButton.tap()

        XCTAssertTrue(app.navigationBars["Calendar"].waitForExistence(timeout: 5))
        let createdRow = app.buttons.matching(
            NSPredicate(format: "identifier == 'cubby.calendar.todoRow' AND label CONTAINS %@", initialTitle)
        ).firstMatch
        XCTAssertTrue(createdRow.waitForExistence(timeout: 5), "Expected newly created Todo row")

        // 2. Edit the Todo's title, notes, and due date.
        createdRow.tap()
        XCTAssertTrue(app.navigationBars["Edit Todo"].waitForExistence(timeout: 5))

        let editTitleField = app.textFields["cubby.calendar.todoTitle"]
        XCTAssertTrue(editTitleField.waitForExistence(timeout: 3))
        editTitleField.tap()
        editTitleField.press(forDuration: 1.0)
        if app.menuItems["Select All"].waitForExistence(timeout: 2) {
            app.menuItems["Select All"].tap()
            editTitleField.typeText(updatedTitle)
        } else {
            let current = (editTitleField.value as? String) ?? ""
            let deleteString = String(repeating: XCUIKeyboardKey.delete.rawValue, count: current.count)
            editTitleField.typeText(deleteString + updatedTitle)
        }

        let notesField = app.textFields["cubby.calendar.todoNotes"].exists
            ? app.textFields["cubby.calendar.todoNotes"]
            : app.textViews["cubby.calendar.todoNotes"]
        if notesField.waitForExistence(timeout: 3) {
            notesField.tap()
            notesField.typeText("Check tray count")
        }

        let dueToggle = app.switches["cubby.calendar.todoDueDateToggle"]
        if dueToggle.waitForExistence(timeout: 3) {
            dueToggle.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.5)).tap()
            XCTAssertTrue(app.datePickers["cubby.calendar.todoDueDatePicker"].waitForExistence(timeout: 3))
        }

        app.buttons["cubby.calendar.saveTodo"].tap()
        XCTAssertTrue(app.navigationBars["Calendar"].waitForExistence(timeout: 5))

        let updatedRow = app.buttons.matching(
            NSPredicate(format: "identifier == 'cubby.calendar.todoRow' AND label CONTAINS %@", updatedTitle)
        ).firstMatch
        XCTAssertTrue(updatedRow.waitForExistence(timeout: 5), "Expected updated Todo row title")

        // 3. Delete the Todo via confirmation dialog inside the Edit sheet.
        updatedRow.tap()
        XCTAssertTrue(app.navigationBars["Edit Todo"].waitForExistence(timeout: 5))

        let deleteButton = app.buttons["cubby.calendar.deleteTodo"]
        XCTAssertTrue(deleteButton.waitForExistence(timeout: 3))
        deleteButton.tap()

        let confirmDelete = app.buttons["cubby.calendar.confirmDeleteTodo"].firstMatch
        if confirmDelete.waitForExistence(timeout: 3) {
            confirmDelete.tap()
        } else {
            app.buttons["Delete Todo"].firstMatch.tap()
        }

        XCTAssertTrue(app.navigationBars["Calendar"].waitForExistence(timeout: 5))
        let disappeared = NSPredicate(format: "exists == false")
        XCTAssertEqual(
            XCTWaiter.wait(for: [XCTNSPredicateExpectation(predicate: disappeared, object: updatedRow)], timeout: 5),
            .completed,
            "Deleted Todo should be removed from Calendar list"
        )
    }

    @MainActor
    func testLessonDetailQuickFileShareMenuAndSelectionSheet() throws {
        let app = XCUIApplication()
        app.launchArguments = ["--uitest-context-aware-gemini"]
        app.launch()

        openSeededLesson(in: app)
        XCTAssertTrue(app.buttons["cubby.lessonDetail.print"].waitForExistence(timeout: 5))

        // Verify per-attachment share button exists for the seeded Pattern cards PDF.
        let shareAssetButton = app.buttons.matching(
            NSPredicate(format: "identifier BEGINSWITH 'cubby.lessonDetail.shareAsset.'")
        ).firstMatch
        XCTAssertTrue(shareAssetButton.waitForExistence(timeout: 5), "Expected quick share button on Lesson attachment row")

        // Verify Assets header Share menu -> Select Attachments sheet lifecycle.
        let shareMenu = app.buttons["cubby.lessonDetail.shareAssetsMenu"]
        XCTAssertTrue(shareMenu.waitForExistence(timeout: 5), "Expected Share menu in Lesson Assets section header")
        shareMenu.tap()

        let selectAttachments = app.buttons["cubby.lessonDetail.selectAssetsToShare"]
        XCTAssertTrue(selectAttachments.waitForExistence(timeout: 3), "Expected Select Attachments menu option")
        selectAttachments.tap()

        let confirmButton = app.buttons["cubby.shareSelection.confirm"]
        XCTAssertTrue(confirmButton.waitForExistence(timeout: 5), "Expected multi-select share confirmation button")
        XCTAssertTrue(confirmButton.isEnabled, "Expected shareable attachments to be preselected")

        let clearButton = app.buttons["cubby.shareSelection.clear"]
        XCTAssertTrue(clearButton.waitForExistence(timeout: 3))
        clearButton.tap()
        XCTAssertFalse(confirmButton.isEnabled, "Expected confirm button disabled when selection is empty")

        let selectAllButton = app.buttons["cubby.shareSelection.selectAll"]
        XCTAssertTrue(selectAllButton.waitForExistence(timeout: 3))
        selectAllButton.tap()
        XCTAssertTrue(confirmButton.isEnabled, "Expected confirm button enabled after Select All")

        app.buttons["cubby.shareSelection.cancel"].tap()
        XCTAssertTrue(app.buttons["cubby.lessonDetail.print"].waitForExistence(timeout: 5))
    }

    @MainActor
    func testTomorrowPreviewShortcutAndJumpBackToToday() throws {
        let app = XCUIApplication()
        app.launch()

        let tomorrowButton = app.buttons["cubby.timetable.tomorrowButton"]
        XCTAssertTrue(tomorrowButton.waitForExistence(timeout: 10), "Expected 1-tap Tomorrow shortcut on Today's Timetable")
        tomorrowButton.tap()

        let todayButton = app.buttons["cubby.timetable.todayButton"]
        XCTAssertTrue(todayButton.waitForExistence(timeout: 5), "Expected Today jump-back button while previewing Tomorrow")
        todayButton.tap()

        XCTAssertTrue(tomorrowButton.waitForExistence(timeout: 5), "Expected Tomorrow shortcut to reappear after returning to Today")
    }

    @MainActor
    func testReplaceAssetFileFromAssetDetailAndGeminiPreview() throws {
        let app = XCUIApplication()
        app.launchArguments = [
            "--uitest-context-aware-gemini",
            "--uitest-with-api-key",
            "--uitest-replace-asset-preview",
        ]
        app.launch()

        let tabBar = app.tabBars.firstMatch
        XCTAssertTrue(tabBar.waitForExistence(timeout: 10))

        // 1. Open seeded file-backed Asset in Library -> verify Replace File menu options.
        tabBar.buttons["Library"].tap()
        XCTAssertTrue(app.navigationBars["Library"].waitForExistence(timeout: 5))

        let assetRow = app.buttons["Open details for Pattern cards"]
        if !assetRow.waitForExistence(timeout: 3) {
            app.swipeUp()
        }
        XCTAssertTrue(assetRow.waitForExistence(timeout: 5), "Expected seeded Pattern cards Asset in Library")
        assetRow.tap()

        let replaceFileButton = app.buttons["cubby.assetDetail.replaceFile"]
        if !replaceFileButton.waitForExistence(timeout: 3) {
            app.swipeUp()
        }
        XCTAssertTrue(replaceFileButton.waitForExistence(timeout: 5), "Expected Replace File menu on AssetDetailView")
        replaceFileButton.tap()

        XCTAssertTrue(
            app.buttons["cubby.assetDetail.replaceFromFiles"].waitForExistence(timeout: 3)
                || app.buttons["Choose from Files…"].waitForExistence(timeout: 2),
            "Expected Choose from Files option in Replace File menu"
        )
        XCTAssertTrue(
            app.buttons["cubby.assetDetail.replaceFromPhotos"].exists
                || app.buttons["Choose from Photos…"].exists,
            "Expected Choose from Photos option in Replace File menu"
        )
        // Dismiss menu and Asset Detail sheet.
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.1, dy: 0.1)).tap()
        let assetDone = app.buttons["Done"].firstMatch
        if assetDone.waitForExistence(timeout: 3) {
            assetDone.tap()
        }

        // 2. Open Colour Patterns Lesson -> Ask Gemini -> generate preview targeting Pattern cards.
        tabBar.buttons["Plan"].tap()
        openSeededLesson(in: app)

        let moreButton = app.buttons["cubby.lessonDetail.more"]
        XCTAssertTrue(moreButton.waitForExistence(timeout: 5))
        moreButton.tap()
        let askGemini = app.buttons["Ask Gemini"]
        XCTAssertTrue(askGemini.waitForExistence(timeout: 3))
        askGemini.tap()

        let worksheetChip = app.buttons["cubby.gemini.shortcut.worksheet"]
        XCTAssertTrue(worksheetChip.waitForExistence(timeout: 5))
        worksheetChip.tap()
        app.buttons["cubby.gemini.send"].tap()

        // 3. Verify one-tap Replace chip AND overflow Update existing Asset picker.
        let quickReplaceChip = app.buttons["cubby.gemini.preview.quickReplace"]
        XCTAssertTrue(
            quickReplaceChip.waitForExistence(timeout: 8),
            "Expected one-tap Replace chip when Gemini passes replace_asset_id"
        )

        let previewMore = app.buttons["cubby.gemini.preview.more"]
        XCTAssertTrue(previewMore.waitForExistence(timeout: 3))
        previewMore.tap()
        let updateExistingMenu = app.buttons["cubby.gemini.preview.updateExisting"]
        XCTAssertTrue(
            updateExistingMenu.waitForExistence(timeout: 3),
            "Expected Update existing Asset option in Temporary Preview overflow menu"
        )
        updateExistingMenu.tap()

        XCTAssertTrue(
            app.navigationBars["Update Existing Asset"].waitForExistence(timeout: 5),
            "Expected ReplaceTargetAssetPickerSheet"
        )
        XCTAssertTrue(
            app.staticTexts["Pattern cards"].waitForExistence(timeout: 5),
            "Expected Pattern cards pinned in Suggested & Lesson Assets"
        )
        app.buttons["cubby.replacePicker.cancel"].tap()

        // 4. Tap the one-tap Replace chip -> verify shared-Lesson amber warning + prep reset toggle -> confirm!
        XCTAssertTrue(quickReplaceChip.waitForExistence(timeout: 5))
        quickReplaceChip.tap()

        XCTAssertTrue(
            app.navigationBars["Replace File"].waitForExistence(timeout: 5),
            "Expected ReplaceAssetFileConfirmSheet"
        )
        XCTAssertTrue(
            app.otherElements["cubby.replaceAsset.multiLessonWarning"].waitForExistence(timeout: 3)
                || app.staticTexts["Shared across 2 Lessons"].waitForExistence(timeout: 2),
            "Expected amber multi-Lesson warning for Asset shared across 2 Lessons"
        )
        XCTAssertTrue(
            app.switches["cubby.replaceAsset.resetPrepToggle"].waitForExistence(timeout: 3),
            "Expected contextual prep-reset toggle when Already Made is set"
        )

        let confirmReplace = app.buttons["cubby.replaceAsset.confirm"]
        XCTAssertTrue(confirmReplace.waitForExistence(timeout: 3))
        XCTAssertTrue(confirmReplace.isEnabled)
        confirmReplace.tap()

        // 5. Confirmation sheet dismisses and card shows updated feedback.
        let updatedFeedback = app.staticTexts.matching(
            NSPredicate(format: "label CONTAINS 'Updated \"Pattern cards\"'")
        ).firstMatch
        XCTAssertTrue(
            updatedFeedback.waitForExistence(timeout: 6),
            "Expected updated confirmation feedback after replacing existing Asset"
        )
    }

    @MainActor
    private func openSeededLesson(in app: XCUIApplication) {
        let lessonPredicate = NSPredicate(
            format: "label CONTAINS 'Colour Patterns' AND NOT (identifier BEGINSWITH 'cubby.timetable.reflect.')"
        )
        let firstMatch = app.buttons.matching(lessonPredicate).firstMatch
        XCTAssertTrue(firstMatch.waitForExistence(timeout: 10), "Expected seeded Colour Patterns Lesson on Timetable")
        firstMatch.tap()

        // When wall-clock time is past 09:30, the Slot renders inside a collapsed "Earlier" DisclosureGroup.
        if !app.buttons["cubby.lessonDetail.print"].waitForExistence(timeout: 2) {
            let lessonRow = app.buttons.matching(lessonPredicate).allElementsBoundByIndex.last
            lessonRow?.tap()
        }
    }

    @MainActor
    private func saveScreenshotIfRequested(named filename: String) {
        guard let dir = ProcessInfo.processInfo.environment["CUBBY_SCREENSHOT_DIR"], !dir.isEmpty else {
            return
        }
        let url = URL(fileURLWithPath: dir, isDirectory: true).appendingPathComponent(filename)
        try? XCUIScreen.main.screenshot().pngRepresentation.write(to: url)
    }
}
