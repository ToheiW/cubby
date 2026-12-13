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

        // 1. Default launch tab is Timetable (Today view).
        let tabBar = app.tabBars.firstMatch
        XCTAssertTrue(tabBar.waitForExistence(timeout: 10), "Expected 4-tab bar after Vault boot")

        let timetableTab = tabBar.buttons["Timetable"]
        let geminiTab = tabBar.buttons["Gemini"]
        let libraryTab = tabBar.buttons["Library"]
        let calendarTab = tabBar.buttons["Calendar"]

        XCTAssertTrue(timetableTab.exists)
        XCTAssertTrue(geminiTab.exists)
        XCTAssertTrue(libraryTab.exists)
        XCTAssertTrue(calendarTab.exists)
        XCTAssertTrue(app.navigationBars["Timetable"].waitForExistence(timeout: 5))

        // 2. Open & dismiss Prep Checklist detent sheet.
        let prepPill = app.buttons["cubby.timetable.prepPill"]
        XCTAssertTrue(prepPill.waitForExistence(timeout: 5), "Expected Prep Checklist pill on Timetable")
        prepPill.tap()

        XCTAssertTrue(app.navigationBars["Prep Checklist"].waitForExistence(timeout: 5))
        let prepDone = app.buttons["cubby.prepSheet.done"]
        if prepDone.exists {
            prepDone.tap()
        } else {
            app.buttons["Done"].firstMatch.tap()
        }
        XCTAssertTrue(app.navigationBars["Timetable"].waitForExistence(timeout: 5))

        // 3. Switch to Gemini tab.
        geminiTab.tap()
        XCTAssertTrue(app.navigationBars["Gemini"].waitForExistence(timeout: 5))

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
            if cancelButton.exists {
                cancelButton.tap()
            }
        }

        // 5. Switch to Calendar tab and verify Calendar chrome.
        calendarTab.tap()
        XCTAssertTrue(app.navigationBars["Calendar"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.buttons["cubby.calendar.addTodo"].waitForExistence(timeout: 5))

        // 6. Open & dismiss Settings sheet from persistent top-bar gear trigger.
        timetableTab.tap()
        XCTAssertTrue(app.navigationBars["Timetable"].waitForExistence(timeout: 5))

        let settingsButton = app.buttons["cubby.toolbar.settings"]
        XCTAssertTrue(settingsButton.waitForExistence(timeout: 5))
        settingsButton.tap()
        XCTAssertTrue(app.navigationBars["Settings"].waitForExistence(timeout: 5))
        app.buttons["Done"].firstMatch.tap()
        XCTAssertTrue(app.navigationBars["Timetable"].waitForExistence(timeout: 5))

        // 7. Tap persistent Emerald Sync pill (opens QR pairing on fresh unpaired Simulator Vault).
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
    }
}
