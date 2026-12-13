import CoreGraphics
import CubbyClient
import Foundation
import os

#if canImport(UIKit) && canImport(WebKit)
import UIKit
import WebKit
#endif

/// Pure cross-platform A4 layout geometry, HTML normalization, and fail-closed navigation policy
/// helpers for `WebKitA4PdfRenderer`.
public nonisolated enum A4PrintLayout: Sendable {
    public static var paperRect: CGRect {
        CGRect(
            x: 0,
            y: 0,
            width: A4PaperMetrics.widthPoints,
            height: A4PaperMetrics.heightPoints
        )
    }

    public static func printableRect(
        marginPoints: Double = A4PaperMetrics.defaultMarginPoints
    ) -> CGRect {
        let clamped = max(0, min(marginPoints, 144))
        return paperRect.insetBy(dx: clamped, dy: clamped)
    }

    /// Fail-closed navigation policy for untrusted model-generated worksheet HTML:
    /// - Rejects `nil` URLs.
    /// - Allows only `about:` (`about:blank`, `about:srcdoc`) and `data:` URIs.
    /// - Allows `file://` URLs ONLY when an explicit `file://` `allowedBaseURL` is provided AND
    ///   the symlink-resolved target path stays strictly inside that directory boundary.
    /// - Rejects all external `http://`/`https://` and arbitrary local `file://` URLs.
    public static func shouldAllowNavigation(url: URL?, allowedBaseURL: URL?) -> Bool {
        guard let url else {
            return false
        }
        let scheme = (url.scheme ?? "").lowercased()
        if scheme == "about" || scheme == "data" {
            return true
        }
        if url.isFileURL, let allowedBaseURL, allowedBaseURL.isFileURL {
            let resolvedTarget = url.resolvingSymlinksInPath().standardizedFileURL.path
            let resolvedBase = allowedBaseURL.resolvingSymlinksInPath().standardizedFileURL.path
            let basePrefix = resolvedBase.hasSuffix("/") ? resolvedBase : resolvedBase + "/"
            return resolvedTarget == resolvedBase || resolvedTarget.hasPrefix(basePrefix)
        }
        return false
    }

    /// Ensures HTML fragments receive a clean A4 print document shell and viewport while leaving
    /// complete HTML documents intact (injecting `@page` rules only when absent).
    public static func prepareHTMLDocument(_ rawHTML: String) -> String {
        let trimmed = rawHTML.trimmingCharacters(in: .whitespacesAndNewlines)
        let lower = trimmed.lowercased()

        let baseStyle = """
            <style data-cubby-a4-defaults>
            @page { size: 595.28pt 841.89pt; margin: 0; }
            html, body {
              -webkit-print-color-adjust: exact;
              print-color-adjust: exact;
            }
            </style>
            """

        if lower.contains("<html") {
            if lower.contains("@page") {
                return trimmed
            }
            if let headCloseRange = trimmed.range(of: "</head>", options: [.caseInsensitive]) {
                var result = trimmed
                result.insert(contentsOf: "\n\(baseStyle)\n", at: headCloseRange.lowerBound)
                return result
            }
            return "\(baseStyle)\n\(trimmed)"
        }

        return """
            <!DOCTYPE html>
            <html>
            <head>
            <meta charset="utf-8">
            <meta name="viewport" content="width=device-width, initial-scale=1.0">
            \(baseStyle)
            <style>
            body {
              font-family: -apple-system, BlinkMacSystemFont, "PingFang SC", "Helvetica Neue", sans-serif;
              color: #111827;
              margin: 0;
              line-height: 1.45;
            }
            </style>
            </head>
            <body>
            \(trimmed)
            </body>
            </html>
            """
    }
}

