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
        return "\(prefix) \(displayLabel) · \(durationMilliseconds) ms"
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

    public init(
        id: String = UUID().uuidString,
        threadId: String,
        role: GeminiRole,
        text: String,
        createdAt: Date = Date(),
        toolActivities: [ToolActivitySummary] = [],
        resultCards: [GeminiResultCard] = [],
        attachments: [GeminiMessageAttachmentMeta] = []
    ) {
        self.id = id
        self.threadId = threadId
        self.role = role
        self.text = text
        self.createdAt = createdAt
        self.toolActivities = toolActivities
        self.resultCards = resultCards
        self.attachments = attachments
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

public nonisolated enum GeminiDefaults: Sendable {
    public static let defaultModel = "gemini-4-hydrogen"
    public static let maxToolRounds = 12
    public static let defaultThreadTitle = "New Planning Chat"
}
