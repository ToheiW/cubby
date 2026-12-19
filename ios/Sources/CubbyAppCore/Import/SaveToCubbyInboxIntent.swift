#if canImport(AppIntents)
import AppIntents
import CubbyClient
import Foundation
import os
import UniformTypeIdentifiers

public nonisolated struct SaveToCubbyInboxOutcome: Equatable, Sendable {
    public let importedFilenames: [String]
    public let convertedPDFCount: Int

    public init(importedFilenames: [String], convertedPDFCount: Int) {
        self.importedFilenames = importedFilenames
        self.convertedPDFCount = convertedPDFCount
    }
}

public enum SaveToCubbyInboxIntentError: Error, LocalizedError, Sendable {
    case noContentProvided
    case vaultUnavailable

    public var errorDescription: String? {
        switch self {
        case .noContentProvided:
            return "No text, HTML, or files were provided to save to Cubby Inbox."
        case .vaultUnavailable:
            return "Cubby Vault could not be opened."
        }
    }
}

/// Free-Apple-Account-friendly `AppIntent` compiled directly into `CubbyApp` (zero separate
/// Share Extension target, zero App Groups) so teachers can pin a 1-step Apple Shortcut in the
/// iOS Share Sheet to send Gemini HTML/text or PDFs directly into **Cubby Inbox** as A4 PDFs.
public struct SaveToCubbyInboxIntent: AppIntent {
    public static let title: LocalizedStringResource = "Save to Cubby Inbox"
    public static let description = IntentDescription(
        "Saves shared PDFs, documents, or HTML/text from Gemini into Cubby Inbox, auto-converting HTML to an A4 PDF without requiring App Groups."
    )
    /// Opens Cubby in the foreground so `WebKitA4PdfRenderer` always has an active window scene
    /// for HTML -> A4 PDF rendering and the teacher lands ready to triage or print.
    public static let openAppWhenRun: Bool = true

    @Parameter(
        title: "Text or HTML",
        description: "HTML worksheet or text shared or copied from Gemini."
    )
    public var text: String?

    @Parameter(
        title: "Files",
        description: "Optional PDFs, HTML files, or documents to save to Cubby Inbox."
    )
    public var files: [IntentFile]?

    @Parameter(
        title: "Title",
        description: "Optional filename when converting HTML or text to PDF."
    )
    public var title: String?

    public init() {}

    public init(text: String? = nil, files: [IntentFile]? = nil, title: String? = nil) {
        self.text = text
        self.files = files
        self.title = title
    }

    public func perform() async throws -> some IntentResult & ProvidesDialog {
        let environment = await CubbyIntentEnvironmentRegistry.shared.resolveEnvironment()
        let outcome = try await Self.execute(
            text: text,
            files: files,
            title: title,
            in: environment
        )

        let count = outcome.importedFilenames.count
        if count == 1, let onlyName = outcome.importedFilenames.first {
            return .result(dialog: "Saved \(onlyName) to Cubby Inbox.")
        }
        return .result(dialog: "Saved \(count) items to Cubby Inbox.")
    }

