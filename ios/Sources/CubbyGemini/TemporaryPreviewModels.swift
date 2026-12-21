import CubbyClient
import Dispatch
import Foundation
import os

/// How a temporary preview PDF was produced.
public nonisolated enum PreviewGenerationMode: String, Codable, Equatable, Hashable, Sendable {
    case directPDF
    case htmlRender
}

/// Errors thrown by temporary preview storage, saving, or Lesson attachment actions.
public nonisolated enum GeminiPreviewError: Error, Equatable, Sendable, LocalizedError {
    case materialNotFound
    case versionNotFound
    case lessonDestinationRequired
    case fileMissing
    case invalidPDF(String)
    case saveFailed(String)

    public var errorDescription: String? {
        switch self {
        case .materialNotFound:
            return "Preview material could not be found."
        case .versionNotFound:
            return "Selected preview version could not be found."
        case .lessonDestinationRequired:
            return "Choose a Lesson before attaching this material."
        case .fileMissing:
            return "The local preview PDF file is missing on this device."
        case .invalidPDF(let message):
            return message
        case .saveFailed(let message):
            return message
        }
    }
}

/// One chronological generated version of a Temporary Preview material (`ADR-0018`).
public nonisolated struct TemporaryPreviewVersion: Identifiable, Codable, Equatable, Hashable, Sendable {
    public let id: String
    public let materialId: String
    /// 1-based chronological version index (`1`, `2`, `3`, `4`...).
    public let versionNumber: Int
    /// Set when created by refining an earlier version (e.g. `1` -> `"Refined from V1"`).
    public let refinedFromVersionNumber: Int?
    public let title: String
    public let filename: String
    /// Relative path inside `<CubbyLocal>/GeminiPreviews/` (strictly outside `CubbyVault/`).
    public let relativeFilePath: String
    /// Resolved absolute path on disk for native Preview, Share, and direct Print (`ADR-0017`).
    public var localFilePath: String
    public let byteCount: Int
    /// Exact instructions/brief/HTML used to generate this version (reused by Regenerate/Refine).
    public let instructions: String
    public let generationMode: PreviewGenerationMode
    public let suggestedTags: [String]
    public let notesMarkdown: String
    /// Populated once explicitly saved to the Vault; reused by Attach to Lesson without duplicating.
    public var savedAssetId: String?
    /// Optional existing file-backed Asset ID targeted by Gemini (`replace_asset_id`) for one-tap replacement.
    public var suggestedTargetAssetId: String?
    public var attachedLessonIds: [String]
    public let createdAt: Date

    public init(
        id: String = UUID().uuidString,
        materialId: String,
        versionNumber: Int,
        refinedFromVersionNumber: Int? = nil,
        title: String,
        filename: String,
        relativeFilePath: String,
        localFilePath: String,
        byteCount: Int,
        instructions: String,
        generationMode: PreviewGenerationMode,
        suggestedTags: [String] = [],
        notesMarkdown: String = "",
        savedAssetId: String? = nil,
        suggestedTargetAssetId: String? = nil,
        attachedLessonIds: [String] = [],
        createdAt: Date = Date()
    ) {
        self.id = id
        self.materialId = materialId
        self.versionNumber = versionNumber
        self.refinedFromVersionNumber = refinedFromVersionNumber
        self.title = title
        self.filename = filename
        self.relativeFilePath = relativeFilePath
        self.localFilePath = localFilePath
        self.byteCount = byteCount
        self.instructions = instructions
        self.generationMode = generationMode
        self.suggestedTags = suggestedTags
        self.notesMarkdown = notesMarkdown
        self.savedAssetId = savedAssetId
        self.suggestedTargetAssetId = suggestedTargetAssetId
        self.attachedLessonIds = attachedLessonIds
        self.createdAt = createdAt
    }

    public var sourceLabel: String? {
        guard let refinedFromVersionNumber else { return nil }
        return "Refined from V\(refinedFromVersionNumber)"
    }
}