/// Native `@MainActor` HTML -> paginated A4 PDF renderer (`PdfRendererPort`, `ADR-0016`).
///
/// On iOS, attaches a hidden `WKWebView` at exact A4 width (`595.28` pt) to a hidden `UIWindow`,
/// enforces fail-closed local navigation policy, awaits `didFinish`, bounded `document.fonts.ready`,
/// and two `requestAnimationFrame` ticks, paginates via `UIPrintPageRenderer` at exact A4 paper
/// dimensions (`595.28 × 841.89` pt), handles WebContent process termination without hanging, and
/// tears down the hidden WebView cleanly even on error or cancellation.
@MainActor
public final class WebKitA4PdfRenderer: PdfRendererPort {
    public let marginPoints: Double

    public init(marginPoints: Double = A4PaperMetrics.defaultMarginPoints) {
        self.marginPoints = marginPoints
    }

    public func renderHTMLToA4PDF(html: String, baseURL: URL?) async throws -> Data {
        if Task.isCancelled {
            throw PdfRendererError.cancelled
        }

        #if canImport(UIKit) && canImport(WebKit)
        let preparedHTML = A4PrintLayout.prepareHTMLDocument(html)
        let paperRect = A4PrintLayout.paperRect
        let printableRect = A4PrintLayout.printableRect(marginPoints: marginPoints)

        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()

        let webView = WKWebView(frame: paperRect, configuration: config)
        webView.isOpaque = false
        webView.backgroundColor = .white
        webView.scrollView.isScrollEnabled = false

        let hostWindow = Self.makeHiddenHostWindow(frame: paperRect)
        let containerController = UIViewController()
        containerController.view.frame = paperRect
        containerController.view.backgroundColor = .clear
        containerController.view.addSubview(webView)
        hostWindow.rootViewController = containerController
        hostWindow.isHidden = false
        hostWindow.alpha = 0.0
        hostWindow.isUserInteractionEnabled = false

        let delegate = NavigationLoadDelegate(allowedBaseURL: baseURL)
        webView.navigationDelegate = delegate

        defer {
            webView.stopLoading()
            webView.navigationDelegate = nil
            webView.removeFromSuperview()
            hostWindow.isHidden = true
            hostWindow.rootViewController = nil
        }

        CubbyLog.pdf.info(
            "Starting hidden WKWebView A4 PDF render htmlBytes=\(preparedHTML.utf8.count, privacy: .public)"
        )

        try await delegate.load(html: preparedHTML, baseURL: baseURL, in: webView)
        if Task.isCancelled {
            throw PdfRendererError.cancelled
        }

        try await Self.awaitFontsAndLayoutSettle(in: webView)
        if Task.isCancelled {
            throw PdfRendererError.cancelled
        }

        let pdfData = Self.paginateToA4PDF(
            webView: webView,
            paperRect: paperRect,
            printableRect: printableRect
        )

        guard !pdfData.isEmpty else {
            throw PdfRendererError.emptyPDF
        }

        CubbyLog.pdf.info(
            "Completed A4 PDF render pdfBytes=\(pdfData.count, privacy: .public)"
        )
        return pdfData
        #else
        _ = (html, baseURL)
        throw PdfRendererError.unsupportedPlatform
        #endif
    }

    #if canImport(UIKit) && canImport(WebKit)
    private static func makeHiddenHostWindow(frame: CGRect) -> UIWindow {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        let preferredScene =
            scenes.first(where: { $0.activationState == .foregroundActive })
            ?? scenes.first(where: { $0.activationState == .foregroundInactive })
            ?? scenes.first

        let window: UIWindow
        if let scene = preferredScene {
            window = UIWindow(windowScene: scene)
            window.frame = frame
        } else {
            window = UIWindow(frame: frame)
        }
        window.windowLevel = .normal - 1
        window.backgroundColor = .clear
        return window
    }

    private static func awaitFontsAndLayoutSettle(in webView: WKWebView) async throws {
        // Bound `document.fonts.ready` to 2.5 seconds so a stalled @font-face cannot hang rendering.
        let script = """
            if (document.fonts && document.fonts.ready) {
              await Promise.race([
                document.fonts.ready,
                new Promise(resolve => setTimeout(resolve, 2500))
              ]);
            }
            await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
            return true;
            """
        do {
            _ = try await webView.callAsyncJavaScript(
                script,
                arguments: [:],
                in: nil,
                contentWorld: .page
            )
        } catch is CancellationError {
            throw PdfRendererError.cancelled
        } catch {
            if Task.isCancelled {
                throw PdfRendererError.cancelled
            }
            CubbyLog.pdf.notice(
                "Font/RAF settle script returned notice: \(error.localizedDescription, privacy: .public)"
            )
        }
    }

