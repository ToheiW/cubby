import CoreGraphics
import Foundation
import ImageIO

/// EXIF-orientation-normalized decoded RGB image with memory-bounded downscaling.
public struct DecodedFaceImage: Sendable {
    /// Original oriented image width in pixels (after EXIF orientation swap).
    public let originalWidth: Int
    /// Original oriented image height in pixels (after EXIF orientation swap).
    public let originalHeight: Int
    /// Decoded working buffer width in pixels (`<= maxDimension`).
    public let decodedWidth: Int
    /// Decoded working buffer height in pixels (`<= maxDimension`).
    public let decodedHeight: Int
    /// Interleaved 8-bit RGB bytes (`decodedWidth * decodedHeight * 3`).
    public let rgbBytes: [UInt8]
}

/// EXIF-orientation-aware image decoder supporting HEIC, JPEG, PNG, and WebP
/// via Apple `ImageIO` with safe downscale caps to keep peak memory flat on
/// 48 MP iPhone captures.
public enum EXIFImageDecoder {
    private static let supportedImageUTIs: Set<String> = [
        "public.jpeg",
        "public.png",
        "public.heic",
        "public.heif",
        "org.webmproject.webp",
        "public.tiff",
        "com.compuserve.gif",
        "com.microsoft.bmp",
    ]

    public static func decode(
        at url: URL,
        maxDimension: Int = FaceModelConstants.maxDecodeDimension
    ) throws -> DecodedFaceImage {
        let fm = FileManager.default
        var isDir: ObjCBool = false
        guard fm.fileExists(atPath: url.path, isDirectory: &isDir), !isDir.boolValue else {
            throw FaceCoreMLError.unreadableImage(
                code: .fileNotFound,
                message: "Image file does not exist: \(url.lastPathComponent)"
            )
        }

        let fileSize: Int64
        do {
            let attrs = try fm.attributesOfItem(atPath: url.path)
            fileSize = (attrs[.size] as? NSNumber)?.int64Value ?? 0
        } catch {
            throw FaceCoreMLError.unreadableImage(
                code: .decodeFailed,
                message: "Cannot stat image file: \(error.localizedDescription)"
            )
        }
        guard fileSize > 0 else {
            throw FaceCoreMLError.unreadableImage(
                code: .emptyImage,
                message: "Image file is empty (0 bytes)."
            )
        }

        let sourceOptions: [CFString: Any] = [
            kCGImageSourceShouldCache: false,
        ]
        guard let imageSource = CGImageSourceCreateWithURL(url as CFURL, sourceOptions as CFDictionary) else {
            throw FaceCoreMLError.unreadableImage(
                code: .corruptImage,
                message: "ImageIO could not open image container."
            )
        }

        guard CGImageSourceGetCount(imageSource) > 0 else {
            throw FaceCoreMLError.unreadableImage(
                code: .corruptImage,
                message: "Image container has zero frames."
            )
        }

        if let uti = CGImageSourceGetType(imageSource) as String?,
           !supportedImageUTIs.contains(uti)
        {
            throw FaceCoreMLError.unreadableImage(
                code: .unsupportedFormat,
                message: "Unsupported image format UTI '\(uti)'."
            )
        }

        // Read oriented original dimensions before bounded thumbnail decode so pixelWidth /
        // pixelHeight reflect the real portrait resolution even when downscaled.
        var originalWidth = 0
        var originalHeight = 0
        if let props = CGImageSourceCopyPropertiesAtIndex(imageSource, 0, nil) as? [CFString: Any] {
            let rawW = (props[kCGImagePropertyPixelWidth] as? NSNumber)?.intValue ?? 0
            let rawH = (props[kCGImagePropertyPixelHeight] as? NSNumber)?.intValue ?? 0
            let orientation = (props[kCGImagePropertyOrientation] as? NSNumber)?.intValue ?? 1
            // Orientations 5..8 rotate by 90°/270°, swapping width and height.
            if (5...8).contains(orientation) {
                originalWidth = rawH
                originalHeight = rawW
            } else {
                originalWidth = rawW
                originalHeight = rawH
            }
        }

        let cap = max(maxDimension, 64)
        let targetMaxPixelSize: Int
        if originalWidth > 0 && originalHeight > 0 {
            targetMaxPixelSize = min(max(originalWidth, originalHeight), cap)
        } else {
            targetMaxPixelSize = cap
        }

        let thumbOptions: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceThumbnailMaxPixelSize: targetMaxPixelSize,
        ]

        guard let cgImage = CGImageSourceCreateThumbnailAtIndex(
            imageSource,
            0,
            thumbOptions as CFDictionary
        ) else {
            throw FaceCoreMLError.unreadableImage(
                code: .corruptImage,
                message: "Failed to decode EXIF-oriented pixels from image."
            )
        }

        let decodedW = cgImage.width
        let decodedH = cgImage.height
        guard decodedW > 0, decodedH > 0 else {
            throw FaceCoreMLError.unreadableImage(
                code: .corruptImage,
                message: "Decoded image has zero dimensions."
            )
        }

        if originalWidth <= 0 || originalHeight <= 0 {
            originalWidth = decodedW
            originalHeight = decodedH
        }

        let rgbBytes = try renderSRGB(cgImage: cgImage, width: decodedW, height: decodedH)
        return DecodedFaceImage(
            originalWidth: originalWidth,
            originalHeight: originalHeight,
            decodedWidth: decodedW,
            decodedHeight: decodedH,
            rgbBytes: rgbBytes
        )
    }

    private static func renderSRGB(
        cgImage: CGImage,
        width: Int,
        height: Int
    ) throws -> [UInt8] {
        guard let colorSpace = CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB() as CGColorSpace? else {
            throw FaceCoreMLError.unreadableImage(
                code: .decodeFailed,
                message: "Failed to initialize sRGB color space."
            )
        }

        let bytesPerRow = width * 4
        var rgba = [UInt8](repeating: 0, count: height * bytesPerRow)
        let bitmapInfo = CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue

        let drew: Bool = rgba.withUnsafeMutableBytes { rawBuf in
            guard let baseAddress = rawBuf.baseAddress,
                  let ctx = CGContext(
                      data: baseAddress,
                      width: width,
                      height: height,
                      bitsPerComponent: 8,
                      bytesPerRow: bytesPerRow,
                      space: colorSpace,
                      bitmapInfo: bitmapInfo
                  )
            else {
                return false
            }
            ctx.interpolationQuality = .high
            ctx.draw(cgImage, in: CGRect(x: 0, y: 0, width: width, height: height))
            return true
        }

        guard drew else {
            throw FaceCoreMLError.unreadableImage(
                code: .decodeFailed,
                message: "Failed to render decoded image into sRGB bitmap."
            )
        }

        let pixelCount = width * height
        var rgb = [UInt8](repeating: 0, count: pixelCount * 3)
        for i in 0..<pixelCount {
            let src = i * 4
            let dst = i * 3
            rgb[dst] = rgba[src]
            rgb[dst + 1] = rgba[src + 1]
            rgb[dst + 2] = rgba[src + 2]
        }
        return rgb
    }
}
