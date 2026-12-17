import CubbyAppCore
import CubbyClient
import Foundation
import SQLite3
import Testing

@MainActor
@Suite("ClassStore & Classroom Hub Tests")
struct ClassStoreTests {
    @Test("Silent active-Class loading, first-run creation, and multi-Class switching")
    func silentActiveClassLoadingAndMultiClassSwitching() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-class-silent")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)
        let store = ClassStore(client: client, todayOverride: "2026-04-20")

        await store.load()
        #expect(store.hasNoClasses)
        #expect(!store.hasMultipleActiveClasses)
        #expect(store.selectedClass == nil)
        #expect(store.unsortedBadgeCount == 0)

        try await store.createInitialClass(
            name: "K2 Bears",
            academicYear: "2025-2026",
            initialStudentNames: ["Maya Chen", "Leo Park"]
        )

        #expect(!store.hasNoClasses)
        #expect(!store.hasMultipleActiveClasses)
        #expect(store.selectedClass?.name == "K2 Bears")
        #expect(store.students.count == 2)

        // Adding a second active Class reveals multi-class switching.
        let secondClass = try await client.createClass(
            CreateMobileClassInput(
                name: "K1 Sunbeams",
                academicYear: "2025-2026",
                coverageRadarTarget: 3,
                initialStudentNames: ["Zoe Lin"]
            )
        )
        await store.refresh()
        #expect(store.hasMultipleActiveClasses)
        #expect(store.activeClasses.count == 2)

