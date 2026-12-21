#if canImport(AppIntents)
import AppIntents
#endif
import CoreGraphics
import CubbyAppCore
import CubbyClient
import Foundation
import os
import SwiftUI

private nonisolated final class UITestReplaceTargetBox: Sendable {
    private let assetId = OSAllocatedUnfairLock<String?>(initialState: nil)

    func set(_ value: String?) {
        assetId.withLock { $0 = value }
    }

    func get() -> String? {
        assetId.withLock { $0 }
    }
}

private nonisolated final class UITestScriptedGeminiTransport: GeminiTransport, Sendable {
    private let delayNanos: UInt64
    private let replaceTargetBox: UITestReplaceTargetBox?
    private let turnCounter = OSAllocatedUnfairLock<Int>(initialState: 0)

    init(delayNanos: UInt64 = 0, replaceTargetBox: UITestReplaceTargetBox? = nil) {
        self.delayNanos = delayNanos
        self.replaceTargetBox = replaceTargetBox
    }

    func streamGenerateContent(
        _ request: GeminiStreamRequest
    ) -> AsyncThrowingStream<GeminiStreamEvent, Error> {
        let turnIndex = turnCounter.withLock { count -> Int in
            count += 1
            return count
        }
        let delay = delayNanos
        let replaceAssetId = replaceTargetBox?.get()
        return AsyncThrowingStream { continuation in
            Task {
                if delay > 0 {
                    try? await Task.sleep(nanoseconds: delay)
                }
                if turnIndex == 1 {
                    let argumentsJSON: String
                    if let replaceAssetId, !replaceAssetId.isEmpty {
                        argumentsJSON = """
                            {
                              "title": "Pattern cards (Revised)",
                              "filename": "pattern-cards-v2.pdf",
                              "brief": "Create an updated printable A4 worksheet for Colour Patterns.",
                              "replace_asset_id": "\(replaceAssetId)"
                            }
                            """
                    } else {
                        argumentsJSON = """
                            {
                              "title": "Colour Patterns Worksheet",
                              "filename": "colour-patterns-worksheet.pdf",
                              "brief": "Create a printable A4 worksheet for Colour Patterns."
                            }
                            """
                    }
                    continuation.yield(
                        .functionCall(
                            GeminiFunctionCall(
                                id: "uitest-pdf-1",
                                name: "generate_pdf_asset",
                                argumentsJSON: argumentsJSON
                            )
                        )
                    )
                    continuation.yield(.completed(finishReason: "STOP"))
                } else {
                    continuation.yield(.textDelta("Here is your worksheet preview!"))
                    continuation.yield(.completed(finishReason: "STOP"))
                }
                continuation.finish()
            }
        }
    }

    func generatePDF(apiKey: String, model: String, brief: String) async throws -> Data {
        _ = (apiKey, model, brief)
        if delayNanos > 0 {
            try? await Task.sleep(nanoseconds: delayNanos)
        }
        let data = NSMutableData()
        var mediaBox = CGRect(x: 0, y: 0, width: 595.28, height: 841.89)
        if let consumer = CGDataConsumer(data: data as CFMutableData),
           let context = CGContext(consumer: consumer, mediaBox: &mediaBox, nil)
        {
            context.beginPDFPage(nil)
            context.setFillColor(CGColor(red: 0.96, green: 0.98, blue: 0.97, alpha: 1))
            context.fill(mediaBox)
            context.endPDFPage()
            context.closePDF()
        }
        return data as Data
    }

    func listModels(apiKey: String) async throws -> [String] {
        _ = apiKey
        return ["gemini-4-hydrogen", "gemini-2.5-flash"]
    }
}

private nonisolated final class UITestKeychainStore: KeychainStore, Sendable {
    private struct State: Sendable {
        var apiKey: String?
        var credentials: PairedMacCredentials?
    }
    private let state = OSAllocatedUnfairLock<State>(initialState: State())

    func readGeminiAPIKey() throws -> String? {
        state.withLock { $0.apiKey }
    }

    func writeGeminiAPIKey(_ apiKey: String) throws {
        state.withLock { $0.apiKey = apiKey }
    }

    func deleteGeminiAPIKey() throws {
        state.withLock { $0.apiKey = nil }
    }

    func readPairedMacCredentials() throws -> PairedMacCredentials? {
        state.withLock { $0.credentials }
    }

    func writePairedMacCredentials(_ credentials: PairedMacCredentials) throws {
        state.withLock { $0.credentials = credentials }
    }

    func deletePairedMacCredentials() throws {
        state.withLock { $0.credentials = nil }
    }
}