/// One preview card per generated material with chronological version navigation (`ADR-0018`).
public nonisolated struct TemporaryPreviewMaterial: Identifiable, Codable, Equatable, Hashable, Sendable {
    public let id: String
    public let threadId: String
    public let messageId: String
    public let sourceLessonId: String?
    public var versions: [TemporaryPreviewVersion]
    public var displayedVersionIndex: Int

    public init(
        id: String = UUID().uuidString,
        threadId: String,
        messageId: String,
        sourceLessonId: String? = nil,
        versions: [TemporaryPreviewVersion],
        displayedVersionIndex: Int? = nil
    ) {
        self.id = id
        self.threadId = threadId
        self.messageId = messageId
        self.sourceLessonId = sourceLessonId
        self.versions = versions
        if let displayedVersionIndex, !versions.isEmpty {
            self.displayedVersionIndex = min(max(0, displayedVersionIndex), versions.count - 1)
        } else {
            self.displayedVersionIndex = max(0, versions.count - 1)
        }
    }

    public var displayedVersion: TemporaryPreviewVersion? {
        guard versions.indices.contains(displayedVersionIndex) else {
            return versions.last
        }
        return versions[displayedVersionIndex]
    }

    public var positionLabel: String {
        guard !versions.isEmpty else { return "Version 0 of 0" }
        let current = displayedVersion?.versionNumber ?? (displayedVersionIndex + 1)
        return "Version \(current) of \(versions.count)"
    }

    public var canGoPrevious: Bool {
        displayedVersionIndex > 0
    }

    public var canGoNext: Bool {
        displayedVersionIndex + 1 < versions.count
    }

    public var title: String {
        displayedVersion?.title ?? "Preview"
    }

    /// Suggested target Asset ID for in-place replacement: checks the displayed version's
    /// `suggestedTargetAssetId` first, then falls back to the most recent earlier version's
    /// `savedAssetId` (or `suggestedTargetAssetId`).
    public var effectiveSuggestedTargetAssetId: String? {
        if let explicit = displayedVersion?.suggestedTargetAssetId?
            .trimmingCharacters(in: .whitespacesAndNewlines),
           !explicit.isEmpty
        {
            return explicit
        }
        guard !versions.isEmpty else { return nil }
        let clampedIndex = min(max(0, displayedVersionIndex), versions.count - 1)
        for version in versions[..<clampedIndex].reversed() {
            if let saved = version.savedAssetId?.trimmingCharacters(in: .whitespacesAndNewlines),
               !saved.isEmpty
            {
                return saved
            }
        }
        for version in versions[..<clampedIndex].reversed() {
            if let suggested = version.suggestedTargetAssetId?
                .trimmingCharacters(in: .whitespacesAndNewlines),
               !suggested.isEmpty
            {
                return suggested
            }
        }
        return nil
    }
}

/// One row in the cross-chat **Recent Materials** list (`GeminiChatDatabase` projection).
public nonisolated struct RecentGeneratedMaterial: Identifiable, Equatable, Hashable, Sendable {
    public let id: String
    public let materialId: String
    public let versionId: String
    public let threadId: String
    public let threadTitle: String
    public let messageId: String
    public let sourceLessonId: String?
    public let title: String
    public let filename: String
    public let relativeFilePath: String
    public var localFilePath: String
    public let byteCount: Int
    public let generationMode: PreviewGenerationMode
    public let versionNumber: Int
    public let versionCount: Int
    public let savedAssetId: String?
    public let suggestedTargetAssetId: String?
    public let attachedLessonIds: [String]
    public let createdAt: Date
    public let updatedAt: Date
    public var isFileAvailable: Bool
    public var pageCount: Int?

    public init(
        id: String? = nil,
        materialId: String,
        versionId: String,
        threadId: String,
        threadTitle: String,
        messageId: String,
        sourceLessonId: String? = nil,
        title: String,
        filename: String,
        relativeFilePath: String,
        localFilePath: String,
        byteCount: Int,
        generationMode: PreviewGenerationMode,
        versionNumber: Int,
        versionCount: Int,
        savedAssetId: String? = nil,
        suggestedTargetAssetId: String? = nil,
        attachedLessonIds: [String] = [],
        createdAt: Date,
        updatedAt: Date,
        isFileAvailable: Bool,
        pageCount: Int? = nil
    ) {
        self.id = id ?? materialId
        self.materialId = materialId
        self.versionId = versionId
        self.threadId = threadId
        self.threadTitle = threadTitle
        self.messageId = messageId
        self.sourceLessonId = sourceLessonId
        self.title = title
        self.filename = filename
        self.relativeFilePath = relativeFilePath
        self.localFilePath = localFilePath
        self.byteCount = byteCount
        self.generationMode = generationMode
        self.versionNumber = versionNumber
        self.versionCount = versionCount
        self.savedAssetId = savedAssetId
        self.suggestedTargetAssetId = suggestedTargetAssetId
        self.attachedLessonIds = attachedLessonIds
        self.createdAt = createdAt
        self.updatedAt = updatedAt
        self.isFileAvailable = isFileAvailable
        self.pageCount = pageCount
    }

    public var isSavedToVault: Bool {
        savedAssetId != nil
    }
}