        await store.selectClass(id: secondClass.id)
        #expect(store.selectedClass?.id == secondClass.id)
        #expect(store.students.map(\.shortName) == ["Zoe"])
    }

    @Test("Coverage Radar surfaces under-target students first using open reporting windows")
    func coverageRadarOpenWindowOrderingAndPrefill() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-class-radar")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)
        let created = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Owls",
                academicYear: nil,
                coverageRadarTarget: 2,
                initialStudentNames: ["Maya Chen", "Leo Park", "Zoe Lin"]
            )
        )

        let store = ClassStore(client: client, todayOverride: "2026-04-20")
        await store.load()

        let maya = try #require(store.students.first(where: { $0.shortName == "Maya" }))
        let leo = try #require(store.students.first(where: { $0.shortName == "Leo" }))
        let zoe = try #require(store.students.first(where: { $0.shortName == "Zoe" }))

        // Seed a prior Monthly Report for Maya ending 2026-04-10 (so open window starts 2026-04-11).
        try seedMonthlyReportSQLite(
            vaultURL: tempDir.url,
            id: "rep-maya-march",
            classId: created.id,
            studentId: maya.id,
            periodStart: "2026-03-11",
            periodEnd: "2026-04-10",
            periodLabel: "March 2026",
            status: "done",
            draftText: "### Overview\nMaya had a great March."
        )
        try await client.reloadVault()

        // Maya: 1 old note before report cutoff (ignored) + 1 note after cutoff -> 1/2 (below target)
        _ = try await client.createObservation(
            CreateMobileObservationInput(
                classId: created.id,
                rawText: "Before report cutoff.",
                studentIds: [maya.id],
                domainIds: [],
                isQuote: false,
                isMilestone: false,
                starred: false,
                contextText: nil,
                observedAt: "2026-04-05T09:00:00Z"
            )
        )
        _ = try await client.createObservation(
            CreateMobileObservationInput(
                classId: created.id,
                rawText: "Built a tall block tower.",
                studentIds: [maya.id],
                domainIds: [],
                isQuote: false,
                isMilestone: false,
                starred: false,
                contextText: nil,
                observedAt: "2026-04-14T10:00:00Z"
            )
        )
        // Zoe: 2 observations in window -> 2/2 (on target)
        for ts in ["2026-04-15T10:00:00Z", "2026-04-18T11:00:00Z"] {
            _ = try await client.createObservation(
                CreateMobileObservationInput(
                    classId: created.id,
                    rawText: "Read picture book independently.",
                    studentIds: [zoe.id],
                    domainIds: [],
                    isQuote: false,
                    isMilestone: false,
                    starred: false,
                    contextText: nil,
                    observedAt: ts
                )
            )
        }
        // Leo: 0 observations -> 0/2 (most under-target)

        await store.refresh()
        #expect(store.coverageRadar.map(\.studentId) == [leo.id, maya.id, zoe.id])
        #expect(store.coverageRadar[0].belowTarget)
        #expect(store.coverageRadar[0].observationCount == 0)
        #expect(store.coverageRadar[1].belowTarget)
        #expect(store.coverageRadar[1].observationCount == 1)
        #expect(store.coverageRadar[1].windowStartDate == "2026-04-11")
        #expect(!store.coverageRadar[2].belowTarget)
        #expect(store.coverageRadar[2].observationCount == 2)

        // Tap chip prefills @Name
        await store.prefillForStudent(leo.mentionLabel)
        #expect(store.draftText == "@Leo ")
        #expect(store.pendingComposerFocus)
        #expect(store.consumePendingComposerFocus())
        #expect(!store.pendingComposerFocus)
    }

    @Test("Rust-backed quick capture handles autocomplete, inline disambiguation, flags, edit, and delete")
    func quickCaptureDisambiguationAndObservationCrud() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-class-capture")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)
        _ = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Foxes",
                academicYear: nil,
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen", "Mason Lee"]
            )
        )

        let store = ClassStore(client: client, todayOverride: "2026-04-20")
        await store.load()

        let maya = try #require(store.students.first(where: { $0.shortName == "Maya" }))
        let socialDomain = try #require(
            store.domains.first(where: { $0.name.localizedCaseInsensitiveCompare("Social") == .orderedSame })
        )

        // Typing ambiguous @Ma triggers autocomplete suggestions and blocks capture until resolved.
        await store.updateDraftText("@Ma shared crayons #Social")
        #expect(store.hasBlockingAmbiguities)
        #expect(!store.canSubmitCapture)
        let mention = try #require(store.parseResult?.ambiguousMentions.first)
        #expect(mention.candidates.count == 2)

        let mayaCandidate = try #require(mention.candidates.first(where: { $0.studentId == maya.id }))
        await store.resolveAmbiguousMention(mention, candidate: mayaCandidate)
        #expect(store.draftText == "@Maya shared crayons #Social")
        #expect(!store.hasBlockingAmbiguities)
        #expect(store.canSubmitCapture)

        store.isQuote = true
        store.isMilestone = true
        store.isStarred = true

        let outcome = try await store.submitQuickCapture()
        guard case .createdObservation(let obs, _, _) = outcome else {
            Issue.record("Expected createdObservation outcome")
            return
        }
        #expect(obs.rawText == "shared crayons")
        #expect(obs.studentIds == [maya.id])
        #expect(obs.domainIds == [socialDomain.id])
        #expect(obs.isQuote)
        #expect(obs.isMilestone)
        #expect(obs.starred)
        #expect(store.draftText.isEmpty)
        #expect(store.dayGroupedObservations.count == 1)

        // Edit & delete observation
        let edited = try await store.updateObservation(
            UpdateMobileObservationInput(
                id: obs.id,
                rawText: "Shared crayons kindly with peers.",
                studentIds: nil,
                domainIds: nil,
                isQuote: false,
                isMilestone: true,
                starred: false,
                contextText: "Art table",
                clearContextText: false,
                observedAt: nil
            )
        )
        #expect(edited.rawText == "Shared crayons kindly with peers.")
        #expect(!edited.isQuote)
        #expect(edited.isMilestone)

        try await store.deleteObservation(id: obs.id)
        #expect(store.observations.isEmpty)
    }

    @Test("Unsorted mode brain-dump, badge count, atomic Promote, Dismiss, and Gemini handoff hook")
    func unsortedNotesCapturePromoteDismissAndGeminiHook() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-class-unsorted")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)
        _ = try await client.createClass(
            CreateMobileClassInput(
                name: "K1 Robins",
                academicYear: nil,
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen"]
            )
        )

        let store = ClassStore(client: client, todayOverride: "2026-04-20")
        await store.load()
        let maya = try #require(store.students.first)

        store.isUnsortedMode = true
        await store.updateDraftText("Voice dump: Maya helped tidy up blocks")
        let firstOutcome = try await store.submitQuickCapture()
        guard case .createdUnsortedNote(let firstNote, _, _) = firstOutcome else {
            Issue.record("Expected createdUnsortedNote")
            return
        }

        store.isUnsortedMode = true
        await store.updateDraftText("Scratch reminder about glue sticks")
        let secondOutcome = try await store.submitQuickCapture()
        guard case .createdUnsortedNote(let secondNote, _, _) = secondOutcome else {
            Issue.record("Expected second createdUnsortedNote")
            return
        }

        #expect(store.unsortedBadgeCount == 2)

        // Verify ticket 08 Gemini handoff hook receives waiting notes cleanly.
        var handedOffCount = 0
        store.onRequestTriageWithGemini = { notes in
            handedOffCount = notes.count
        }
        store.requestTriageWithGemini()
        #expect(handedOffCount == 2)

        // Promote first note atomically
        let promoted = try await store.promoteUnsortedNote(
            PromoteMobileUnsortedNoteInput(
                noteId: firstNote.id,
                rawText: "Helped tidy up blocks after free play.",
                studentIds: [maya.id],
                domainIds: [],
                isQuote: false,
                isMilestone: false,
                starred: false,
                contextText: nil,
                observedAt: nil
            )
        )
        #expect(promoted.studentIds == [maya.id])
        #expect(store.unsortedBadgeCount == 1)
        #expect(store.observations.contains(where: { $0.id == promoted.id }))

        // Dismiss second note
        try await store.dismissUnsortedNote(id: secondNote.id)
        #expect(store.unsortedBadgeCount == 0)
    }

    @Test("Student Detail timeline filters All | Quotes | Milestones, resolves local avatar, and exposes read-only reports")
    func studentDetailTimelineFilteringAvatarAndReports() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-class-detail")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)
        let created = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Stars",
                academicYear: nil,
                coverageRadarTarget: 3,
                initialStudentNames: ["Hana Sato"]
            )
        )
        let store = ClassStore(client: client, todayOverride: "2026-04-20")
        await store.load()
        let hana = try #require(store.students.first)

        // Seed synced avatar file on disk + Monthly Report in SQLite
        let avatarRel = "classroom_photos/avatars/\(hana.id)/tok1/hana.png"
        let avatarAbs = tempDir.url.appendingPathComponent(avatarRel)
        try FileManager.default.createDirectory(
            at: avatarAbs.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        try Data([0x89, 0x50, 0x4E, 0x47]).write(to: avatarAbs)
        try setStudentAvatarSQLite(vaultURL: tempDir.url, studentId: hana.id, relativePath: avatarRel)
        try seedMonthlyReportSQLite(
            vaultURL: tempDir.url,
            id: "rep-hana-mar",
            classId: created.id,
            studentId: hana.id,
            periodStart: "2026-03-01",
            periodEnd: "2026-03-31",
            periodLabel: "March 2026",
            status: "done",
            draftText: "### Overview\nHana showed strong curiosity."
        )
        try await client.reloadVault()

        _ = try await client.createObservation(
            CreateMobileObservationInput(
                classId: created.id,
                rawText: "\"I made a caterpillar!\"",
                studentIds: [hana.id],
                domainIds: [],
                isQuote: true,
                isMilestone: false,
                starred: false,
                contextText: nil,
                observedAt: "2026-04-18T10:00:00Z"
            )
        )
        _ = try await client.createObservation(
            CreateMobileObservationInput(
                classId: created.id,
                rawText: "Wrote her full name independently for the first time.",
                studentIds: [hana.id],
                domainIds: [],
                isQuote: false,
                isMilestone: true,
                starred: false,
                contextText: nil,
                observedAt: "2026-04-19T11:00:00Z"
            )
        )

        let timeline = try await store.loadStudentTimeline(studentId: hana.id)
        #expect(timeline.student.avatarLocalPath != nil)
        #expect(FileManager.default.fileExists(atPath: timeline.student.avatarLocalPath ?? ""))
        #expect(StudentObservationFilter.all.filter(timeline.observations).count == 2)
        #expect(StudentObservationFilter.quotes.filter(timeline.observations).count == 1)
        #expect(StudentObservationFilter.milestones.filter(timeline.observations).count == 1)
        #expect(timeline.monthlyReports.count == 1)
        #expect(timeline.monthlyReports[0].periodLabel == "March 2026")
        #expect(timeline.monthlyReports[0].draftText.contains("Hana showed strong curiosity"))
    }

    @Test("CubbyAppEnvironment refreshes ClassStore automatically after SyncStore sync completion")
    func syncTriggeredClassStoreRefresh() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-class-sync-refresh")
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
        let client = try #require(env.client)
        let classStore = try #require(env.classStore)
        let syncStore = try #require(env.syncStore)

        #expect(classStore.hasNoClasses)

        // Simulate a LAN sync writing a new Class and Unsorted Note into the local Vault.
        let created = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Synced",
                academicYear: "2025-2026",
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen"]
            )
        )
        _ = try await client.captureQuickNote(
            CaptureMobileQuickNoteInput(
                classId: created.id,
                rawText: "Synced unsorted note from Mac",
                forceUnsorted: true,
                isQuote: false,
                isMilestone: false,
                starred: false,
                contextText: nil,
                observedAt: "2026-04-20T09:00:00Z"
            )
        )

        // Trigger the exact SyncStore completion callback wired in CubbyAppEnvironment.
        syncStore.onVaultDidSync?()
        await env.refreshAllOpenStores()

        #expect(!classStore.hasNoClasses)
        #expect(classStore.selectedClass?.id == created.id)
        #expect(classStore.unsortedBadgeCount == 1)
    }

    @Test("Synchronous setDraftText, alias-colliding disambiguation, and refreshRevision tracking")
    func synchronousDraftTextAndAliasCollisionDisambiguation() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-class-review-fixes")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)
        let cls = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Bears",
                academicYear: "2025-2026",
                coverageRadarTarget: 3,
                initialStudentNames: ["Leo Anderson", "Leonard Brooks"]
            )
        )
        // Give Leonard Brooks the alias "Leo" so "@Leo" collides with Leo Anderson's short_name
        try executeSQLite(
            vaultURL: tempDir.url,
            sql: "UPDATE students SET short_name = 'Lenny', aliases_json = '[\"Leo\"]' WHERE full_name = 'Leonard Brooks';"
        )

        let store = ClassStore(client: client, todayOverride: "2026-04-20")
        let revBefore = store.refreshRevision
        await store.load()
        #expect(store.refreshRevision > revBefore)

        // Finding 1: setDraftText updates draftText synchronously before async parse finishes
        store.setDraftText("@Leo shared paint #UnknownDomain")
        #expect(store.draftText == "@Leo shared paint #UnknownDomain")

        // Wait for async parse via updateDraftText
        await store.updateDraftText("@Leo shared paint #UnknownDomain")
        #expect(store.hasBlockingAmbiguities)
        #expect(store.parseResult?.unmatchedDomainNames == ["UnknownDomain"])

        let leoA = try #require(store.students.first(where: { $0.fullName == "Leo Anderson" }))
        #expect(leoA.mentionLabel == "Leo Anderson")

        let mention = try #require(store.parseResult?.ambiguousMentions.first)
        let candidate = try #require(mention.candidates.first(where: { $0.studentId == leoA.id }))
        await store.resolveAmbiguousMention(mention, candidate: candidate)
        #expect(store.draftText == "@\"Leo Anderson\" shared paint #UnknownDomain")
        #expect(!store.hasBlockingAmbiguities)
        #expect(cls.id == store.selectedClass?.id)
    }

    @Test("Unsorted mode resets after submit, unmatched tokens recover cleanly, and star toggles inline")
    func unsortedResetUnmatchedTokenRecoveryAndQuickStar() async throws {
        let tempDir = try OperateTestTempDir(prefix: "cubby-class-polish")
        defer { tempDir.cleanup() }

        let client = try await CubbyClient.openOrCreate(at: tempDir.url)
        _ = try await client.createClass(
            CreateMobileClassInput(
                name: "K2 Otters",
                academicYear: nil,
                coverageRadarTarget: 3,
                initialStudentNames: ["Maya Chen", "Leo Park"]
            )
        )

        let store = ClassStore(client: client, todayOverride: "2026-04-20")
        await store.load()
        let maya = try #require(store.students.first(where: { $0.shortName == "Maya" }))

        // Submitting in Unsorted mode resets isUnsortedMode so the next Observation isn't misrouted.
        store.isUnsortedMode = true
        await store.updateDraftText("Quick hallway reminder")
        _ = try await store.submitQuickCapture()
        #expect(!store.isUnsortedMode)
        #expect(store.unsortedBadgeCount == 1)

        // Unmatched @mention can be replaced with a student or stripped to plain text.
        await store.updateDraftText("@Mya built a bridge #FakeDomain")
        #expect(store.hasUnmatchedMentions)
        await store.replaceUnmatchedMention("@Mya", with: maya)
        #expect(!store.hasUnmatchedMentions)
        #expect(store.draftText.contains("@Maya"))

        // Unmatched #domain tag can be removed cleanly.
        await store.removeUnmatchedDomainTag("FakeDomain")
        #expect(!store.draftText.contains("#FakeDomain"))

        // Strip leading @ trigger to keep plain text.
        await store.updateDraftText("@someone waved hello")
        await store.stripTriggerFromToken("@someone")
        #expect(store.draftText == "someone waved hello")
        #expect(!store.hasUnmatchedMentions)

        // Quick-toggling star preserves text and flips starred flag.
        await store.updateDraftText("@Maya counted to twenty")
        let outcome = try await store.submitQuickCapture()
        guard case .createdObservation(let obs, _, _) = outcome else {
            Issue.record("Expected createdObservation")
            return
        }
        #expect(!obs.starred)
        let starred = try await store.toggleObservationStarred(obs)
        #expect(starred.starred)
        #expect(starred.rawText == obs.rawText)
    }
}

