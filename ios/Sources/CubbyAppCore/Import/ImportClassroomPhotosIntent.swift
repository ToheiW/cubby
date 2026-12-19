#if canImport(AppIntents)
import AppIntents
import CubbyClient
import Foundation
import os
import UniformTypeIdentifiers

/// Shared `@MainActor` registry connecting `AppIntents` (`ImportClassroomPhotosIntent`) with the
/// live `CubbyAppEnvironment` when `CubbyApp` is active, or lazily booting a `CubbyAppEnvironment`
/// against `PrivateVaultStorage.live()` during background Shortcut execution (zero App Groups).
@MainActor
public final class CubbyIntentEnvironmentRegistry {
    public static let shared = CubbyIntentEnvironmentRegistry()

    private weak var activeEnvironment: CubbyAppEnvironment?
    private var fallbackEnvironment: CubbyAppEnvironment?

    private init() {}

    public func register(_ environment: CubbyAppEnvironment) {
        activeEnvironment = environment
    }

    func resolveEnvironment() async -> CubbyAppEnvironment {
        if let activeEnvironment {
            await activeEnvironment.bootstrapIfNeeded()
            return activeEnvironment
        }
        if let fallbackEnvironment {
            await fallbackEnvironment.bootstrapIfNeeded()
            return fallbackEnvironment
        }
        let created = CubbyAppEnvironment(
            vaultStorage: .live(),
            shareStagingStore: try? ShareStagingStore.appGroup()
        )
        fallbackEnvironment = created
        await created.bootstrapIfNeeded()
        return created
    }
}

public nonisolated struct ClassroomPhotoActivityEntity: AppEntity, Sendable, Equatable, Hashable {
    public static let typeDisplayRepresentation: TypeDisplayRepresentation = "Photo Activity"
    public static let defaultQuery = ClassroomPhotoActivityQuery()

    public let id: String
    public let name: String
    public let activityDate: String
    public let categoryLabel: String?

    public var displayRepresentation: DisplayRepresentation {
        let subtitleText = [categoryLabel, activityDate]
            .compactMap { $0 }
            .joined(separator: " · ")
        return DisplayRepresentation(
            title: "\(name)",
            subtitle: subtitleText.isEmpty ? nil : "\(subtitleText)"
        )
    }

    public init(
        id: String,
        name: String,
        activityDate: String,
        categoryLabel: String?
    ) {
        self.id = id
        self.name = name
        self.activityDate = activityDate
        self.categoryLabel = categoryLabel
    }

    init(summary: MobilePhotoActivitySummary) {
        self.id = summary.id
        self.name = summary.name
        self.activityDate = summary.activityDate
        self.categoryLabel = summary.category?.label
    }
}

public nonisolated struct ClassroomPhotoActivityQuery: EntityQuery {
    public init() {}

    public func entities(for identifiers: [String]) async throws -> [ClassroomPhotoActivityEntity] {
        let all = await suggestedEntities()
        let lookup = Dictionary(uniqueKeysWithValues: all.map { ($0.id, $0) })
        return identifiers.compactMap { lookup[$0] }
    }

    public func suggestedEntities() async -> [ClassroomPhotoActivityEntity] {
        await loadEntities()
    }

    private func loadEntities() async -> [ClassroomPhotoActivityEntity] {
        let environment = await CubbyIntentEnvironmentRegistry.shared.resolveEnvironment()
        let activities = await environment.loadRecentPhotoActivitiesForImport(limit: 20)
        return activities.map(ClassroomPhotoActivityEntity.init(summary:))
    }
}

public nonisolated struct ImportClassroomPhotosOutcome: Equatable, Sendable {
    public let importedPhotoIds: [String]
    public let resolvedActivityId: String?
    public let resolvedActivityName: String?
    public let didFallbackToUnassigned: Bool

    public init(
        importedPhotoIds: [String],
        resolvedActivityId: String?,
        resolvedActivityName: String?,
        didFallbackToUnassigned: Bool
    ) {
        self.importedPhotoIds = importedPhotoIds
        self.resolvedActivityId = resolvedActivityId
        self.resolvedActivityName = resolvedActivityName
        self.didFallbackToUnassigned = didFallbackToUnassigned
    }
}

public enum ImportClassroomPhotosIntentError: Error, LocalizedError, Sendable {
    case noPhotosProvided
    case vaultUnavailable

    public var errorDescription: String? {
        switch self {
        case .noPhotosProvided:
            return "No photos were provided to import."
        case .vaultUnavailable:
            return "Cubby Vault could not be opened."
        }
    }
}

/// Free-Apple-Account-friendly `AppIntent` compiled directly into `CubbyApp` (zero separate
/// extension target, zero App Groups) so teachers can pin a 1-step Apple Shortcut in the iOS
/// Share Sheet for multi-photo Photos.app imports.
public struct ImportClassroomPhotosIntent: AppIntent {
    public static let title: LocalizedStringResource = "Import Classroom Photos"
    public static let description = IntentDescription(
        "Imports selected photos into Cubby Classroom Photos without requiring App Groups."
    )
    public static let openAppWhenRun: Bool = false

    @Parameter(
        title: "Photos",
        description: "One or more photos selected from Photos.app or another app."
    )
    public var photos: [IntentFile]

    @Parameter(
        title: "Photo Activity",
        description: "Optional Photo Activity target. Defaults to today's last-used Activity or Unassigned."
    )
    public var activity: ClassroomPhotoActivityEntity?

    public init() {}

    public init(photos: [IntentFile], activity: ClassroomPhotoActivityEntity? = nil) {
        self.photos = photos
        self.activity = activity
    }