    /// Executes Inbox import for any combination of shared `files` (PDFs, docs, or `.html` files
    /// auto-converted to A4 PDFs) and/or `text` (Gemini HTML or plain text converted to an A4 PDF).
    @MainActor
    public static func execute(
        text: String?,
        files: [IntentFile]?,
        title: String?,
        in environment: CubbyAppEnvironment
    ) async throws -> SaveToCubbyInboxOutcome {
        await environment.bootstrapIfNeeded()
        guard let activeClient = environment.client else {
            throw SaveToCubbyInboxIntentError.vaultUnavailable
        }

        var importedFilenames: [String] = []
        var convertedPDFCount = 0

        if let files, !files.isEmpty {
            let (stageDir, stagedItems) = try await CubbyBlockingExecutor.run {
                let dir = FileManager.default.temporaryDirectory
                    .appendingPathComponent("cubby-inbox-intent-\(UUID().uuidString)", isDirectory: true)
                try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)

                do {
                    var items: [(url: URL, filename: String, isHTML: Bool)] = []
                    items.reserveCapacity(files.count)

                    for (index, intentFile) in files.enumerated() {
                        let itemDir = dir.appendingPathComponent("item-\(index)", isDirectory: true)
                        try FileManager.default.createDirectory(at: itemDir, withIntermediateDirectories: true)

                        let rawFilename = intentFile.filename.trimmingCharacters(in: .whitespacesAndNewlines)
                        let fallbackExt = intentFile.type?.preferredFilenameExtension ?? "bin"
                        let cleanName = rawFilename.isEmpty
                            ? "shared-\(index + 1).\(fallbackExt)"
                            : ShareStagingStore.sanitizeFilename(
                                rawFilename,
                                fallbackURL: URL(fileURLWithPath: "/shared-\(index + 1).\(fallbackExt)")
                            )
                        let destURL = itemDir.appendingPathComponent(cleanName, isDirectory: false)
                        let isHTML = (intentFile.type?.conforms(to: .html) ?? false)
                            || IncomingFileClassifier.isHTMLFileURL(destURL)

                        if let sourceURL = intentFile.fileURL {
                            let accessed = sourceURL.startAccessingSecurityScopedResource()
                            defer {
                                if accessed { sourceURL.stopAccessingSecurityScopedResource() }
                            }
                            if FileManager.default.fileExists(atPath: sourceURL.path) {
                                try autoreleasepool {
                                    try FileManager.default.copyItem(at: sourceURL, to: destURL)
                                }
                                items.append((destURL, cleanName, isHTML))
                                continue
                            }
                        }

                        let data = intentFile.data
                        if !data.isEmpty {
                            try data.write(to: destURL, options: .atomic)
                            items.append((destURL, cleanName, isHTML))
                        }
                    }

                    return (dir, items)
                } catch {
                    try? FileManager.default.removeItem(at: dir)
                    throw error
                }
            }

            do {
                for item in stagedItems {
                    if item.isHTML {
                        let rawHTML = try await CubbyBlockingExecutor.run {
                            let data = try Data(contentsOf: item.url)
                            return String(data: data, encoding: .utf8)
                                ?? String(data: data, encoding: .isoLatin1)
                                ?? ""
                        }
                        let trimmed = rawHTML.trimmingCharacters(in: .whitespacesAndNewlines)
                        if !trimmed.isEmpty {
                            let inboxItem = try await environment.renderHTMLToInboxPDF(
                                html: trimmed,
                                suggestedFilename: title,
                                fallbackFilename: item.filename,
                                baseURL: item.url.deletingLastPathComponent()
                            )
                            importedFilenames.append(inboxItem.filename)
                            convertedPDFCount += 1
                            continue
                        }
                    }

                    let inboxItem = try await activeClient.ingestStagedInboxFile(
                        stagedPath: item.url.path,
                        suggestedFilename: item.filename
                    )
                    importedFilenames.append(inboxItem.filename)
                }
            } catch {
                try? await CubbyBlockingExecutor.run {
                    try? FileManager.default.removeItem(at: stageDir)
                }
                throw error
            }

            try? await CubbyBlockingExecutor.run {
                try? FileManager.default.removeItem(at: stageDir)
            }
        }

        if let trimmedText = text?.trimmingCharacters(in: .whitespacesAndNewlines),
           !trimmedText.isEmpty
        {
            let inboxItem = try await environment.renderHTMLToInboxPDF(
                html: trimmedText,
                suggestedFilename: title
            )
            importedFilenames.append(inboxItem.filename)
            convertedPDFCount += 1
        }

        guard !importedFilenames.isEmpty else {
            throw SaveToCubbyInboxIntentError.noContentProvided
        }

        await environment.refreshAllOpenStores()
        environment.openInbox()
        CubbyLog.ui.info(
            "SaveToCubbyInboxIntent saved count=\(importedFilenames.count, privacy: .public) convertedPDFs=\(convertedPDFCount, privacy: .public)"
        )

        return SaveToCubbyInboxOutcome(
            importedFilenames: importedFilenames,
            convertedPDFCount: convertedPDFCount
        )
    }
}
#endif
