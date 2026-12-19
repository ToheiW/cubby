import CubbyClient
import Foundation

/// Pure HTML extraction and filename helpers for turning shared Gemini chat responses or `.html`
/// files into clean A4 PDFs inside the Cubby **Inbox** (zero paid Apple Developer entitlements).
public nonisolated enum HTMLInboxPayloadExtractor: Sendable {
    private static let htmlTagMarkers: [String] = [
        "<!doctype",
        "<html",
        "<head",
        "<body",
        "<div",
        "<section",
        "<article",
        "<main",
        "<table",
        "<style",
        "<h1",
        "<h2",
        "<p",
        "<ul",
        "<ol",
    ]

    /// Extracts HTML from either a raw HTML document/fragment or a Gemini/Markdown fenced code
    /// block (e.g. ```` ```html ... ``` ````). Returns `nil` when the text is plain prose.
    public static func extractHTML(from rawText: String) -> String? {
        let trimmed = rawText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }

        if let fencedHTML = extractFencedHTML(from: trimmed) {
            return fencedHTML
        }

        if looksLikeHTML(trimmed) {
            return trimmed
        }

        return nil
    }

    /// Returns HTML ready for `PdfRendererPort`: extracted HTML when present, or a cleanly
    /// escaped printable A4 HTML document wrapping plain text / Markdown prose.
    public static func preparePrintableHTML(from rawText: String, title: String? = nil) -> String {
        if let extracted = extractHTML(from: rawText) {
            return extracted
        }

        let trimmed = rawText.trimmingCharacters(in: .whitespacesAndNewlines)
        let escapedTitle: String? = title.flatMap { raw in
            let cleaned = raw.trimmingCharacters(in: .whitespacesAndNewlines)
            return cleaned.isEmpty ? nil : escapeHTML(cleaned)
        }

        let paragraphs = trimmed
            .components(separatedBy: "\n\n")
            .map { paragraph in
                let escaped = escapeHTML(paragraph)
                    .replacingOccurrences(of: "\n", with: "<br>")
                return "<p>\(escaped)</p>"
            }
            .joined(separator: "\n")

        let headingBlock = escapedTitle.map { "<h1>\($0)</h1>\n" } ?? ""
        return """
            <!DOCTYPE html>
            <html>
            <head>
            <meta charset="utf-8">
            <style>
            @page { size: 595.28pt 841.89pt; margin: 36pt; }
            body {
              font-family: -apple-system, BlinkMacSystemFont, "PingFang SC", "Helvetica Neue", sans-serif;
              font-size: 12pt;
              line-height: 1.55;
              color: #111827;
              margin: 0;
            }
            h1 {
              font-size: 18pt;
              margin: 0 0 12pt 0;
              padding-bottom: 6pt;
              border-bottom: 1pt solid #d1d5db;
            }
            p {
              margin: 0 0 10pt 0;
              white-space: pre-wrap;
              word-wrap: break-word;
            }
            </style>
            </head>
            <body>
            \(headingBlock)\(paragraphs)
            </body>
            </html>
            """
    }

    /// Infers a human-readable document title from `<title>`, `<h1>`, or a fallback filename.
    public static func inferTitle(fromHTML html: String, fallbackFilename: String? = nil) -> String {
        if let title = firstTagInnerText(named: "title", in: html), !title.isEmpty {
            return title
        }
        if let heading = firstTagInnerText(named: "h1", in: html), !heading.isEmpty {
            return heading
        }
        if let fallbackFilename {
            let base = stripKnownExtensions(from: fallbackFilename)
                .trimmingCharacters(in: .whitespacesAndNewlines)
            if !base.isEmpty {
                return base
            }
        }
        return "Gemini Worksheet"
    }

    /// Produces a sanitized `.pdf` filename suitable for `ingestStagedInboxFile`.
    public static func suggestedPDFFilename(
        preferredName: String? = nil,
        html: String,
        fallbackFilename: String? = nil
    ) -> String {
        let candidateBase: String
        if let preferred = preferredName?.trimmingCharacters(in: .whitespacesAndNewlines),
           !preferred.isEmpty
        {
            candidateBase = stripKnownExtensions(from: preferred)
        } else {
            candidateBase = inferTitle(fromHTML: html, fallbackFilename: fallbackFilename)
        }

        let trimmedBase = candidateBase
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .prefix(80)
        let finalBase = trimmedBase.isEmpty ? "Gemini Worksheet" : String(trimmedBase)
        let rawFilename = "\(finalBase).pdf"
        return ShareStagingStore.sanitizeFilename(
            rawFilename,
            fallbackURL: URL(fileURLWithPath: "/Gemini Worksheet.pdf")
        )
    }

    private static func extractFencedHTML(from text: String) -> String? {
        let pattern = #"```(?:html|htm)?[ \t]*\r?\n([\s\S]*?)```"#
        guard let regex = try? NSRegularExpression(pattern: pattern, options: [.caseInsensitive]) else {
            return nil
        }
        let range = NSRange(text.startIndex..<text.endIndex, in: text)
        let matches = regex.matches(in: text, options: [], range: range)
        for match in matches {
            guard match.numberOfRanges >= 2,
                  let bodyRange = Range(match.range(at: 1), in: text)
            else {
                continue
            }
            let body = String(text[bodyRange]).trimmingCharacters(in: .whitespacesAndNewlines)
            if looksLikeHTML(body) {
                return body
            }
        }
        return nil
    }

    private static func looksLikeHTML(_ text: String) -> Bool {
        let lower = text.lowercased()
        return htmlTagMarkers.contains { lower.contains($0) }
    }

    private static func firstTagInnerText(named tag: String, in html: String) -> String? {
        let pattern = "<\(tag)(?:\\s[^>]*)?>([\\s\\S]*?)</\(tag)>"
        guard let regex = try? NSRegularExpression(pattern: pattern, options: [.caseInsensitive]) else {
            return nil
        }
        let range = NSRange(html.startIndex..<html.endIndex, in: html)
        guard let match = regex.firstMatch(in: html, options: [], range: range),
              match.numberOfRanges >= 2,
              let contentRange = Range(match.range(at: 1), in: html)
        else {
            return nil
        }
        let stripped = String(html[contentRange])
            .replacingOccurrences(of: "<[^>]+>", with: " ", options: .regularExpression)
            .replacingOccurrences(of: "\\s+", with: " ", options: .regularExpression)
            .trimmingCharacters(in: .whitespacesAndNewlines)
        return stripped.isEmpty ? nil : stripped
    }

    private static func stripKnownExtensions(from filename: String) -> String {
        let lastComponent = (filename as NSString).lastPathComponent
        let lower = lastComponent.lowercased()
        for ext in [".html", ".htm", ".xhtml", ".txt", ".md", ".pdf"] {
            if lower.hasSuffix(ext) {
                return String(lastComponent.dropLast(ext.count))
            }
        }
        return lastComponent
    }

    private static func escapeHTML(_ text: String) -> String {
        text
            .replacingOccurrences(of: "&", with: "&amp;")
            .replacingOccurrences(of: "<", with: "&lt;")
            .replacingOccurrences(of: ">", with: "&gt;")
            .replacingOccurrences(of: "\"", with: "&quot;")
    }
}