    public func perform() async throws -> some IntentResult & ProvidesDialog {
        let environment = await CubbyIntentEnvironmentRegistry.shared.resolveEnvironment()
        let outcome = try await Self.execute(
            photos: photos,
            activity: activity,
            in: environment
        )
        let count = outcome.importedPhotoIds.count
        let noun = count == 1 ? "photo" : "photos"
        if let name = outcome.resolvedActivityName {
            return .result(dialog: "Imported \(count) \(noun) into \(name).")
        }
        return .result(dialog: "Imported \(count) \(noun) into Unassigned Classroom Photos.")
    }

    /// Executes batch `IntentFile` import against `environment`, defaulting `activity == nil` to
    /// today's sticky last-used Activity or **Unassigned** and falling back safely to
    /// **Unassigned** if an explicit `activity` was deleted.
    @MainActor
    public static func execute(
        photos: [IntentFile],
        activity: ClassroomPhotoActivityEntity?,
        in environment: CubbyAppEnvironment
    ) async throws -> ImportClassroomPhotosOutcome {
        guard !photos.isEmpty else {
            throw ImportClassroomPhotosIntentError.noPhotosProvided
        }

        await environment.bootstrapIfNeeded()
        guard environment.client != nil else {
            throw ImportClassroomPhotosIntentError.vaultUnavailable
        }

        let (stageDir, stagedURLs) = try await CubbyBlockingExecutor.run {
            let dir = FileManager.default.temporaryDirectory
                .appendingPathComponent("cubby-intent-import-\(UUID().uuidString)", isDirectory: true)
            try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)

            do {
                var urls: [URL] = []
                urls.reserveCapacity(photos.count)

                for (index, intentFile) in photos.enumerated() {
                    let itemDir = dir.appendingPathComponent("item-\(index)", isDirectory: true)
                    try FileManager.default.createDirectory(at: itemDir, withIntermediateDirectories: true)

                    let rawFilename = intentFile.filename.trimmingCharacters(in: .whitespacesAndNewlines)
                    let fallbackExt = intentFile.type?.preferredFilenameExtension ?? "jpg"
                    let cleanName = rawFilename.isEmpty
                        ? "photo-\(index + 1).\(fallbackExt)"
                        : ShareStagingStore.sanitizeFilename(
                            rawFilename,
                            fallbackURL: URL(fileURLWithPath: "/photo-\(index + 1).\(fallbackExt)")
                        )
                    let destURL = itemDir.appendingPathComponent(cleanName, isDirectory: false)

                    if let sourceURL = intentFile.fileURL {
                        let accessed = sourceURL.startAccessingSecurityScopedResource()
                        defer {
                            if accessed { sourceURL.stopAccessingSecurityScopedResource() }
                        }
                        if FileManager.default.fileExists(atPath: sourceURL.path) {
                            try autoreleasepool {
                                try FileManager.default.copyItem(at: sourceURL, to: destURL)
                            }
                            urls.append(destURL)
                            continue
                        }
                    }

                    let data = intentFile.data
                    if !data.isEmpty {
                        try data.write(to: destURL, options: .atomic)
                        urls.append(destURL)
                    }
                }
                return (dir, urls)
            } catch {
                try? FileManager.default.removeItem(at: dir)
                throw error
            }
        }

        guard !stagedURLs.isEmpty else {
            try? await CubbyBlockingExecutor.run {
                try? FileManager.default.removeItem(at: stageDir)
            }
            throw ImportClassroomPhotosIntentError.noPhotosProvided
        }

        let result: (photos: [MobileClassroomPhoto], resolvedActivityId: String?, didFallbackToUnassigned: Bool)
        let recentActivities: [MobilePhotoActivitySummary]
        do {
            recentActivities = await environment.loadRecentPhotoActivitiesForImport(limit: 50)
            let targetActivityId: String? = if let activity {
                activity.id
            } else {
                environment.stickyActivityIdForToday()
            }

            result = try await environment.importClassroomPhotosFilesWithFallback(
                fileURLs: stagedURLs,
                requestedActivityId: targetActivityId
            )
        } catch {
            try? await CubbyBlockingExecutor.run {
                try? FileManager.default.removeItem(at: stageDir)
            }
            throw error
        }
        try? await CubbyBlockingExecutor.run {
            try? FileManager.default.removeItem(at: stageDir)
        }

        let resolvedName: String? = if let resolvedId = result.resolvedActivityId {
            recentActivities.first(where: { $0.id == resolvedId })?.name ?? activity?.name
        } else {
            nil
        }

        CubbyLog.ui.info(
            "AppIntent imported count=\(result.photos.count, privacy: .public) fallback=\(result.didFallbackToUnassigned, privacy: .public)"
        )

        return ImportClassroomPhotosOutcome(
            importedPhotoIds: result.photos.map(\.id),
            resolvedActivityId: result.resolvedActivityId,
            resolvedActivityName: resolvedName,
            didFallbackToUnassigned: result.didFallbackToUnassigned
        )
    }
}

public nonisolated struct CubbyAppShortcuts: AppShortcutsProvider {
    public static var appShortcuts: [AppShortcut] {
        AppShortcut(
            intent: ImportClassroomPhotosIntent(),
            phrases: [
                "Import classroom photos into \(.applicationName)",
                "Import photos into \(.applicationName)",
            ],
            shortTitle: "Import Classroom Photos",
            systemImageName: "photo.on.rectangle.angled"
        )
        AppShortcut(
            intent: SaveToCubbyInboxIntent(),
            phrases: [
                "Save to \(.applicationName) Inbox",
                "Convert HTML to PDF in \(.applicationName)",
            ],
            shortTitle: "Save to Cubby Inbox",
            systemImageName: "doc.text.fill"
        )
    }
}
#endif
