import CubbyClient
import Foundation

/// Typed navigation destinations emitted when the teacher taps an inline Cubby result card inside
/// the Gemini tab (wired by Ticket 10's 4-tab Operate UI host).
public nonisolated enum GeminiResultDestination: Codable, Equatable, Hashable, Sendable {
    case openAssetQuickLook(assetId: String)
    case openLesson(lessonId: String)
    case openTimetableDay(isoDate: String)
}

/// Tappable native Cubby result card displayed inline beneath an assistant reply when a tool
/// creates or schedules a domain entity (PDF Asset, Lesson, or Timetable Slot).
public nonisolated struct GeminiResultCard: Identifiable, Codable, Equatable, Hashable, Sendable {
    public let id: String
    public let title: String
    public let subtitle: String
    public let systemImage: String
    public let destination: GeminiResultDestination

    public init(
        id: String = UUID().uuidString,
        title: String,
        subtitle: String,
        systemImage: String,
        destination: GeminiResultDestination
    ) {
        self.id = id
        self.title = title
        self.subtitle = subtitle
        self.systemImage = systemImage
        self.destination = destination
    }
}

/// Quiet, human-readable summary rendered inside collapsible tool-activity pills (zero raw JSON).
public nonisolated struct ToolActivitySummary: Identifiable, Codable, Equatable, Hashable, Sendable {
    public let id: String
    public let toolName: String
    public let displayLabel: String
    public let durationMilliseconds: Int
    public let succeeded: Bool
    public let errorSummary: String?

    public init(
        id: String = UUID().uuidString,
        toolName: String,
        displayLabel: String,
        durationMilliseconds: Int,
        succeeded: Bool,
        errorSummary: String? = nil
    ) {
        self.id = id
        self.toolName = toolName
        self.displayLabel = displayLabel
        self.durationMilliseconds = max(0, durationMilliseconds)
        self.succeeded = succeeded
        self.errorSummary = errorSummary
    }

    public var pillText: String {
        let prefix = succeeded ? "✓" : "✕"
        return "\(prefix) \(displayLabel)"
    }
}

/// One itemized Asset row shown inside `GeminiPrintConfirmationCard` before submitting a print batch.
public nonisolated struct GeminiPrintConfirmationItem: Identifiable, Equatable, Hashable, Sendable {
    public let id: String
    public let title: String
    public let recipe: String

    public init(id: String = UUID().uuidString, title: String, recipe: String) {
        self.id = id
        self.title = title
        self.recipe = recipe
    }
}

/// Structured preview attached to a paused `submit_print_batch` tool call so Gemini renders the
/// native Emerald `GeminiPrintConfirmationCard` instead of a red destructive card.
public nonisolated struct GeminiPrintConfirmationPreview: Equatable, Hashable, Sendable {
    public let printerName: String?
    public let items: [GeminiPrintConfirmationItem]
    public let totalSheets: Int?
    public let warnings: [String]

    public init(
        printerName: String? = nil,
        items: [GeminiPrintConfirmationItem] = [],
        totalSheets: Int? = nil,
        warnings: [String] = []
    ) {
        self.printerName = printerName
        self.items = items
        self.totalSheets = totalSheets
        self.warnings = warnings
    }
}

/// Captures a paused destructive or confirmation-gated MCP tool call (`destructiveHint == true` or
/// `submit_print_batch`) awaiting explicit user confirmation before execution can proceed.
public nonisolated struct PendingToolCall: Identifiable, Equatable, Hashable, Sendable {
    public let id: String
    public let callId: String?
    public let toolName: String
    public let actionTitle: String
    public let affectedItems: [String]
    public let warningDetail: String?
    public let argumentsJSON: String
    public let printPreview: GeminiPrintConfirmationPreview?

    public init(
        id: String = UUID().uuidString,
        callId: String? = nil,
        toolName: String,
        actionTitle: String,
        affectedItems: [String],
        warningDetail: String? = nil,
        argumentsJSON: String,
        printPreview: GeminiPrintConfirmationPreview? = nil
    ) {
        self.id = id
        self.callId = callId
        self.toolName = toolName
        self.actionTitle = actionTitle
        self.affectedItems = affectedItems
        self.warningDetail = warningDetail
        self.argumentsJSON = argumentsJSON
        self.printPreview = printPreview
    }
}

/// User-facing failure state for an assistant turn, distinguishing offline/retryable errors from
/// invalid API keys.
public nonisolated struct GeminiFailure: Equatable, Hashable, Sendable {
    public let message: String
    public let isOffline: Bool
    public let isRetryable: Bool
    public let isUnauthorized: Bool

    public init(
        message: String,
        isOffline: Bool = false,
        isRetryable: Bool = true,
        isUnauthorized: Bool = false
    ) {
        self.message = message
        self.isOffline = isOffline
        self.isRetryable = isRetryable
        self.isUnauthorized = isUnauthorized
    }
}

