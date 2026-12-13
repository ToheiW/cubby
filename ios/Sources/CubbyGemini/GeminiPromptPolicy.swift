import Foundation

/// Pure, deterministic prompt-policy helpers for intent detection (explicit save/attach/new-tag
/// instructions) and contextual Planning Chat naming.
public nonisolated enum GeminiPromptPolicy: Sendable {
    /// Detects whether the teacher explicitly asked to save the generated material to the Vault
    /// or attach it to a Lesson, or explicitly asked to create new Tags.
    public static func evaluateIntent(
        prompt: String,
        sourceLessonId: String?,
        knownAssetTitlesById: [String: String] = [:]
    ) -> GeminiToolExecutionPolicy {
        let lower = prompt.lowercased()

        let negatedAttach = matchesAny(
            lower,
            patterns: [
                #"\b(?:don't|do\s+not|without|never|not|no\s+need\s+to)\s+(?:automatically\s+)?(?:attach|attaching|link|linking)\b"#,
            ]
        )
        let negatedSave = matchesAny(
            lower,
            patterns: [
                #"\b(?:don't|do\s+not|without|never|not|no\s+need\s+to)\s+(?:automatically\s+)?(?:save|saving)\b"#,
            ]
        )

        let explicitAttach = !negatedAttach && matchesAny(
            lower,
            patterns: [
                #"\battach\b"#,
                #"\b(?:link|add)\b[^.!?\n]{0,60}\bto\s+(?:this\s+|the\s+)?lesson\b"#,
            ]
        )

        let explicitSave = explicitAttach || (!negatedSave && matchesAny(
            lower,
            patterns: [
                #"\bsave\b[^.!?\n]{0,60}\bto\s+(?:my\s+|the\s+)?(?:vault|library|cubby)\b"#,
                #"\bsave\b[^.!?\n]{0,60}\bas\s+an?\s+asset\b"#,
                #"\bsave\s+(?:this|the|my)\s+(?:worksheet|flashcards|homework|handout|sheet|pdf|file|material)\b"#,
                #"\bsave\s+directly\b"#,
            ]
        ))

        let negatedNewTags = matchesAny(
            lower,
            patterns: [
                #"\b(?:don't|do\s+not|without|never|not)\s+(?:create|creating|add|adding|make|making)\s+(?:a\s+|any\s+)?new\s+tags?\b"#,
            ]
        )
        let allowNewTags = !negatedNewTags && matchesAny(
            lower,
            patterns: [
                #"\b(?:create|add|make)\s+(?:a\s+|the\s+)?(?:new\s+)?tags?\b"#,
                #"\bwith\s+(?:a\s+|the\s+)?new\s+tags?\b"#,
            ]
        )

        return GeminiToolExecutionPolicy(
            explicitSaveRequested: explicitSave,
            explicitAttachRequested: explicitAttach,
            allowNewTags: allowNewTags,
            sourceLessonId: sourceLessonId,
            knownAssetTitlesById: knownAssetTitlesById
        )
    }

    /// Names a contextual chat `"Lesson title · Request type"` (when a shortcut was used) or
    /// `"Lesson title · <shortened first message>"` for freeform requests.
    public static func deriveThreadTitle(
        prompt: String,
        fallbackAttachmentName: String?,
        context: PlanningContextSnapshot?,
        shortcut: PlanningShortcut?
    ) -> String {
        let singleLine = prompt
            .replacingOccurrences(of: "\n", with: " ")
            .trimmingCharacters(in: .whitespacesAndNewlines)

        if let context {
            let lessonTitle = context.lessonTitle.trimmingCharacters(in: .whitespacesAndNewlines)
            if !lessonTitle.isEmpty {
                if let shortcut {
                    return "\(lessonTitle) · \(shortcut.title)"
                }
                let suffixSource = singleLine.isEmpty
                    ? (fallbackAttachmentName ?? "Planning")
                    : singleLine
                let shortened = suffixSource.count <= 32
                    ? suffixSource
                    : String(suffixSource.prefix(31)) + "…"
                return "\(lessonTitle) · \(shortened)"
            }
        }

        let effective = singleLine.isEmpty
            ? (fallbackAttachmentName ?? GeminiDefaults.defaultThreadTitle)
            : singleLine
        if effective.count <= 48 {
            return effective
        }
        return String(effective.prefix(47)) + "…"
    }

    private static func matchesAny(_ text: String, patterns: [String]) -> Bool {
        for pattern in patterns {
            if text.range(of: pattern, options: .regularExpression) != nil {
                return true
            }
        }
        return false
    }
}