    private static func paginateToA4PDF(
        webView: WKWebView,
        paperRect: CGRect,
        printableRect: CGRect
    ) -> Data {
        let printRenderer = UIPrintPageRenderer()
        printRenderer.setValue(NSValue(cgRect: paperRect), forKey: "paperRect")
        printRenderer.setValue(NSValue(cgRect: printableRect), forKey: "printableRect")
        printRenderer.addPrintFormatter(webView.viewPrintFormatter(), startingAtPageAt: 0)
        printRenderer.prepare(forDrawingPages: NSRange(location: 0, length: printRenderer.numberOfPages))

        let pageCount = printRenderer.numberOfPages
        guard pageCount > 0 else {
            return Data()
        }

        let pdfRenderer = UIGraphicsPDFRenderer(bounds: paperRect)
        return pdfRenderer.pdfData { context in
            for pageIndex in 0 ..< pageCount {
                context.beginPage()
                printRenderer.drawPage(at: pageIndex, in: context.pdfContextBounds)
            }
        }
    }
    #endif
}

#if canImport(UIKit) && canImport(WebKit)
@MainActor
private final class NavigationLoadDelegate: NSObject, WKNavigationDelegate {
    private let allowedBaseURL: URL?
    private var continuation: CheckedContinuation<Void, Error>?
    private var isCancelled = false
    private var isFinished = false

    init(allowedBaseURL: URL?) {
        self.allowedBaseURL = allowedBaseURL
    }

    func load(html: String, baseURL: URL?, in webView: WKWebView) async throws {
        try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
                if self.isCancelled || Task.isCancelled {
                    self.isFinished = true
                    continuation.resume(throwing: PdfRendererError.cancelled)
                    return
                }
                self.continuation = continuation
                webView.loadHTMLString(html, baseURL: baseURL)
            }
        } onCancel: {
            Task { @MainActor [weak self, weak webView] in
                guard let self else { return }
                self.isCancelled = true
                webView?.stopLoading()
                self.finish(with: .failure(PdfRendererError.cancelled))
            }
        }
    }

    private func finish(with result: Result<Void, Error>) {
        guard !isFinished else { return }
        isFinished = true
        guard let continuation else { return }
        self.continuation = nil
        switch result {
        case .success:
            continuation.resume()
        case .failure(let error):
            continuation.resume(throwing: error)
        }
    }

    func webView(
        _ webView: WKWebView,
        decidePolicyFor navigationAction: WKNavigationAction,
        decisionHandler: @escaping @MainActor (WKNavigationActionPolicy) -> Void
    ) {
        let allow = A4PrintLayout.shouldAllowNavigation(
            url: navigationAction.request.url,
            allowedBaseURL: allowedBaseURL
        )
        decisionHandler(allow ? .allow : .cancel)
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        finish(with: .success(()))
    }

    func webView(
        _ webView: WKWebView,
        didFail navigation: WKNavigation!,
        withError error: Error
    ) {
        if isCancelled || Task.isCancelled {
            finish(with: .failure(PdfRendererError.cancelled))
        } else {
            finish(with: .failure(PdfRendererError.webViewLoadFailed(error.localizedDescription)))
        }
    }

    func webView(
        _ webView: WKWebView,
        didFailProvisionalNavigation navigation: WKNavigation!,
        withError error: Error
    ) {
        if isCancelled || Task.isCancelled {
            finish(with: .failure(PdfRendererError.cancelled))
        } else {
            finish(with: .failure(PdfRendererError.webViewLoadFailed(error.localizedDescription)))
        }
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        finish(
            with: .failure(
                PdfRendererError.webViewLoadFailed("Web content process terminated during PDF rendering.")
            )
        )
    }
}
#endif
