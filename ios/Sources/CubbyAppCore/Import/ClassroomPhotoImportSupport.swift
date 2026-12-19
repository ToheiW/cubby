import CubbyClient
import Foundation
import UniformTypeIdentifiers

public nonisolated enum IncomingPhotoDestination: Equatable, Hashable, Sendable {
    case classroomPhotos(activityId: String?)
    case inbox
}

public nonisolated struct IncomingStagedPhotoFile: Equatable, Identifiable, Sendable {
    public let id: UUID
    public let stagedURL: URL
    public let originalFilename: String

    public init(id: UUID = UUID(), stagedURL: URL, originalFilename: String) {
        self.id = id
        self.stagedURL = stagedURL
        self.originalFilename = originalFilename
    }
}

public nonisolated struct IncomingPhotoRoutingBatch: Equatable, Identifiable, Sendable {
    public let id: UUID
    public var files: [IncomingStagedPhotoFile]
    public var destination: IncomingPhotoDestination
    public let recentActivities: [MobilePhotoActivitySummary]
    public let stickyTodayActivityId: String?

    public init(
        id: UUID = UUID(),
        files: [IncomingStagedPhotoFile],
        destination: IncomingPhotoDestination,
        recentActivities: [MobilePhotoActivitySummary],
        stickyTodayActivityId: String?
    ) {
        self.id = id
        self.files = files
        self.destination = destination
        self.recentActivities = recentActivities
        self.stickyTodayActivityId = stickyTodayActivityId
    }
}

public nonisolated enum OpenURLRoutingOutcome: Equatable, Sendable {
    case routedToInbox(filename: String, relativePath: String)
    case routedToClassroomPhotos(
        activityId: String?,
        photoIds: [String],
        didFallbackToUnassigned: Bool
    )
}

/// Persists the teacher's sticky last-used **Photo Activity** for today (`YYYY-MM-DD`) in
/// `UserDefaults` (zero App Groups required).
struct RecentPhotoActivityStickyStore {
    private static let activityIdKey = "cubby.classroomPhotos.lastUsedActivityId"
    private static let dateISOKey = "cubby.classroomPhotos.lastUsedActivityDateISO"

    let userDefaults: UserDefaults

    init(userDefaults: UserDefaults = .standard) {
        self.userDefaults = userDefaults
    }

    func record(activityId: String?, dateISO: String) {
        guard let activityId, !activityId.isEmpty else { return }
        userDefaults.set(activityId, forKey: Self.activityIdKey)
        userDefaults.set(dateISO, forKey: Self.dateISOKey)
    }

    func stickyActivityId(
        forToday todayISO: String,
        validActivityIds: Set<String>
    ) -> String? {
        guard let storedId = userDefaults.string(forKey: Self.activityIdKey),
              let storedDate = userDefaults.string(forKey: Self.dateISOKey),
              storedDate == todayISO,
              validActivityIds.contains(storedId)
        else {
            return nil
        }
        return storedId
    }

    func rawStickySelection() -> (activityId: String?, dateISO: String?) {
        (
            userDefaults.string(forKey: Self.activityIdKey),
            userDefaults.string(forKey: Self.dateISOKey)
        )
    }
}

nonisolated enum IncomingFileClassifier {
    private static let knownImageExtensions: Set<String> = [
        "jpg", "jpeg", "png", "heic", "heif", "webp", "gif", "tif", "tiff", "bmp", "dng",
    ]

    private static let knownHTMLExtensions: Set<String> = [
        "html", "htm", "xhtml",
    ]

    static func isHTMLFileURL(_ url: URL) -> Bool {
        let ext = url.pathExtension.lowercased()
        if !ext.isEmpty {
            if knownHTMLExtensions.contains(ext) {
                return true
            }
            if let extType = UTType(filenameExtension: ext), extType.conforms(to: .html) {
                return true
            }
        }
        if let contentType = try? url.resourceValues(forKeys: [.contentTypeKey]).contentType,
           contentType.conforms(to: .html)
        {
            return true
        }
        return false
    }

    static func isImageFileURL(_ url: URL) -> Bool {
        let ext = url.pathExtension.lowercased()
        if !ext.isEmpty {
            if knownImageExtensions.contains(ext) {
                return true
            }
            if let extType = UTType(filenameExtension: ext), extType.conforms(to: .image) {
                return true
            }
        }
        if let contentType = try? url.resourceValues(forKeys: [.contentTypeKey]).contentType,
           contentType.conforms(to: .image)
        {
            return true
        }
        return false
    }

    /// Returns `true` when `url` lives inside the system `Documents/Inbox/` directory created by
    /// iOS when `LSSupportsOpeningDocumentsInPlace = NO`.
    static func isSystemDocumentsInboxURL(_ url: URL) -> Bool {
        let resolved = url.standardizedFileURL
        let parentDir = resolved.deletingLastPathComponent()
        let grandParentDir = parentDir.deletingLastPathComponent()
        return parentDir.lastPathComponent == "Inbox" && grandParentDir.lastPathComponent == "Documents"
    }

    static func stageIncomingFileCopy(from sourceURL: URL) throws -> IncomingStagedPhotoFile {
        let stageDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("cubby-openurl-intake-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: stageDir, withIntermediateDirectories: true)
        let cleanName = ShareStagingStore.sanitizeFilename(
            sourceURL.lastPathComponent,
            fallbackURL: sourceURL
        )
        let destURL = stageDir.appendingPathComponent(cleanName, isDirectory: false)
        try autoreleasepool {
            try FileManager.default.copyItem(at: sourceURL, to: destURL)
        }
        return IncomingStagedPhotoFile(stagedURL: destURL, originalFilename: cleanName)
    }

    static func cleanupStagedFiles(_ files: [IncomingStagedPhotoFile]) {
        let fm = FileManager.default
        for file in files {
            let parent = file.stagedURL.deletingLastPathComponent()
            if parent.lastPathComponent.hasPrefix("cubby-openurl-intake-") {
                try? fm.removeItem(at: parent)
            } else {
                try? fm.removeItem(at: file.stagedURL)
            }
        }
    }
}
