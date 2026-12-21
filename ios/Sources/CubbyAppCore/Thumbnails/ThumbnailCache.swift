import CryptoKit
import Foundation
import ImageIO
import UniformTypeIdentifiers

actor ThumbnailCache {
    static let shared = ThumbnailCache(directory: URL.cachesDirectory.appending(path: "CubbyThumbnails"))
    // Keep filesystem calls and ImageIO encoding/decoding on a dedicated GCD queue.
    private nonisolated let queue = DispatchSerialQueue(label: "com.cubby.lessonvault.thumbnails", qos: .userInitiated)
    nonisolated var unownedExecutor: UnownedSerialExecutor { queue.asUnownedSerialExecutor() }

    private let directory: URL
    private let budget = 100_000_000

    // Also charge small failure markers for the disk block they occupy.
    private func diskBytes(_ count: Int) -> Int {
        max(1, (count + 4095) / 4096) * 4096
    }

    private struct Entry {
        let bytes: Int
        var accessed: Date
    }
    private var entries: [String: Entry] = [:]
    private var keysByPath: [String: Set<String>] = [:]
    private var used = 0
    private var indexed = false

    init(directory: URL) {
        self.directory = directory
    }

    func source(for request: ThumbnailRequest) throws -> (url: URL, key: String) {
        try Task.checkCancellation()
        let url = try QuickLookPreviewService.validateAndResolveFileURL(
            localFilePath: request.path, vaultURL: request.vaultURL
        )
        let pixelSize = request.pixelSize
        let values = try url.resourceValues(forKeys: [.fileSizeKey, .contentModificationDateKey])
        guard let bytes = values.fileSize, let modified = values.contentModificationDate else {
            throw CocoaError(.fileReadUnknown)
        }
        let version = "\(modified.timeIntervalSinceReferenceDate.bitPattern)-\(bytes)-\(pixelSize.width)x\(pixelSize.height)"
        let key = SHA256.hash(data: Data("\(version):\(url.path)".utf8)).map { String(format: "%02x", $0) }.joined()
        keysByPath[url.path, default: []].insert(key)
        return (url, key)
    }

    func invalidate(path: String) {
        let normalized = URL(fileURLWithPath: path).standardizedFileURL.path
        let candidateKeys = (keysByPath.removeValue(forKey: path) ?? [])
            .union(keysByPath.removeValue(forKey: normalized) ?? [])
        let manager = FileManager.default
        for key in candidateKeys {
            let file = directory.appending(path: key)
            if manager.fileExists(atPath: file.path) {
                try? manager.removeItem(at: file)
            }
            if let removed = entries.removeValue(forKey: key) {
                used -= removed.bytes
            }
        }
    }

    enum Hit {
        case content(CGImage)
        case unavailable
    }

    func lookup(_ key: String) -> Hit? {
        guard !Task.isCancelled else { return nil }
        let file = directory.appending(path: key)
        guard let data = try? Data(contentsOf: file) else { return nil }
        // Cache file modification time persists access order across launches.
        let now = Date()
        try? FileManager.default.setAttributes([.modificationDate: now], ofItemAtPath: file.path)
        entries[key]?.accessed = now
        if data == Data([0]) { return .unavailable }
        guard let source = CGImageSourceCreateWithData(data as CFData, nil),
              let image = CGImageSourceCreateImageAtIndex(source, 0, [kCGImageSourceShouldCacheImmediately: true] as CFDictionary)
        else { return nil }
        return .content(image)
    }

    func store(_ image: CGImage?, for key: String) throws {
        try Task.checkCancellation()
        let data = NSMutableData()
        if let image {
            guard let destination = CGImageDestinationCreateWithData(data, UTType.png.identifier as CFString, 1, nil)
            else { return }
            CGImageDestinationAddImage(destination, image, nil)
            guard CGImageDestinationFinalize(destination) else { return }
        } else {
            data.append(Data([0]))
        }
        try Task.checkCancellation()
        let bytes = diskBytes(data.length)
        guard bytes <= budget else { return }
        let manager = FileManager.default
        try manager.createDirectory(at: directory, withIntermediateDirectories: true)
        if !indexed { try indexExistingFiles() }
        if let previous = entries.removeValue(forKey: key) { used -= previous.bytes }
        if used + bytes > budget {
            for (name, entry) in entries.sorted(by: { $0.value.accessed < $1.value.accessed }) {
                let victim = directory.appending(path: name)
                if manager.fileExists(atPath: victim.path) { try manager.removeItem(at: victim) }
                entries.removeValue(forKey: name)
                used -= entry.bytes
                if used + bytes <= budget { break }
            }
        }
        try (data as Data).write(to: directory.appending(path: key), options: .atomic)
        entries[key] = Entry(bytes: bytes, accessed: Date())
        used += bytes
    }

    // Only the disposable cache is enumerated, once on the first write.
    private func indexExistingFiles() throws {
        let keys: Set<URLResourceKey> = [.fileSizeKey, .contentModificationDateKey, .isRegularFileKey]
        let files = try FileManager.default.contentsOfDirectory(at: directory, includingPropertiesForKeys: Array(keys))
        for file in files {
            guard let values = try? file.resourceValues(forKeys: keys), values.isRegularFile == true,
                  let size = values.fileSize else { continue }
            let entry = Entry(bytes: diskBytes(size), accessed: values.contentModificationDate ?? .distantPast)
            entries[file.lastPathComponent] = entry
            used += entry.bytes
        }
        indexed = true
    }
}
