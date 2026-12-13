import CubbyAppCore
import CubbyClient
import Foundation
import os
import SwiftUI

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
            let env = CubbyAppEnvironment(
                vaultStorage: PrivateVaultStorage(baseDirectoryURL: tempRoot),
                keychainStore: keychain,
                shareStagingStore: nil,
                todayOverride: "2026-04-20"
            )
            self._environment = State(initialValue: env)
        } else {
            self._environment = State(initialValue: CubbyAppEnvironment())
        }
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
                  "aims_markdown": "Find the pattern\\n\\nChildren will recognise and extend a repeating pattern using two colours.\\n\\n1. Start a rhythm\\nClap, tap, clap, tap.\\n\\n2. Build together\\nPlace a red cube, then a blue cube.",
                  "props": ["Red and blue linking cubes", "Coloured pencils"]
                }
                """
        )
        guard let library = try? await client.library(),
              let lesson = library.lessons.first(where: { $0.title == "Colour Patterns" }),
              let week = try? await client.timetableWeek(weekDate: "2026-04-20"),
              let rowId = week.rows.first?.id
        else { return }
        _ = try? await client.saveGeneratedPdfAsset(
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