/// Explicit state machine for the active Gemini co-planner turn (`ADR-0016`).
public nonisolated enum GeminiTurnState: Equatable, Hashable, Sendable {
    case idle
    case streaming
    case awaitingConfirmation(PendingToolCall)
    case executingTool(ToolActivitySummary)
    case failed(GeminiFailure)
}

/// Lightweight attachment metadata persisted alongside a user message in the local SQLite chat DB
/// (keeps binary payloads out of chat history bloat while preserving UI context).
public nonisolated struct GeminiMessageAttachmentMeta: Identifiable, Codable, Equatable, Hashable, Sendable {
    public let id: String
    public let mimeType: String
    public let displayName: String
    public let byteCount: Int

    public init(
        id: String = UUID().uuidString,
        mimeType: String,
        displayName: String,
        byteCount: Int
    ) {
        self.id = id
        self.mimeType = mimeType
        self.displayName = displayName
        self.byteCount = byteCount
    }
}

/// Photo attachment staged in the composer prior to sending a multimodal prompt to Gemini.
public nonisolated struct ComposerImageAttachment: Identifiable, Equatable, Hashable, Sendable {
    public let id: String
    public let mimeType: String
    public let data: Data
    public let displayName: String

    public init(
        id: String = UUID().uuidString,
        mimeType: String,
        data: Data,
        displayName: String
    ) {
        self.id = id
        self.mimeType = mimeType
        self.data = data
        self.displayName = displayName
    }

    public var metadata: GeminiMessageAttachmentMeta {
        GeminiMessageAttachmentMeta(
            id: id,
            mimeType: mimeType,
            displayName: displayName,
            byteCount: data.count
        )
    }

    public var transportAttachment: GeminiAttachment {
        GeminiAttachment(mimeType: mimeType, data: data)
    }
}

/// Persisted message in a local iPhone-only Gemini co-planner thread.
public nonisolated struct GeminiChatMessage: Identifiable, Codable, Equatable, Hashable, Sendable {
    public let id: String
    public let threadId: String
    public let role: GeminiRole
    public var text: String
    public let createdAt: Date
    public var toolActivities: [ToolActivitySummary]
    public var resultCards: [GeminiResultCard]
    public var attachments: [GeminiMessageAttachmentMeta]
    /// Exact Planning Context snapshot sent with this message (preserved immutable in history).
    public var sentContext: PlanningContextSnapshot?
    /// Exact Class Pulse snapshot attached with this message when the Class Pulse pill was ON.
    public var sentClassPulse: PlanningClassPulseSnapshot?
    /// IDs of Temporary Preview materials (`ADR-0018`) rendered inline on this assistant reply.
    public var previewMaterialIds: [String]

    public init(
        id: String = UUID().uuidString,
        threadId: String,
        role: GeminiRole,
        text: String,
        createdAt: Date = Date(),
        toolActivities: [ToolActivitySummary] = [],
        resultCards: [GeminiResultCard] = [],
        attachments: [GeminiMessageAttachmentMeta] = [],
        sentContext: PlanningContextSnapshot? = nil,
        sentClassPulse: PlanningClassPulseSnapshot? = nil,
        previewMaterialIds: [String] = []
    ) {
        self.id = id
        self.threadId = threadId
        self.role = role
        self.text = text
        self.createdAt = createdAt
        self.toolActivities = toolActivities
        self.resultCards = resultCards
        self.attachments = attachments
        self.sentContext = sentContext
        self.sentClassPulse = sentClassPulse
        self.previewMaterialIds = previewMaterialIds
    }

    private enum CodingKeys: String, CodingKey {
        case id
        case threadId
        case role
        case text
        case createdAt
        case toolActivities
        case resultCards
        case attachments
        case sentContext
        case sentClassPulse
        case previewMaterialIds
    }

    public init(from decoder: any Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        id = try container.decode(String.self, forKey: .id)
        threadId = try container.decode(String.self, forKey: .threadId)
        role = try container.decode(GeminiRole.self, forKey: .role)
        text = try container.decode(String.self, forKey: .text)
        createdAt = try container.decode(Date.self, forKey: .createdAt)
        toolActivities = try container.decodeIfPresent([ToolActivitySummary].self, forKey: .toolActivities) ?? []
        resultCards = try container.decodeIfPresent([GeminiResultCard].self, forKey: .resultCards) ?? []
        attachments = try container.decodeIfPresent([GeminiMessageAttachmentMeta].self, forKey: .attachments) ?? []
        sentContext = try container.decodeIfPresent(PlanningContextSnapshot.self, forKey: .sentContext)
        sentClassPulse = try container.decodeIfPresent(PlanningClassPulseSnapshot.self, forKey: .sentClassPulse)
        previewMaterialIds = try container.decodeIfPresent([String].self, forKey: .previewMaterialIds) ?? []
    }
}

/// Active presentation surface of the shared Gemini composer (used to decide when global banners appear).
public nonisolated enum GeminiPresentationMode: Equatable, Hashable, Sendable {
    case hidden
    case lessonSheet(lessonId: String, slot: PlanningSlotOrigin?)
    case geminiTab
}

