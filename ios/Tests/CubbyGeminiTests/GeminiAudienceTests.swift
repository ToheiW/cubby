import CubbyClient
@testable import CubbyGemini
import Foundation
import Testing

struct GeminiAudienceTests {
    @Test func shortCodesMatchExpectedLabels() {
        #expect(GeminiAudience.auto.shortCode == "A")
        #expect(GeminiAudience.preNursery.shortCode == "PN")
        #expect(GeminiAudience.nursery.shortCode == "N")
        #expect(GeminiAudience.lower.shortCode == "L")
        #expect(GeminiAudience.upper.shortCode == "U")
        #expect(GeminiAudience.adults.shortCode == "P")
    }

    @Test func existingPreferencesAndAutoIncludeAllAgeBands() throws {
        let legacy = Data(#"{"lastSelected":"old","byThread":{"thread":"old"},"nicknames":{}}"#.utf8)
        let preferences = try JSONDecoder().decode(GeminiModelPreferences.self, from: legacy)
        #expect(preferences.byThread["thread"] == "old")
        let automatic = preferences.instructions(for: .auto)
        let autoPDF = preferences.pdfGuidance(for: .auto)
        #expect(autoPDF == GeminiAudience.shared)
        for profile in GeminiAudience.allCases {
            #expect(automatic.contains(profile.label))
            #expect(automatic.contains(profile.suggested))
            #expect(!autoPDF.contains(profile.suggested))
            let manual = preferences.instructions(for: profile)
            #expect(manual.contains(GeminiAudience.shared))
            #expect(manual.contains(profile.suggested))
            if profile != .auto {
                for other in GeminiAudience.allCases where other != profile {
                    #expect(!manual.contains(other.suggested))
                }
            }
        }
    }

    @Test func audienceFollowsThreadAndGuidanceReachesChatAndPDF() async throws {
        let workspace = try await GeminiTestWorkspace.create(prefix: "audiences")
        defer { workspace.cleanup() }
        let call = GeminiFunctionCall(id: "pdf", name: "generate_pdf_asset",
            argumentsJSON: #"{"title":"Birds","brief":"Count the birds."}"#)
        let transport = ScriptedGeminiTransport(turns: [
            .events([.textDelta("OK")]), .events([.textDelta("OK")]),
            .events([.functionCall(call)]), .events([.textDelta("Done")]),
        ])
        func open() async -> GeminiStore {
            let store = GeminiStore(
                client: workspace.client, transport: transport,
                keychain: InMemoryGeminiKeychainStore(initialAPIKey: "test"),
                pdfRenderer: StubA4PdfRenderer(), chatDatabase: workspace.chatDatabase
            )
            await store.load()
            return store
        }
        let first = await open()
        #expect(first.audience == .auto)
        await first.selectAudience(.preNursery)
        await first.sendPrompt("Plan a game")
        let younger = try #require(first.activeThreadId)
        #expect(transport.recordedRequests[0].systemInstruction.contains("Ages 2–3"))
        first.startNewThread()
        #expect(first.audience == .auto)
        await first.sendPrompt("Plan a craft")
        let older = try #require(first.activeThreadId)
        await first.selectAudience(.upper)
        try await first.saveGuidance("Use British spelling.", for: nil)
        try await first.saveGuidance("Use five large counters.", for: .preNursery)

        let reopened = await open()
        await reopened.selectThread(older)
        #expect(reopened.audience == .upper)
        await reopened.selectThread(younger)
        #expect(reopened.audience == .preNursery)
        await reopened.sendPrompt("Make a worksheet")
        let request = try #require(transport.recordedRequests.last)
        let brief = try #require(transport.pdfBriefs.last)
        #expect(brief.contains("Count the birds."))
        for text in [brief, request.systemInstruction] {
            #expect(text.contains("Use British spelling."))
            #expect(text.contains("Use five large counters."))
            #expect(!text.contains(GeminiAudience.upper.suggested))
        }
        try await reopened.saveGuidance(GeminiAudience.preNursery.suggested, for: .preNursery)
        await reopened.deleteThread(younger)
        let saved = try await workspace.chatDatabase.loadModelPreferences()
        #expect(saved.audienceByThread?[younger] == nil)
        #expect(saved.audienceByThread?[older] == "upper")
        #expect(saved.guidance(for: .preNursery) == GeminiAudience.preNursery.suggested)
    }
}