@main
struct CubbyApp: App {
    @State private var environment: CubbyAppEnvironment
    private let uiTestReplaceTargetBox: UITestReplaceTargetBox?

    init() {
        let args = ProcessInfo.processInfo.arguments
        if args.contains("--uitest-context-aware-gemini") {
            let tempRoot = FileManager.default.temporaryDirectory
                .appendingPathComponent("cubby-uitest-\(UUID().uuidString)", isDirectory: true)
            try? FileManager.default.createDirectory(at: tempRoot, withIntermediateDirectories: true)
            let keychain = UITestKeychainStore()
            if args.contains("--uitest-with-api-key") {
                try? keychain.writeGeminiAPIKey("uitest-gemini-key")
            }
            let delayNanos: UInt64 = args.contains("--uitest-delayed-response")
                ? 1_500_000_000
                : 0
            let replaceBox = args.contains("--uitest-replace-asset-preview")
                ? UITestReplaceTargetBox()
                : nil
            self.uiTestReplaceTargetBox = replaceBox
            let env = CubbyAppEnvironment(
                vaultStorage: PrivateVaultStorage(baseDirectoryURL: tempRoot),
                keychainStore: keychain,
                shareStagingStore: nil,
                geminiTransport: UITestScriptedGeminiTransport(
                    delayNanos: delayNanos,
                    replaceTargetBox: replaceBox
                ),
                todayOverride: "2026-04-20"
            )
            self._environment = State(initialValue: env)
        } else {
            self.uiTestReplaceTargetBox = nil
            self._environment = State(initialValue: CubbyAppEnvironment())
        }
        #if canImport(AppIntents)
        CubbyIntentEnvironmentRegistry.shared.register(self._environment.wrappedValue)
        #endif
    }

    var body: some Scene {
        WindowGroup {
            CubbyRootView(environment: environment)
                .task {
                    if ProcessInfo.processInfo.arguments.contains("--uitest-context-aware-gemini") {
                        await seedUITestLessonIfNeeded()
                    }
                }
        }
    }

    private func seedUITestLessonIfNeeded() async {
        await environment.bootstrapIfNeeded()
        guard let client = environment.client else { return }
        _ = try? await client.mcpCallToolJSON(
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
        _ = try? await client.mcpCallToolJSON(
            name: "create_lesson",
            argumentsJSON: """
                {
                  "title": "Colour Patterns",
                  "aims_markdown": "Find the pattern\\n\\nChildren will recognise and extend a repeating pattern using two colours.\\n\\n1. Start a rhythm\\nClap, tap, clap, tap. Pause and let the children supply the next sound.\\n\\n2. Build together\\nPlace a red cube, then a blue cube. Invite each child to add one more.\\n\\n3. Try it on paper\\nHand out the pattern strips and ask children to colour the missing shapes.\\n\\n4. Reflection\\nAsk children to explain what comes next.\\n\\n5. Extension\\nTry an AAB repeating pattern with three cubes.\\n\\n6. Closing circle\\nEnd with the Pattern Song marker.",
                  "props": ["Red and blue linking cubes", "Coloured pencils"]
                }
                """
        )
        guard let library = try? await client.library(),
              let lesson = library.lessons.first(where: { $0.title == "Colour Patterns" }),
              let week = try? await client.timetableWeek(weekDate: "2026-04-20"),
              let rowId = week.rows.first?.id
        else { return }
        let seededAsset = try? await client.saveGeneratedPdfAsset(
            SaveGeneratedPdfAssetInput(
                filename: "pattern-cards.pdf",
                pdfBytes: Data("%PDF-1.4\n%%EOF\n".utf8),
                title: "Pattern cards",
                notesMarkdown: "Two-colour strip cards.",
                themeIds: [],
                tagNames: [],
                lessonId: lesson.id,
                groupId: nil
            )
        )
        if let seededAsset, let uiTestReplaceTargetBox {
            uiTestReplaceTargetBox.set(seededAsset.id)
            _ = try? await client.mcpCallToolJSON(
                name: "create_lesson",
                argumentsJSON: #"{"title":"Pattern Review","aims_markdown":"Revisit two-colour patterns."}"#
            )
            if let refreshedLibrary = try? await client.library(),
               let secondLesson = refreshedLibrary.lessons.first(where: { $0.title == "Pattern Review" })
            {
                _ = try? await client.linkAssetToLesson(assetId: seededAsset.id, lessonId: secondLesson.id)
            }
            _ = try? await client.setAssetAlreadyMade(assetId: seededAsset.id, alreadyMade: true)
        }
        _ = try? await client.mcpCallToolJSON(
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
        await environment.refreshAllOpenStores()
    }
}
