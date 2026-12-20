import CoreGraphics
import CubbyClient
import Foundation
import ImageIO
import os

#if canImport(PDFKit)
import PDFKit
#endif

// MARK: - Preparation Value Types

/// File a print job is built from, resolved by `MobilePrintCoordinator` with strict Vault/cache
/// path confinement.
public nonisolated struct MobilePrintSourceDocument: Equatable, Hashable, Sendable {
    public enum Format: String, Equatable, Hashable, Sendable {
        case pdf
        case image
    }

    public let url: URL
    public let format: Format

    public init(url: URL, format: Format) {
        self.url = url
        self.format = format
    }
}

/// Final PDF bytes (page range sliced, scaled, paper-sized on-device with `PDFKit`) plus the
/// printer-side options Rust frames into PJL. `settings.pageRange` is always `nil` here because
/// the range has already been applied to `pdfData`.
public nonisolated struct MobilePreparedPrintJob: Equatable, Sendable {
    public let itemId: String
    public let assetId: String
    public let title: String
    public let pdfData: Data
    public let pageCount: Int
    public let sheetCount: Int
    public let settings: FfiPrintSettings

    public init(
        itemId: String,
        assetId: String,
        title: String,
        pdfData: Data,
        pageCount: Int,
        sheetCount: Int,
        settings: FfiPrintSettings
    ) {
        self.itemId = itemId
        self.assetId = assetId
        self.title = title
        self.pdfData = pdfData
        self.pageCount = pageCount
        self.sheetCount = sheetCount
        self.settings = settings
    }
}

// MARK: - Page Range Parsing & Sheet Estimation

public nonisolated enum MobilePageRangeError: Error, Equatable, Hashable, Sendable, LocalizedError {
    case emptyToken
    case invalidSyntax(String)
    case nonPositivePage(Int)
    case invertedRange(start: Int, end: Int)
    case outOfBounds(page: Int, pageCount: Int)

    public var errorDescription: String? {
        switch self {
        case .emptyToken:
            "Page range contains an empty entry (check commas)."
        case .invalidSyntax(let token):
            "Invalid page range '\(token)'. Use numbers like 1-3, 5."
        case .nonPositivePage:
            "Page numbers must start at 1."
        case .invertedRange(let start, let end):
            "Page range \(start)-\(end) is reversed."
        case .outOfBounds(let page, let pageCount):
            "Page \(page) exceeds this document's \(pageCount) page\(pageCount == 1 ? "" : "s")."
        }
    }
}

