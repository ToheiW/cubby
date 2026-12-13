import Foundation
import Testing
@testable import CubbyGemini

struct GeminiMarkdownTests {
    @Test func lessonPlanPreservesInlineStylesAndLineBreaks() throws {
        let blocks = GeminiMarkdownBlock.parse("""
        ## Warm-up

        **Ask** the group
        Then [listen](https://example.org)
        Repeat
        """)
        #expect(blocks.map(\.kind) == [.heading(2), .paragraph])
        let heading = try #require(blocks.first?.text)
        #expect(String(heading.characters) == "Warm-up")
        let body = try #require(blocks.last?.text)
        #expect(String(body.characters) == "Ask the group\nThen listen\nRepeat")
        #expect(body.runs.first?.inlinePresentationIntent?.contains(.stronglyEmphasized) == true)
        #expect(body.runs.contains { $0.link?.host() == "example.org" })
    }

    @Test func nestedListsKeepOrdinalsAndContinuationParagraphs() {
        let blocks = GeminiMarkdownBlock.parse("""
        3. Sing

           Repeat twice
           - Clap
        4. Rest
        """)
        #expect(blocks.map(\.marker) == ["3.", nil, "•", "4."])
        #expect(blocks.map(\.depth) == [1, 1, 2, 1])
    }

    @Test func quotesRulesAndLiteralCode() throws {
        let blocks = GeminiMarkdownBlock.parse("""
        > Try this

        ---

        ```text
        **literal**
        ```
        """)
        #expect(blocks.map(\.kind) == [.paragraph, .divider, .code])
        #expect(blocks.first?.quoted == true)
        let code = try #require(blocks.last?.text)
        #expect(String(code.characters).contains("**literal**"))
    }

    @Test func scheduleKeepsEmptyCells() throws {
        let blocks = GeminiMarkdownBlock.parse("""
        | Time | Activity |
        | ---- | -------- |
        |      | **Sing** |
        | 5m   | Rest     |
        """)
        #expect(blocks.map(\.kind) == [.table])
        let rows = try #require(blocks.first?.rows)
        #expect(rows.map { $0.map { String($0.characters) } } == [
            ["Time", "Activity"], ["", "Sing"], ["5m", "Rest"]
        ])
    }
}