// MARK: - Local SQLite Seeding Helpers (for Mac-managed read-only records in real Vault tests)

private func executeSQLite(vaultURL: URL, sql: String) throws {
    let dbPath = vaultURL.appendingPathComponent("vault.db").path
    var db: OpaquePointer?
    guard sqlite3_open(dbPath, &db) == SQLITE_OK, let db else {
        throw NSError(domain: "ClassStoreTests", code: 1, userInfo: [NSLocalizedDescriptionKey: "Failed to open vault.db"])
    }
    defer { sqlite3_close(db) }
    var errMsg: UnsafeMutablePointer<CChar>?
    let rc = sqlite3_exec(db, sql, nil, nil, &errMsg)
    if rc != SQLITE_OK {
        let message = errMsg.map { String(cString: $0) } ?? "SQLite error \(rc)"
        sqlite3_free(errMsg)
        throw NSError(domain: "ClassStoreTests", code: Int(rc), userInfo: [NSLocalizedDescriptionKey: message])
    }
}

private func seedMonthlyReportSQLite(
    vaultURL: URL,
    id: String,
    classId: String,
    studentId: String,
    periodStart: String,
    periodEnd: String,
    periodLabel: String,
    status: String,
    draftText: String
) throws {
    let escapedDraft = draftText.replacingOccurrences(of: "'", with: "''")
    let escapedLabel = periodLabel.replacingOccurrences(of: "'", with: "''")
    let now = "2026-04-10T12:00:00Z"
    let sql = """
    INSERT INTO monthly_reports (
        id, class_id, student_id, period_start, period_end, period_label,
        status, draft_text, teacher_edited, created_at, updated_at
    ) VALUES (
        '\(id)', '\(classId)', '\(studentId)', '\(periodStart)', '\(periodEnd)', '\(escapedLabel)',
        '\(status)', '\(escapedDraft)', 1, '\(now)', '\(now)'
    );
    """
    try executeSQLite(vaultURL: vaultURL, sql: sql)
}

private func setStudentAvatarSQLite(vaultURL: URL, studentId: String, relativePath: String) throws {
    let escaped = relativePath.replacingOccurrences(of: "'", with: "''")
    let sql = "UPDATE students SET avatar_relative_path = '\(escaped)', avatar_sha256 = 'testsha' WHERE id = '\(studentId)';"
    try executeSQLite(vaultURL: vaultURL, sql: sql)
}