/// Destination requested by the teacher when switching or starting a Gemini chat.
public nonisolated enum GeminiSessionRequest: Equatable, Hashable, Sendable {
    case generalNewChat
    case classroomTriage(prompt: String)
    case classPulseRefresh(prompt: String)
    case contextualNewChat(lessonId: String, slot: PlanningSlotOrigin?)
    case selectThread(threadId: String)
}

/// Conflict prompt presented BEFORE switching/cancelling when a request or paused confirmation is active.
public nonisolated struct ActiveRequestConflict: Identifiable, Equatable, Hashable, Sendable {
    public let id: String
    public let activeThreadId: String?
    public let activeThreadTitle: String
    public let isAwaitingConfirmation: Bool
    public let pendingDestination: GeminiSessionRequest

    public init(
        id: String = UUID().uuidString,
        activeThreadId: String?,
        activeThreadTitle: String,
        isAwaitingConfirmation: Bool,
        pendingDestination: GeminiSessionRequest
    ) {
        self.id = id
        self.activeThreadId = activeThreadId
        self.activeThreadTitle = activeThreadTitle
        self.isAwaitingConfirmation = isAwaitingConfirmation
        self.pendingDestination = pendingDestination
    }
}

/// Guard identity ensuring a cancelled or superseded turn cannot route or overwrite UI state.
public nonisolated struct GeminiBannerIdentity: Equatable, Hashable, Sendable {
    public let vaultId: String
    public let threadId: String
    public let requestId: String

    public init(vaultId: String, threadId: String, requestId: String) {
        self.vaultId = vaultId
        self.threadId = threadId
        self.requestId = requestId
    }
}

/// Kind of discreet global banner shown when the Gemini sheet/tab is closed.
public nonisolated enum GeminiBannerKind: Equatable, Hashable, Sendable {
    case resultReady(title: String, previewMaterialId: String?)
    case confirmationNeeded(toolName: String, actionTitle: String)
}

/// Global completion or paused-confirmation banner routed back to the originating conversation.
public nonisolated struct GeminiGlobalBanner: Identifiable, Equatable, Hashable, Sendable {
    public let id: String
    public let identity: GeminiBannerIdentity
    public let kind: GeminiBannerKind

    public init(
        id: String = UUID().uuidString,
        identity: GeminiBannerIdentity,
        kind: GeminiBannerKind
    ) {
        self.id = id
        self.identity = identity
        self.kind = kind
    }

    public var message: String {
        switch kind {
        case .resultReady(let title, _):
            let trimmed = title.trimmingCharacters(in: .whitespacesAndNewlines)
            let subject = trimmed.isEmpty ? "Reply" : trimmed
            return "\(subject) is ready"
        case .confirmationNeeded:
            return "Gemini needs your confirmation"
        }
    }

    public var actionLabel: String {
        switch kind {
        case .resultReady: "View"
        case .confirmationNeeded: "Review"
        }
    }
}

/// Persisted multi-day conversation thread header in the local iPhone-only Gemini chat DB.
public nonisolated struct GeminiChatThread: Identifiable, Codable, Equatable, Hashable, Sendable {
    public let id: String
    public var title: String
    public let createdAt: Date
    public var updatedAt: Date
    public var messageCount: Int

    public init(
        id: String = UUID().uuidString,
        title: String,
        createdAt: Date = Date(),
        updatedAt: Date = Date(),
        messageCount: Int = 0
    ) {
        self.id = id
        self.title = title
        self.createdAt = createdAt
        self.updatedAt = updatedAt
        self.messageCount = messageCount
    }
}

public nonisolated enum GeminiThinkingLevel: String, CaseIterable, Codable, Equatable, Hashable, Sendable {
    case minimal
    case low
    case medium
    case high

    public var title: String {
        switch self {
        case .minimal: "Minimal"
        case .low: "Low"
        case .medium: "Medium"
        case .high: "High"
        }
    }

    public var detail: String {
        switch self {
        case .minimal: "Fastest · fewest tokens"
        case .low: "Balanced · low tokens"
        case .medium: "Standard reasoning"
        case .high: "Deepest reasoning"
        }
    }

    public var label: String { "\(title) · \(detail)" }

    /// REST value for `v1beta/models/...:streamGenerateContent` `generationConfig.thinkingConfig.thinkingLevel`.
    public var generateContentValue: String { rawValue.uppercased() }

    /// REST value for `v1beta/interactions` `generation_config.thinking_level`.
    public var interactionsValue: String { rawValue }

    /// Caps standalone PDF code-gen thinking at `low` (or `minimal` when the user chose `minimal`).
    public var pdfValue: String {
        self == .minimal ? "minimal" : "low"
    }
}

public nonisolated enum GeminiDefaults: Sendable {
    public static let defaultModel = "gemini-4-hydrogen"
    public static let defaultPDFModel = "gemini-3.8-flash"
    public static let defaultThinkingLevel: GeminiThinkingLevel = .low
    public static let maxToolRounds = 12
    public static let defaultThreadTitle = "New Planning Chat"
}