/// Candidate file-backed Assets shown in `ReplaceTargetAssetPickerSheet`.
public nonisolated struct ReplaceTargetAssetPickerData: Equatable, Sendable {
    public let suggestedAsset: MobileAssetSummary?
    public let lessonAssets: [MobileAssetSummary]
    public let allFileBackedAssets: [MobileAssetSummary]

    public init(
        suggestedAsset: MobileAssetSummary?,
        lessonAssets: [MobileAssetSummary],
        allFileBackedAssets: [MobileAssetSummary]
    ) {
        self.suggestedAsset = suggestedAsset
        self.lessonAssets = lessonAssets
        self.allFileBackedAssets = allFileBackedAssets
    }

    public var suggestedAndLessonAssets: [MobileAssetSummary] {
        var result: [MobileAssetSummary] = []
        if let suggestedAsset {
            result.append(suggestedAsset)
        }
        result.append(contentsOf: lessonAssets)
        return result
    }
}

/// Private iPhone-local storage for Temporary Preview PDFs (`<CubbyLocal>/GeminiPreviews/`),
/// strictly outside `CubbyVault/` so previews persist offline across launches and are deleted
/// with their owning Planning Chat while saved Vault Assets remain independent (`ADR-0018`).
public nonisolated struct TemporaryPreviewStorage: Sendable {
    public let rootDirectoryURL: URL
    private let queue: DispatchQueue

    public init(chatDatabaseURL: URL) {
        let localDir = chatDatabaseURL.deletingLastPathComponent()
        self.rootDirectoryURL = localDir.appendingPathComponent("GeminiPreviews", isDirectory: true)
        self.queue = DispatchQueue(
            label: "com.cubby.lessonvault.gemini-previews.\(UUID().uuidString)",
            qos: .userInitiated
        )
    }

    public func fileURL(forRelativePath relativePath: String) -> URL {
        rootDirectoryURL.appendingPathComponent(relativePath, isDirectory: false)
    }

    public func writePreviewPDF(
        data: Data,
        threadId: String,
        materialId: String,
        versionNumber: Int,
        filename: String
    ) async throws -> (relativePath: String, fileURL: URL) {
        let safeFilename = Self.sanitizeLeaf(filename)
        let relativePath = "\(threadId)/\(materialId)-v\(versionNumber)-\(safeFilename)"
        let targetURL = rootDirectoryURL.appendingPathComponent(relativePath, isDirectory: false)

        return try await runSerialized {
            let fm = FileManager.default
            let parentDir = targetURL.deletingLastPathComponent()
            try fm.createDirectory(
                at: parentDir,
                withIntermediateDirectories: true,
                attributes: Self.privateProtectionAttributes
            )
            try data.write(to: targetURL, options: Self.writeOptions)
            return (relativePath, targetURL)
        }
    }

    public func readPreviewPDF(relativePath: String) async throws -> Data {
        let targetURL = fileURL(forRelativePath: relativePath)
        return try await runSerialized {
            guard FileManager.default.fileExists(atPath: targetURL.path) else {
                throw GeminiPreviewError.fileMissing
            }
            return try Data(contentsOf: targetURL)
        }
    }

    public func deletePreviews(forThreadId threadId: String) async {
        let threadDir = rootDirectoryURL.appendingPathComponent(threadId, isDirectory: true)
        _ = try? await runSerialized {
            let fm = FileManager.default
            if fm.fileExists(atPath: threadDir.path) {
                try fm.removeItem(at: threadDir)
            }
        }
    }

    public func deletePreviewFiles(relativePaths: [String]) async {
        let urls = relativePaths.map { fileURL(forRelativePath: $0) }
        _ = try? await runSerialized {
            let fm = FileManager.default
            for url in urls where fm.fileExists(atPath: url.path) {
                try? fm.removeItem(at: url)
            }
        }
    }

    private func runSerialized<T: Sendable>(
        _ operation: @escaping @Sendable () throws -> T
    ) async throws -> T {
        try await withCheckedThrowingContinuation { continuation in
            queue.async {
                do {
                    continuation.resume(returning: try operation())
                } catch {
                    continuation.resume(throwing: error)
                }
            }
        }
    }

    private static func sanitizeLeaf(_ raw: String) -> String {
        let cleaned = raw
            .replacingOccurrences(of: "/", with: "-")
            .replacingOccurrences(of: "\\", with: "-")
            .replacingOccurrences(of: "..", with: "-")
            .trimmingCharacters(in: CharacterSet(charactersIn: ". "))
        let base = cleaned.isEmpty ? "preview.pdf" : cleaned
        return base.lowercased().hasSuffix(".pdf") ? base : "\(base).pdf"
    }

    private static var privateProtectionAttributes: [FileAttributeKey: Any]? {
        #if os(iOS) || os(tvOS) || os(watchOS) || os(visionOS)
        return [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication]
        #else
        return nil
        #endif
    }

    private static var writeOptions: Data.WritingOptions {
        #if os(iOS) || os(tvOS) || os(watchOS) || os(visionOS)
        return [.atomic, .completeFileProtectionUntilFirstUserAuthentication]
        #else
        return [.atomic]
        #endif
    }
}
