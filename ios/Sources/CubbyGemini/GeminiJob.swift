import CubbyClient
import Foundation

/// Exactly one active turn per Vault. Never serialize credentials or executable tool descriptors.
nonisolated struct GeminiJob: Codable, Sendable {
    enum Stage: Codable, Sendable {
        case stream
        case tools([GeminiFunctionCall], [GeminiMessagePart])
        case uncertain(String)
        case version(material: String, base: String, refinement: String?, number: Int)
    }

    let request: String
    let thread: String
    let model: String
    let guidance: String
    var stage: Stage
    var user: GeminiChatMessage?
    var assistant: GeminiChatMessage?
    var system = ""
    var contents: [GeminiContentTurn] = []
    var round = 0
    var policy = GeminiToolExecutionPolicy.default
    var interaction: String?
    var approvedBrief: String?
    var previewID: String?
    var retryAt: Date?
    var attempts = 0
}
