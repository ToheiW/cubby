import Foundation

/// Exact ISO 216 A4 paper dimensions in PDF points (`72 pt/in`) required by `ADR-0016` and
/// Ticket 09 (`render_html_to_pdf_asset`).
public enum A4PaperMetrics: Sendable {
    public static let widthPoints: Double = 595.28
    public static let heightPoints: Double = 841.89
    public static let defaultMarginPoints: Double = 36.0
}

public enum PdfRendererError: Error, Equatable, Hashable, Sendable, LocalizedError {
    case webViewLoadFailed(String)
    case emptyPDF
    case cancelled
    case unsupportedPlatform

    public var errorDescription: String? {
        switch self {
        case .webViewLoadFailed(let message):
            return "Failed to render HTML worksheet in WebView: \(message)"
        case .emptyPDF:
            return "Rendered PDF document contained zero bytes."
        case .cancelled:
            return "PDF rendering was cancelled."
        case .unsupportedPlatform:
            return "Native A4 WebView PDF rendering is unavailable on this platform."
        }
    }
}

/// Thin `@MainActor` / `Sendable` OS port for paginated HTML → A4 PDF rendering (`ADR-0016`).
///
/// Ticket 09's live iOS adapter attaches an offscreen `WKWebView` to a hidden window, awaits
/// `document.fonts.ready` and `requestAnimationFrame`, and paginates via `UIPrintPageRenderer` at
/// exact A4 (`595.28 × 841.89` pt).
public protocol PdfRendererPort: Sendable {
    @MainActor
    func renderHTMLToA4PDF(html: String, baseURL: URL?) async throws -> Data
}
