import CubbyClient
import Darwin
import Foundation
import ImageIO
import zlib

extension ThumbnailRendererPort {
    nonisolated func renderWithOfficeFallback(url: URL, pixelSize: CGSize) async throws -> CGImage? {
        guard ["docx", "pptx", "xlsx"].contains(url.pathExtension.lowercased()) else {
            return try await render(url: url, pixelSize: pixelSize)
        }
        do {
            if let native = try await render(url: url, pixelSize: pixelSize) { return native }
        } catch {
            if error is CancellationError { throw error }
        }
        try Task.checkCancellation()
        let saved = try? await CubbyBlockingExecutor.run {
            try OfficeThumbnail.read(url, pixelSize: pixelSize)
        }
        try Task.checkCancellation()
        return saved
    }
}

/// Read only the ZIP directory and one Office preview. No paths from the package
/// are opened on disk. Unsupported ZIP variants fall back to the file badge.
private nonisolated enum OfficeThumbnail {
    private static let limit = 4 * 1024 * 1024
    private static let names = ["docProps/thumbnail.jpeg", "docProps/thumbnail.jpg", "docProps/thumbnail.png"]

    static func read(_ url: URL, pixelSize: CGSize) throws -> CGImage? {
        // The validated path was canonical. Refuse any symlink swapped in during Quick Look.
        // Foundation standardizes /private/var to /var, itself a system symlink.
        guard let path = realpath(url.path, nil) else { return nil }
        defer { free(path) }
        guard URL(fileURLWithPath: String(cString: path)).standardizedFileURL == url else { return nil }
        let fd = open(path, O_RDONLY | O_CLOEXEC | O_NOFOLLOW_ANY | O_NONBLOCK)
        guard fd >= 0 else { return nil }
        let file = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
        defer { try? file.close() }
        var metadata = stat()
        guard fstat(fd, &metadata) == 0, metadata.st_mode & S_IFMT == S_IFREG else { return nil }
        let length = Int(metadata.st_size)
        // End-of-central-directory record followed by at most a UInt16-sized comment.
        let count = min(length, 22 + 65535)
        guard count >= 22, let tail = try file.bytes(at: length - count, count: count),
              let end = stride(from: count - 22, through: 0, by: -1).first(where: {
                  tail[$0] == 0x50 && tail.u32($0) == 0x06054b50 && $0 + 22 + tail.u16($0 + 20) == count
              }),
              tail.u32(end + 4) == 0, tail.u16(end + 8) == tail.u16(end + 10)
        else { return nil }
        let offset = tail.u32(end + 16)
        let size = tail.u32(end + 12)
        guard size <= limit, offset + size == length - count + end,
              let directory = try file.bytes(at: offset, count: size) else { return nil }

        var entry = 0
        for _ in 0..<tail.u16(end + 10) {
            guard entry + 46 <= size, directory.u32(entry) == 0x02014b50 else { return nil }
            let name = entry + 46
            let nameEnd = name + directory.u16(entry + 28)
            let next = nameEnd + directory.u16(entry + 30) + directory.u16(entry + 32)
            guard next <= size else { return nil }
            if names.contains(where: { directory[name..<nameEnd].elementsEqual($0.utf8) }) {
                guard let data = try extract(file, directory: directory, entry: entry, before: offset,
                                             name: directory[name..<nameEnd]) else { return nil }
                return decode(data, pixelSize: pixelSize)
            }
            entry = next
        }
        return nil
    }

    private static func extract(
        _ file: FileHandle, directory: Data, entry: Int, before offset: Int, name: Data
    ) throws -> Data? {
        let flags = directory.u16(entry + 8)
        let checksum = directory.u32(entry + 16)
        let method = directory.u16(entry + 10)
        let compressed = directory.u32(entry + 20)
        let expanded = directory.u32(entry + 24)
        let local = directory.u32(entry + 42)
        // Only allow compression options, data descriptors and UTF-8 names.
        guard flags & ~0x080e == 0, directory.u16(entry + 34) == 0,
              (1...limit).contains(compressed), (1...limit).contains(expanded),
              local + 30 <= offset, let header = try file.bytes(at: local, count: 30),
              header.u32(0) == 0x04034b50, header.u16(6) == flags, header.u16(8) == method,
              flags & 8 != 0 || (header.u32(14) == checksum && header.u32(18) == compressed &&
                                header.u32(22) == expanded),
              header.u16(26) == name.count,
              let path = try file.bytes(at: local + 30, count: header.u16(26)),
              path == name else { return nil }
        let start = local + 30 + path.count + header.u16(28)
        guard start + compressed <= offset,
              let payload = try file.bytes(at: start, count: compressed),
              let data = unpack(payload, method: method, size: expanded)
        else { return nil }
        let actual = data.withUnsafeBytes { crc32(0, $0.bindMemory(to: UInt8.self).baseAddress, UInt32($0.count)) }
        return actual == checksum ? data : nil
    }

    private static func unpack(_ payload: Data, method: Int, size: Int) -> Data? {
        if method == 0 { return payload.count == size ? payload : nil }
        guard method == 8 else { return nil }
        var stream = z_stream()
        // ZIP entries use raw DEFLATE without the zlib wrapper.
        guard inflateInit2_(&stream, -MAX_WBITS, ZLIB_VERSION, Int32(MemoryLayout<z_stream>.size)) == Z_OK
        else { return nil }
        defer { inflateEnd(&stream) }
        var output = Data(count: size)
        let status = payload.withUnsafeBytes { input in
            output.withUnsafeMutableBytes { result in
                stream.next_in = UnsafeMutablePointer(mutating: input.bindMemory(to: UInt8.self).baseAddress)
                stream.avail_in = UInt32(input.count)
                stream.next_out = result.bindMemory(to: UInt8.self).baseAddress
                stream.avail_out = UInt32(result.count)
                return inflate(&stream, Z_FINISH)
            }
        }
        guard status == Z_STREAM_END, stream.avail_in == 0, stream.avail_out == 0 else { return nil }
        return output
    }

    private static func decode(_ data: Data, pixelSize: CGSize) -> CGImage? {
        guard data.starts(with: [0xff, 0xd8, 0xff]) || data.starts(with: [137, 80, 78, 71, 13, 10, 26, 10]),
              let source = CGImageSourceCreateWithData(data as CFData, nil),
              let info = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
              let width = info[kCGImagePropertyPixelWidth] as? Int,
              let height = info[kCGImagePropertyPixelHeight] as? Int,
              (1...8192).contains(width), (1...8192).contains(height), width * height <= 8_000_000
        else { return nil }
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceThumbnailMaxPixelSize: min(2048, max(pixelSize.width, pixelSize.height))
        ]
        return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
    }
}

private extension FileHandle {
    nonisolated func bytes(at offset: Int, count: Int) throws -> Data? {
        try seek(toOffset: UInt64(offset))
        guard let bytes = try read(upToCount: count), bytes.count == count else { return nil }
        return bytes
    }
}

// Callers check the complete fixed-size ZIP header before accessing fields.
private extension Data {
    nonisolated func u16(_ offset: Int) -> Int {
        withUnsafeBytes { Int(UInt16(littleEndian: $0.loadUnaligned(fromByteOffset: offset, as: UInt16.self))) }
    }

    nonisolated func u32(_ offset: Int) -> Int {
        withUnsafeBytes { Int(UInt32(littleEndian: $0.loadUnaligned(fromByteOffset: offset, as: UInt32.self))) }
    }
}
