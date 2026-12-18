import Foundation

nonisolated struct GeminiModelPreferences: Codable, Sendable {
    // Optional fields preserve preferences saved before newer controls existed.
    var audienceByThread: [String: String]?
    var audienceGuidance: [String: String]?
    var sharedGuidance: String?
    var thinkingLevel: String?
    var preferLocalHTMLPDF: Bool?
    var lastSelected: String?
    var byThread: [String: String] = [:]
    var nicknames: [String: String] = [:]
    var catalog: [String]?
    var keyFingerprint: Data?

    func title(for id: String) -> String {
        if let nickname = nicknames[id] { return nickname }
        let words = id.replacingOccurrences(of: #"^gemini-(4-(?=hydrogen|neon|carbon|argon))?"#,
                                            with: "", options: .regularExpression)
        return words.replacingOccurrences(of: "-", with: " ").capitalized
    }
}