/// Pure-Swift, `nonisolated`, `Sendable` on-device PDF & image print preparation pipeline.
///
/// Uses `PDFKit` + `CoreGraphics` + `ImageIO` (available on both iOS 17+ and macOS 14+) so the
/// exact same rendering, page-range slicing, and A4/A3 scaling logic runs on iPhone and in
/// `swift test` on macOS without ever blocking `MainActor`.
public nonisolated enum MobilePdfPrintPreparer: Sendable {
    /// Parses and validates a 1-based page range string such as `"1-3, 5, 8-10"`.
    ///
    /// - Returns: Sorted, deduplicated 1-based page indices, or `nil` when `raw` is `nil`/blank.
    public static func parsePageRange(
        _ raw: String?,
        pageCount: Int? = nil
    ) throws -> [Int]? {
        guard let trimmed = raw?.trimmingCharacters(in: .whitespacesAndNewlines),
              !trimmed.isEmpty
        else {
            return nil
        }

        let tokens = trimmed.split(separator: ",", omittingEmptySubsequences: false)
        var selected: Set<Int> = []

        for rawToken in tokens {
            let token = rawToken.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !token.isEmpty else {
                throw MobilePageRangeError.emptyToken
            }

            if token.contains("-") {
                let bounds = token.split(separator: "-", omittingEmptySubsequences: false)
                guard bounds.count == 2 else {
                    throw MobilePageRangeError.invalidSyntax(token)
                }
                let startStr = bounds[0].trimmingCharacters(in: .whitespacesAndNewlines)
                let endStr = bounds[1].trimmingCharacters(in: .whitespacesAndNewlines)
                guard !startStr.isEmpty, !endStr.isEmpty,
                      let start = Int(startStr),
                      let end = Int(endStr)
                else {
                    throw MobilePageRangeError.invalidSyntax(token)
                }
                if start < 1 {
                    throw MobilePageRangeError.nonPositivePage(start)
                }
                if end < 1 {
                    throw MobilePageRangeError.nonPositivePage(end)
                }
                if start > end {
                    throw MobilePageRangeError.invertedRange(start: start, end: end)
                }
                if let pageCount, end > pageCount {
                    throw MobilePageRangeError.outOfBounds(page: end, pageCount: pageCount)
                }
                for page in start ... end {
                    selected.insert(page)
                }
            } else {
                guard let page = Int(token) else {
                    throw MobilePageRangeError.invalidSyntax(token)
                }
                if page < 1 {
                    throw MobilePageRangeError.nonPositivePage(page)
                }
                if let pageCount, page > pageCount {
                    throw MobilePageRangeError.outOfBounds(page: page, pageCount: pageCount)
                }
                selected.insert(page)
            }
        }

        return selected.sorted()
    }

    /// Computes the exact estimated physical sheet count for a document given its total page count
    /// and resolved settings (accounting for page range, duplex `ceil(pages / 2)`, and copies).
    public static func estimatedSheetCount(
        pageCount: Int,
        settings: FfiPrintSettings
    ) -> Int {
        let copies = Int(settings.copies)
        guard pageCount > 0, copies > 0 else { return 0 }
        let selectedPages: Int
        if let parsed = try? parsePageRange(settings.pageRange, pageCount: pageCount) {
            selectedPages = parsed.count
        } else {
            selectedPages = pageCount
        }
        let sheetsPerCopy = settings.duplexMode.isDuplex
            ? (selectedPages + 1) / 2
            : selectedPages
        return sheetsPerCopy * copies
    }

    /// Inspects the total page count for a local source file off the main thread.
    /// Returns `1` for images, or `PDFDocument.pageCount` for PDFs.
    public static func inspectPageCount(
        at url: URL,
        kind: MobileAssetKind
    ) -> Int? {
        switch kind {
        case .image:
            return FileManager.default.fileExists(atPath: url.path) ? 1 : nil
        case .pdf, .office:
            #if canImport(PDFKit)
            guard let document = PDFDocument(url: url), document.pageCount > 0 else {
                return nil
            }
            return document.pageCount
            #else
            return nil
            #endif
        case .audio, .text, .other:
            return nil
        }
    }

    /// Prepares final PDF bytes for a single item (image wrapping, PDF page-range slicing, and
    /// A4/A3 scaling) off `MainActor`.
    public static func prepareJob(
        source: MobilePrintSourceDocument,
        settings: FfiPrintSettings,
        itemId: String,
        assetId: String,
        title: String
    ) throws -> MobilePreparedPrintJob {
        guard FileManager.default.fileExists(atPath: source.url.path) else {
            throw MobilePrintError.fileMissing(title)
        }

        let prepared: (data: Data, pageCount: Int)
        switch source.format {
        case .image:
            prepared = try renderImageToPDF(url: source.url, settings: settings, title: title)
        case .pdf:
            prepared = try preparePDFDocument(url: source.url, settings: settings, title: title)
        }

        let normalizedSettings = settings.updating(pageRange: .some(nil))

        let sheetCount = estimatedSheetCount(
            pageCount: prepared.pageCount,
            settings: normalizedSettings
        )

        CubbyLog.printing.info(
            "Prepared print job assetId=\(assetId, privacy: .public) pages=\(prepared.pageCount, privacy: .public) sheets=\(sheetCount, privacy: .public) bytes=\(prepared.data.count, privacy: .public)"
        )

        return MobilePreparedPrintJob(
            itemId: itemId,
            assetId: assetId,
            title: title,
            pdfData: prepared.data,
            pageCount: prepared.pageCount,
            sheetCount: sheetCount,
            settings: normalizedSettings
        )
    }

    // MARK: - Image -> PDF Rendering

    private static func renderImageToPDF(
        url: URL,
        settings: FfiPrintSettings,
        title: String
    ) throws -> (data: Data, pageCount: Int) {
        // Validate any page range against a single-page image so out-of-bounds ranges fail fast.
        _ = try parsePageRange(settings.pageRange, pageCount: 1)

        guard let imageSource = CGImageSourceCreateWithURL(url as CFURL, nil),
              let cgImage = CGImageSourceCreateImageAtIndex(imageSource, 0, nil)
        else {
            throw MobilePrintError.invalidDocument("Could not read image '\(title)'.")
        }

        let imageWidth = CGFloat(cgImage.width)
        let imageHeight = CGFloat(cgImage.height)
        guard imageWidth > 0, imageHeight > 0 else {
            throw MobilePrintError.invalidDocument("Image '\(title)' has zero dimensions.")
        }

        let isLandscapeImage = imageWidth > imageHeight
        let targetRect = targetPageRect(
            for: settings.paperSize,
            landscape: isLandscapeImage
        )

        let pdfData = NSMutableData()
        guard let consumer = CGDataConsumer(data: pdfData as CFMutableData) else {
            throw MobilePrintError.invalidDocument("Failed to allocate PDF buffer for '\(title)'.")
        }
        var mediaBox = targetRect
        guard let context = CGContext(consumer: consumer, mediaBox: &mediaBox, nil) else {
            throw MobilePrintError.invalidDocument("Failed to create PDF graphics context for '\(title)'.")
        }

        context.beginPDFPage(nil)
        context.setFillColor(CGColor(gray: 1.0, alpha: 1.0))
        context.fill(targetRect)

        let drawRect: CGRect
        switch settings.scalingMode {
        case .fitToPage:
            let margin: CGFloat = 18.0
            let printable = targetRect.insetBy(dx: margin, dy: margin)
            let scale = min(printable.width / imageWidth, printable.height / imageHeight)
            let fittedWidth = imageWidth * scale
            let fittedHeight = imageHeight * scale
            drawRect = CGRect(
                x: targetRect.midX - fittedWidth / 2.0,
                y: targetRect.midY - fittedHeight / 2.0,
                width: fittedWidth,
                height: fittedHeight
            )

        case .actualSize:
            let dpi = readImageDPI(imageSource: imageSource)
            let widthPoints = imageWidth * 72.0 / dpi.x
            let heightPoints = imageHeight * 72.0 / dpi.y
            drawRect = CGRect(
                x: targetRect.midX - widthPoints / 2.0,
                y: targetRect.midY - heightPoints / 2.0,
                width: widthPoints,
                height: heightPoints
            )
        }

        context.interpolationQuality = .high
        context.draw(cgImage, in: drawRect)
        context.endPDFPage()
        context.closePDF()

        guard pdfData.length > 0 else {
            throw MobilePrintError.invalidDocument("Rendered empty PDF for '\(title)'.")
        }
        return (pdfData as Data, 1)
    }

    private static func readImageDPI(imageSource: CGImageSource) -> (x: CGFloat, y: CGFloat) {
        guard let properties = CGImageSourceCopyPropertiesAtIndex(imageSource, 0, nil) as? [CFString: Any] else {
            return (72.0, 72.0)
        }
        let dpiWidth = (properties[kCGImagePropertyDPIWidth] as? Double) ?? 72.0
        let dpiHeight = (properties[kCGImagePropertyDPIHeight] as? Double) ?? 72.0
        return (
            x: CGFloat(dpiWidth > 1.0 ? dpiWidth : 72.0),
            y: CGFloat(dpiHeight > 1.0 ? dpiHeight : 72.0)
        )
    }

    // MARK: - PDF Slicing & Rescaling

    private static func preparePDFDocument(
        url: URL,
        settings: FfiPrintSettings,
        title: String
    ) throws -> (data: Data, pageCount: Int) {
        #if canImport(PDFKit)
        guard let document = PDFDocument(url: url) else {
            throw MobilePrintError.invalidDocument("Could not open PDF '\(title)'.")
        }
        let totalPages = document.pageCount
        guard totalPages > 0 else {
            throw MobilePrintError.invalidDocument("PDF '\(title)' has no pages.")
        }

        let selectedPages = try parsePageRange(settings.pageRange, pageCount: totalPages)
            ?? Array(1 ... totalPages)
        guard !selectedPages.isEmpty else {
            throw MobilePrintError.invalidDocument("No pages selected for '\(title)'.")
        }

        let needsRescaling = settings.scalingMode == .fitToPage
            || pdfNeedsPaperSizeRescaling(document: document, pages: selectedPages, paperSize: settings.paperSize)
        let isFullDocument = selectedPages.count == totalPages
            && selectedPages.first == 1
            && selectedPages.last == totalPages

        // Fast path: full document at actual size matching target paper size — pass original bytes.
        if isFullDocument && !needsRescaling {
            let originalData = try Data(contentsOf: url)
            guard !originalData.isEmpty else {
                throw MobilePrintError.invalidDocument("PDF '\(title)' is empty.")
            }
            return (originalData, totalPages)
        }

        let outputData = NSMutableData()
        guard let consumer = CGDataConsumer(data: outputData as CFMutableData) else {
            throw MobilePrintError.invalidDocument("Failed to allocate PDF buffer for '\(title)'.")
        }
        var defaultBox = targetPageRect(for: settings.paperSize, landscape: false)
        guard let context = CGContext(consumer: consumer, mediaBox: &defaultBox, nil) else {
            throw MobilePrintError.invalidDocument("Failed to create PDF graphics context for '\(title)'.")
        }

        for oneBasedIndex in selectedPages {
            guard let page = document.page(at: oneBasedIndex - 1) else {
                continue
            }
            let sourceBounds = effectiveRotatedBounds(of: page)
            let isLandscape = sourceBounds.width > sourceBounds.height
            let destRect = needsRescaling
                ? targetPageRect(for: settings.paperSize, landscape: isLandscape)
                : CGRect(origin: .zero, size: sourceBounds.size)

            var pageMediaBox = destRect
            let pageInfo: [CFString: Any] = [
                kCGPDFContextMediaBox: Data(bytes: &pageMediaBox, count: MemoryLayout<CGRect>.size)
            ]
            context.beginPDFPage(pageInfo as CFDictionary)
            context.saveGState()

            if needsRescaling, sourceBounds.width > 0, sourceBounds.height > 0 {
                let scale = min(
                    destRect.width / sourceBounds.width,
                    destRect.height / sourceBounds.height
                )
                let scaledWidth = sourceBounds.width * scale
                let scaledHeight = sourceBounds.height * scale
                let offsetX = (destRect.width - scaledWidth) / 2.0
                let offsetY = (destRect.height - scaledHeight) / 2.0
                context.translateBy(x: offsetX, y: offsetY)
                context.scaleBy(x: scale, y: scale)
            }

            // Normalize page rotation and origin before drawing.
            if let pageRef = page.pageRef {
                let transform = pageRef.getDrawingTransform(
                    .mediaBox,
                    rect: CGRect(origin: .zero, size: sourceBounds.size),
                    rotate: 0,
                    preserveAspectRatio: true
                )
                context.concatenate(transform)
                context.drawPDFPage(pageRef)
            } else {
                page.draw(with: .mediaBox, to: context)
            }

            context.restoreGState()
            context.endPDFPage()
        }

        context.closePDF()

        guard outputData.length > 0 else {
            throw MobilePrintError.invalidDocument("Prepared PDF for '\(title)' was empty.")
        }
        return (outputData as Data, selectedPages.count)
        #else
        throw MobilePrintError.invalidDocument("PDFKit is unavailable on this platform.")
        #endif
    }

    #if canImport(PDFKit)
    private static func effectiveRotatedBounds(of page: PDFPage) -> CGRect {
        let raw = page.bounds(for: .mediaBox)
        let normalizedRotation = ((page.rotation % 360) + 360) % 360
        if normalizedRotation == 90 || normalizedRotation == 270 {
            return CGRect(x: 0, y: 0, width: raw.height, height: raw.width)
        }
        return CGRect(x: 0, y: 0, width: raw.width, height: raw.height)
    }

    private static func pdfNeedsPaperSizeRescaling(
        document: PDFDocument,
        pages: [Int],
        paperSize: FfiPrintPaperSize
    ) -> Bool {
        let tolerance: CGFloat = 18.0
        let targetPortrait = targetPageRect(for: paperSize, landscape: false)
        for index in pages {
            guard let page = document.page(at: index - 1) else { continue }
            let bounds = effectiveRotatedBounds(of: page)
            let shortSide = min(bounds.width, bounds.height)
            let longSide = max(bounds.width, bounds.height)
            let matchesTarget = abs(shortSide - targetPortrait.width) <= tolerance
                && abs(longSide - targetPortrait.height) <= tolerance
            if !matchesTarget {
                return true
            }
        }
        return false
    }
    #endif

    public static func targetPageRect(
        for paperSize: FfiPrintPaperSize,
        landscape: Bool
    ) -> CGRect {
        if landscape {
            return CGRect(
                x: 0,
                y: 0,
                width: paperSize.heightPoints,
                height: paperSize.widthPoints
            )
        }
        return CGRect(
            x: 0,
            y: 0,
            width: paperSize.widthPoints,
            height: paperSize.heightPoints
        )
    }
}
