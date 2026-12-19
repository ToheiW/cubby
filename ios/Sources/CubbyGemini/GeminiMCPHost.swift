import CubbyClient
import Foundation
import os

/// Sanitizer that converts standard MCP JSON Schema objects into the strict subset accepted by the
/// Gemini `functionDeclarations.parameters` API (stripping `additionalProperties`, `$schema`,
/// `minItems`, etc. while preserving every property key inside `"properties"`).
public nonisolated enum GeminiSchemaSanitizer: Sendable {
    public static func sanitizeSchemaJSONString(_ raw: String) -> [String: Any]? {
        guard let data = raw.data(using: .utf8),
            let parsed = try? JSONSerialization.jsonObject(with: data),
            let object = parsed as? [String: Any]
        else {
            return nil
        }
        return sanitizeSchemaObject(object)
    }

    public static func sanitizeSchemaToJSONString(_ raw: String) -> String {
        guard let sanitized = sanitizeSchemaJSONString(raw),
            let data = try? JSONSerialization.data(withJSONObject: sanitized, options: [.sortedKeys])
        else {
            return #"{"type":"object"}"#
        }
        return String(decoding: data, as: UTF8.self)
    }

    private static func sanitizeSchemaObject(_ schema: [String: Any]) -> [String: Any] {
        var result: [String: Any] = [:]

        if let typeString = schema["type"] as? String {
            result["type"] = typeString.lowercased()
        } else if let typeArray = schema["type"] as? [String] {
            let nonNullTypes = typeArray.filter { $0.lowercased() != "null" }
            if let primary = nonNullTypes.first {
                result["type"] = primary.lowercased()
            }
            if typeArray.contains(where: { $0.lowercased() == "null" }) {
                result["nullable"] = true
            }
        }

        if let description = schema["description"] as? String, !description.isEmpty {
            result["description"] = description
        }

        if let nullable = schema["nullable"] as? Bool, nullable {
            result["nullable"] = true
        }

        if let enumValues = schema["enum"] as? [Any], !enumValues.isEmpty {
            let stringValues = enumValues.compactMap { value -> String? in
                if let str = value as? String { return str }
                return nil
            }
            if !stringValues.isEmpty {
                result["enum"] = stringValues
                if result["type"] == nil {
                    result["type"] = "string"
                }
            }
        }

        if let properties = schema["properties"] as? [String: Any], !properties.isEmpty {
            var sanitizedProps: [String: Any] = [:]
            for (propName, propValue) in properties {
                if let propSchema = propValue as? [String: Any] {
                    sanitizedProps[propName] = sanitizeSchemaObject(propSchema)
                }
            }
            if !sanitizedProps.isEmpty {
                result["properties"] = sanitizedProps
                if result["type"] == nil {
                    result["type"] = "object"
                }
            }
        }

        if let required = schema["required"] as? [String], !required.isEmpty {
            if let props = result["properties"] as? [String: Any] {
                let validRequired = required.filter { props[$0] != nil }
                if !validRequired.isEmpty {
                    result["required"] = validRequired
                }
            } else {
                result["required"] = required
            }
        }

        if let items = schema["items"] as? [String: Any] {
            result["items"] = sanitizeSchemaObject(items)
            if result["type"] == nil {
                result["type"] = "array"
            }
        }

        if result["type"] == nil {
            result["type"] = "object"
        }

        return result
    }
}

public nonisolated struct GeminiMCPToolDescriptor: Equatable, Hashable, Sendable {
    public let name: String
    public let description: String
    public let parametersJSON: String
    public let readOnlyHint: Bool
    public let destructiveHint: Bool
    public let isNativeTool: Bool

    public init(
        name: String,
        description: String,
        parametersJSON: String,
        readOnlyHint: Bool,
        destructiveHint: Bool,
        isNativeTool: Bool = false
    ) {
        self.name = name
        self.description = description
        self.parametersJSON = parametersJSON
        self.readOnlyHint = readOnlyHint
        self.destructiveHint = destructiveHint
        self.isNativeTool = isNativeTool
    }

    public var geminiDeclaration: GeminiToolDeclaration {
        GeminiToolDeclaration(
            name: name,
            description: description,
            parametersJSON: parametersJSON
        )
    }
}

/// Domain-scoped optional MCP tool groups loaded on demand to keep per-turn tool schema tokens small.
public nonisolated enum GeminiToolGroup: String, CaseIterable, Codable, Equatable, Hashable, Sendable {
    case vaultWrite = "vault_write"
    case timetable = "timetable"
    case calendar = "calendar"
    case classroom = "classroom"
    case printing = "printing"

    public static func group(for toolName: String) -> GeminiToolGroup? {
        switch toolName {
        case "create_lesson", "update_lesson", "create_theme", "update_theme", "rename_tag",
             "save_generated_file_asset", "create_text_asset", "update_asset", "manage_asset_group",
             "list_inbox", "file_inbox_items", "trash_inbox_items",
             "add_lesson_reflection", "update_lesson_reflection", "delete_lesson_reflection":
            return .vaultWrite
        case "get_schedule_template", "list_timetable_weeks", "get_timetable_week",
             "schedule_timetable_items", "update_timetable_slot", "manage_timetable_week",
             "get_weekly_prep_checklist", "set_weekly_prep_step", "update_weekly_prep_steps",
             "update_asset_prep_config":
            return .timetable
        case "list_calendar_events", "create_calendar_event", "update_calendar_event",
             "delete_calendar_event", "list_calendar_todos", "create_calendar_todo",
             "update_calendar_todo", "set_calendar_todo_completed", "delete_calendar_todo":
            return .calendar
        case "get_classroom_roster", "get_coverage_radar", "list_observations",
             "list_unsorted_notes", "list_monthly_reports", "get_monthly_report",
             "list_photo_activities", "get_semester_photo_report_summary",
             "create_observation", "update_observation", "capture_unsorted_note",
             "triage_unsorted_note", "upsert_collation_group", "save_monthly_report_draft",
             "delete_observation", "dismiss_unsorted_note",
             "update_class_teaching_pulse":
            return .classroom
        case "list_print_profiles", "printer_status", "plan_timetable_day_print",
             "plan_timetable_week_print", "plan_asset_print_batch", "submit_print_batch",
             "update_asset_print_settings":
            return .printing
        default:
            return nil
        }
    }

    /// Pre-enables obvious domain tool groups from the teacher's prompt/context so those workflows
    /// avoid an extra `enable_tool_group` round while keeping standalone PDF/planning turns lean.
    public static func inferred(
        from prompt: String,
        hasSlotContext: Bool,
        isClassroomThread: Bool,
        explicitSaveRequested: Bool
    ) -> Set<GeminiToolGroup> {
        let lower = prompt.lowercased()
        var groups: Set<GeminiToolGroup> = []

        if explicitSaveRequested
            || matches(lower, anyOf: ["inbox", "triage", "theme", "rename tag", "asset group", "create a lesson", "update lesson", "update the lesson", "trash", "save to vault", "save to the vault", "attach to", "reflection", "reflections"])
        {
            groups.insert(.vaultWrite)
        }
        if hasSlotContext
            || matches(lower, anyOf: ["timetable", "schedule", "slot", "prep checklist", "weekly prep", "prep step", "day off", "next week", "this week"])
        {
            groups.insert(.timetable)
        }
        if matches(lower, anyOf: ["calendar", "todo", "to-do", "reminder", "event", "due date"]) {
            groups.insert(.calendar)
        }
        if isClassroomThread
            || matches(lower, anyOf: ["roster", "student", "observation", "unsorted note", "monthly report", "coverage radar", "learning domain", "photo activit", "collation", "class pulse", "teaching pulse", "@"])
        {
            groups.insert(.classroom)
        }
        if matches(lower, anyOf: ["copier", "printer", "print batch", "print profile", "send to print", "print this", "print the"]) {
            groups.insert(.printing)
        }
        return groups
    }

    private static func matches(_ lower: String, anyOf needles: [String]) -> Bool {
        needles.contains { lower.contains($0) }
    }
}

public nonisolated struct GeminiMCPCatalog: Equatable, Sendable {
    public let descriptors: [GeminiMCPToolDescriptor]
    private let byName: [String: GeminiMCPToolDescriptor]

    public init(descriptors: [GeminiMCPToolDescriptor]) {
        self.descriptors = descriptors
        var map: [String: GeminiMCPToolDescriptor] = [:]
        map.reserveCapacity(descriptors.count)
        for descriptor in descriptors {
            map[descriptor.name] = descriptor
        }
        self.byName = map
    }

    public func descriptor(for name: String) -> GeminiMCPToolDescriptor? {
        byName[name]
    }

    public var geminiDeclarations: [GeminiToolDeclaration] {
        descriptors.map(\.geminiDeclaration)
    }

    /// Returns only core tools plus tools in `enabledGroups` (and `enable_tool_group` when any
    /// optional group remains unloaded) to cut ~70-85% of per-request tool schema tokens.
    public func geminiDeclarations(enabledGroups: Set<GeminiToolGroup>) -> [GeminiToolDeclaration] {
        let allOptionalEnabled = enabledGroups.count >= GeminiToolGroup.allCases.count
        return descriptors.compactMap { descriptor -> GeminiToolDeclaration? in
            if descriptor.name == GeminiMCPHost.enableToolGroupToolName {
                return allOptionalEnabled ? nil : descriptor.geminiDeclaration
            }
            guard let group = GeminiToolGroup.group(for: descriptor.name) else {
                return descriptor.geminiDeclaration
            }
            return enabledGroups.contains(group) ? descriptor.geminiDeclaration : nil
        }
    }
}

public nonisolated enum GeminiToolSafetyDecision: Equatable, Sendable {
    case autoExecute(GeminiMCPToolDescriptor)
    case requiresConfirmation(GeminiMCPToolDescriptor)
    case unknownTool(String)
}

/// Unsaved A4 PDF material produced by a PDF tool call under preview-by-default (`ADR-0018`).
public nonisolated struct GeneratedPreviewDraft: Equatable, Sendable {
    public let title: String
    public let filename: String
    public let pdfData: Data
    public let notesMarkdown: String
    public let suggestedTags: [String]
    public let instructions: String
    public let generationMode: PreviewGenerationMode
    public let savedAssetId: String?
    public let attachedLessonId: String?

    public init(
        title: String,
        filename: String,
        pdfData: Data,
        notesMarkdown: String,
        suggestedTags: [String],
        instructions: String,
        generationMode: PreviewGenerationMode,
        savedAssetId: String? = nil,
        attachedLessonId: String? = nil
    ) {
        self.title = title
        self.filename = filename
        self.pdfData = pdfData
        self.notesMarkdown = notesMarkdown
        self.suggestedTags = suggestedTags
        self.instructions = instructions
        self.generationMode = generationMode
        self.savedAssetId = savedAssetId
        self.attachedLessonId = attachedLessonId
    }
}

/// Turn-level policy passed into `GeminiMCPHost.executeTool` to enforce preview-by-default,
/// explicit save/attach intent, destination resolution, and existing-Tag-only suggestions.
public nonisolated struct GeminiToolExecutionPolicy: Codable, Equatable, Sendable {
    public let explicitSaveRequested: Bool
    public let explicitAttachRequested: Bool
    public let allowNewTags: Bool
    public let sourceLessonId: String?
    public let knownAssetTitlesById: [String: String]

    public init(
        explicitSaveRequested: Bool = false,
        explicitAttachRequested: Bool = false,
        allowNewTags: Bool = false,
        sourceLessonId: String? = nil,
        knownAssetTitlesById: [String: String] = [:]
    ) {
        self.explicitSaveRequested = explicitSaveRequested
        self.explicitAttachRequested = explicitAttachRequested
        self.allowNewTags = allowNewTags
        self.sourceLessonId = sourceLessonId
        self.knownAssetTitlesById = knownAssetTitlesById
    }

    public static let `default` = GeminiToolExecutionPolicy()
}

public nonisolated struct GeminiMCPExecutionOutcome: Equatable, Sendable {
    public let responseJSON: String
    public let didMutateVault: Bool
    public let succeeded: Bool
    public let errorSummary: String?
    public let resultCards: [GeminiResultCard]
    public let generatedPreview: GeneratedPreviewDraft?
    public let activityLabelOverride: String?

    public init(
        responseJSON: String,
        didMutateVault: Bool,
        succeeded: Bool,
        errorSummary: String? = nil,
        resultCards: [GeminiResultCard] = [],
        generatedPreview: GeneratedPreviewDraft? = nil,
        activityLabelOverride: String? = nil
    ) {
        self.responseJSON = responseJSON
        self.didMutateVault = didMutateVault
        self.succeeded = succeeded
        self.errorSummary = errorSummary
        self.resultCards = resultCards
        self.generatedPreview = generatedPreview
        self.activityLabelOverride = activityLabelOverride
    }
}

/// In-process embedded MCP host bridging Gemini tool calls to the real Rust `McpServer`
/// (`McpMode::EmbeddedMobile`) via `CubbyClient` plus the direct Gemini and local HTML PDF tools.
public nonisolated enum GeminiMCPHost: Sendable {
    public static let generatePDFToolName = "generate_pdf_asset"
    public static let renderHTMLToPDFAssetToolName = "render_html_to_pdf_asset"
    public static let enableToolGroupToolName = "enable_tool_group"

    /// Loads the active `McpMode::EmbeddedMobile` tool catalog directly from Rust `CubbyClient`
    /// and appends the PDF and dynamic tool-group loader tools.
    public static func loadCatalog(client: CubbyClient) async throws -> GeminiMCPCatalog {
        let rawJSON = try await client.mcpListToolsJSON()
        var descriptors = try parseToolDefinitions(from: rawJSON)
        descriptors.append(pdfDescriptor(direct: true))
        descriptors.append(pdfDescriptor(direct: false))
        descriptors.append(enableToolGroupDescriptor())
        CubbyLog.gemini.info(
            "Loaded embedded MCP tool catalog count=\(descriptors.count, privacy: .public)"
        )
        return GeminiMCPCatalog(descriptors: descriptors)
    }

    public static func augmentedSystemInstruction(
        from client: CubbyClient,
        preferLocalHTMLPDF: Bool = false
    ) -> String {
        let base = client.mcpInstructions
        let pdfRule: String
        if preferLocalHTMLPDF {
            pdfRule = "For printable worksheets, flashcards, letters, checklists, or handouts, prefer \(renderHTMLToPDFAssetToolName) with clean self-contained A4 HTML/CSS (inline SVG for simple illustrations) so iPhone renders locally with zero extra API calls; use \(generatePDFToolName) only if asked for ReportLab/Python PDF or complex vector art. Skip get_vault_overview unless you need Vault data or saving/attaching."
        } else {
            pdfRule = "For printables (worksheets, flashcards, colouring pages, letters, handouts), call \(generatePDFToolName) directly with a complete standalone brief—skip get_vault_overview unless you need Vault data or saving/attaching. Use \(renderHTMLToPDFAssetToolName) only if local HTML rendering is requested."
        }
        let mobileAddendum = """
            \(pdfRule) Include clear cutting guides on flashcards unless told otherwise.
            PDFs default to Temporary Previews (do not claim saved unless saved_to_vault: true); save/attach only when asked, and ask which Lesson if ambiguous. Suggest existing Tags only unless asked to create new ones. Use inspect_item on demand for unattached Assets. Call \(enableToolGroupToolName) if you need unloaded vault_write, timetable, calendar, classroom, or printing tools. If PDF generation fails, report without retrying. Keep replies concise, warm, and practical.
            """
        return "\(base)\n\n\(mobileAddendum)"
    }

    /// Fail-closed safety classifier:
    /// - Unknown tools are NEVER auto-executed.
    /// - Tools with `destructiveHint == true`, `submit_print_batch`, `delete_observation`,
    ///   `delete_lesson_reflection`, `dismiss_unsorted_note`, `save_monthly_report_draft` with
    ///   `overwrite_teacher_edited == true`, or `update_class_teaching_pulse` with
    ///   `overwrite_teacher_edited == true` MUST pause for explicit confirmation.
    /// - Only known tools explicitly marked `destructiveHint == false` (and not conditionally
    ///   gated) auto-execute.
    public static func evaluateSafety(
        for call: GeminiFunctionCall,
        in catalog: GeminiMCPCatalog
    ) -> GeminiToolSafetyDecision {
        guard let descriptor = catalog.descriptor(for: call.name) else {
            return .unknownTool(call.name)
        }
        if descriptor.destructiveHint
            || descriptor.name == "submit_print_batch"
            || descriptor.name == "delete_observation"
            || descriptor.name == "delete_lesson_reflection"
            || descriptor.name == "dismiss_unsorted_note"
            || ((descriptor.name == "save_monthly_report_draft"
                || descriptor.name == "update_class_teaching_pulse")
                && isTeacherEditedOverwriteRequested(argumentsJSON: call.argumentsJSON))
        {
            return .requiresConfirmation(descriptor)
        }
        return .autoExecute(descriptor)
    }

    private static func isTeacherEditedOverwriteRequested(argumentsJSON: String) -> Bool {
        guard let args = parseJSONObject(argumentsJSON) else {
            return false
        }
        if let value = args["overwrite_teacher_edited"] as? Bool, value {
            return true
        }
        if let value = args["overwriteTeacherEdited"] as? Bool, value {
            return true
        }
        return false
    }

    /// Resolves human-readable affected items (looking up titles from the local Vault when only an
    /// ID is supplied, or matching a `plan_token` against prior `plan_*` tool responses in
    /// `loopContents` for `submit_print_batch`) so the native confirmation card clearly names what
    /// will be printed, deleted, or trashed.
    public static func buildPendingToolCall(
        call: GeminiFunctionCall,
        descriptor: GeminiMCPToolDescriptor,
        client: CubbyClient,
        loopContents: [GeminiContentTurn] = []
    ) async -> PendingToolCall {
        let args = parseJSONObject(call.argumentsJSON) ?? [:]
        var affectedItems: [String] = []
        var warningDetail: String?
        var printPreview: GeminiPrintConfirmationPreview?

        switch descriptor.name {
        case "submit_print_batch":
            let planPayload = resolvePrintPlanPayload(
                from: args,
                loopContents: loopContents
            ) ?? args

            let printerName = (planPayload["printer_name"] as? String)
                ?? (planPayload["printerName"] as? String)
                ?? ((planPayload["printer"] as? [String: Any])?["name"] as? String)
                ?? (args["printer_name"] as? String)
                ?? (args["printerName"] as? String)

            let totalSheets = (planPayload["total_sheets"] as? Int)
                ?? (planPayload["totalSheets"] as? Int)
                ?? (planPayload["totalEstimatedSheets"] as? Int)
                ?? (planPayload["total_estimated_sheets"] as? Int)
                ?? (planPayload["estimated_total_sheets"] as? Int)
                ?? (planPayload["estimatedTotalSheets"] as? Int)
                ?? (args["total_sheets"] as? Int)
                ?? (args["totalSheets"] as? Int)

            let warnings = extractPrintWarnings(from: planPayload)
            var previewItems: [GeminiPrintConfirmationItem] = []

            let rawItems = (planPayload["items"] as? [[String: Any]])
                ?? (planPayload["printable_items"] as? [[String: Any]])
                ?? (planPayload["printableItems"] as? [[String: Any]])
                ?? (args["items"] as? [[String: Any]])
                ?? []

            for entry in rawItems {
                let title = (entry["title"] as? String)
                    ?? (entry["label"] as? String)
                    ?? (entry["asset_title"] as? String)
                    ?? (entry["assetTitle"] as? String)
                    ?? (entry["asset_id"] as? String)
                    ?? (entry["assetId"] as? String)
                    ?? "Asset"
                let recipe = formatPrintItemRecipe(from: entry)
                previewItems.append(GeminiPrintConfirmationItem(title: title, recipe: recipe))
                affectedItems.append(recipe.isEmpty ? title : "\(title) — \(recipe)")
            }

            if previewItems.isEmpty,
               let summary = (planPayload["summary"] as? String) ?? (args["summary"] as? String),
               !summary.isEmpty
            {
                previewItems.append(GeminiPrintConfirmationItem(title: summary, recipe: ""))
                affectedItems.append(summary)
            }

            printPreview = GeminiPrintConfirmationPreview(
                printerName: printerName,
                items: previewItems,
                totalSheets: totalSheets,
                warnings: warnings
            )
            warningDetail = warnings.isEmpty ? nil : warnings.joined(separator: "\n")

        case "trash_inbox_items":
            if let paths = args["relative_paths"] as? [String], !paths.isEmpty {
                affectedItems = paths
            }
            warningDetail = "These Inbox files will be removed from the local Inbox."

        case "delete_calendar_todo":
            if let todoId = args["id"] as? String, !todoId.isEmpty {
                if let resolvedTitle = await lookupTodoTitle(id: todoId, client: client) {
                    affectedItems = ["Todo: \(resolvedTitle)"]
                } else {
                    affectedItems = ["Todo (\(todoId))"]
                }
            }
            warningDetail = "This Todo will be permanently deleted from your Vault."

        case "delete_calendar_event":
            if let eventId = args["id"] as? String, !eventId.isEmpty {
                if let resolvedTitle = await lookupCalendarEventTitle(id: eventId, client: client) {
                    affectedItems = ["Calendar Event: \(resolvedTitle)"]
                } else {
                    affectedItems = ["Calendar Event (\(eventId))"]
                }
            }
            let deleteLinked = (args["deleteLinkedTodos"] as? Bool) ?? false
            warningDetail = deleteLinked
                ? "All Todos linked to this Calendar Event will also be permanently deleted."
                : "Linked Todos will be kept as standalone Todos."

        case "delete_observation":
            if let obsId = args["id"] as? String, !obsId.isEmpty {
                if let summary = await lookupObservationSummary(id: obsId, client: client) {
                    affectedItems = [summary]
                } else {
                    affectedItems = ["Observation (\(obsId))"]
                }
            }
            warningDetail = "This Observation will be permanently deleted from your Vault."

        case "dismiss_unsorted_note":
            if let noteId = args["id"] as? String, !noteId.isEmpty {
                if let excerpt = await lookupUnsortedNoteExcerpt(id: noteId, client: client) {
                    affectedItems = ["Unsorted Note: \"\(excerpt)\""]
                } else {
                    affectedItems = ["Unsorted Note (\(noteId))"]
                }
            }
            warningDetail = "This Unsorted Note will be permanently dismissed without converting it into an Observation."

        case "save_monthly_report_draft":
            if let reportId = args["id"] as? String, !reportId.isEmpty {
                if let summary = await lookupMonthlyReportSummary(id: reportId, client: client) {
                    affectedItems = [summary]
                } else {
                    affectedItems = ["Monthly Report (\(reportId))"]
                }
            }
            warningDetail = "This Monthly Report was manually edited by you. Confirming will replace your manually edited draft with Gemini's new draft."

        case "delete_lesson_reflection":
            if let reflectionId = args["id"] as? String, !reflectionId.isEmpty {
                if let summary = await lookupLessonReflectionSummary(id: reflectionId, args: args, client: client) {
                    affectedItems = [summary]
                } else {
                    affectedItems = ["Lesson Reflection (\(reflectionId))"]
                }
            }
            warningDetail = "This Lesson Reflection will be permanently deleted from your Vault."

        case "update_class_teaching_pulse":
            let requestedClassId = (args["class_id"] as? String) ?? (args["classId"] as? String)
            if let className = (try? await client.classNotes(classId: requestedClassId, todayOverride: nil))?.selectedClass?.name,
               !className.isEmpty
            {
                affectedItems = ["Class Pulse: \(className)"]
            } else {
                affectedItems = ["Class Pulse"]
            }
            warningDetail = "This Class Pulse was manually edited by you. Confirming will replace your manually edited notes with Gemini's refreshed Class Pulse."

        default:
            affectedItems = extractGenericAffectedItems(from: args)
            warningDetail = "This action permanently modifies or removes items from your Vault."
        }

        if affectedItems.isEmpty {
            affectedItems = [humanLabel(for: descriptor.name)]
        }

        return PendingToolCall(
            callId: call.id,
            toolName: descriptor.name,
            actionTitle: confirmationTitle(for: descriptor.name),
            affectedItems: affectedItems,
            warningDetail: warningDetail,
            argumentsJSON: call.argumentsJSON,
            printPreview: printPreview
        )
    }

    /// Executes an approved tool call (either a PDF tool or an in-process
    /// Rust `McpMode::EmbeddedMobile` tool via `CubbyClient`), enforcing preview-by-default
    /// (`ADR-0018`), existing-Tag resolution, and Asset-named inspection pills.
    public static func executeTool(
        call: GeminiFunctionCall,
        descriptor: GeminiMCPToolDescriptor,
        client: CubbyClient,
        pdfRenderer: any PdfRendererPort,
        policy: GeminiToolExecutionPolicy = .default,
        generatePDF: @Sendable (String) async throws -> Data
    ) async throws -> GeminiMCPExecutionOutcome {
        if descriptor.name == enableToolGroupToolName {
            let groups = parseEnabledToolGroups(argumentsJSON: call.argumentsJSON)
            let payload: [String: Any] = [
                "status": "enabled",
                "enabled_groups": groups.map(\.rawValue),
                "message": groups.isEmpty
                    ? "No valid tool groups specified. Choose from: vault_write, timetable, calendar, classroom, printing."
                    : "Requested tool group schemas are now available in the next turn.",
            ]
            let json = serializeJSONObject(payload) ?? #"{"status":"enabled"}"#
            return GeminiMCPExecutionOutcome(
                responseJSON: json,
                didMutateVault: false,
                succeeded: !groups.isEmpty,
                errorSummary: groups.isEmpty ? "Unknown tool group" : nil,
                resultCards: [],
                generatedPreview: nil
            )
        }

        if descriptor.isNativeTool {
            return try await executePDFAsset(
                direct: descriptor.name == generatePDFToolName,
                argumentsJSON: call.argumentsJSON,
                client: client,
                pdfRenderer: pdfRenderer,
                policy: policy,
                generatePDF: generatePDF
            )
        }

        if descriptor.name == "save_generated_file_asset" {
            return try await executeSaveGeneratedFileTool(
                descriptor: descriptor,
                argumentsJSON: call.argumentsJSON,
                client: client,
                policy: policy
            )
        }

        let rawResultJSON = try await client.mcpCallToolJSON(
            name: descriptor.name,
            argumentsJSON: call.argumentsJSON
        )
        let outcome = interpretRustToolCallResult(
            toolName: descriptor.name,
            descriptor: descriptor,
            argumentsJSON: call.argumentsJSON,
            rawResultJSON: rawResultJSON
        )
        if descriptor.name == "inspect_item" || descriptor.name == "get_asset" {
            let assetName = await resolveInspectedAssetName(
                argumentsJSON: call.argumentsJSON,
                responseJSON: outcome.responseJSON,
                knownAssetTitlesById: policy.knownAssetTitlesById,
                client: client
            )
            if let assetName, !assetName.isEmpty {
                let prefix = descriptor.name == "inspect_item" ? "Inspected" : "Read"
                return GeminiMCPExecutionOutcome(
                    responseJSON: outcome.responseJSON,
                    didMutateVault: outcome.didMutateVault,
                    succeeded: outcome.succeeded,
                    errorSummary: outcome.errorSummary,
                    resultCards: outcome.resultCards,
                    generatedPreview: outcome.generatedPreview,
                    activityLabelOverride: "\(prefix) \(assetName)"
                )
            }
        }
        return outcome
    }

    // MARK: - Human-Readable Labels

    public static func humanLabel(for toolName: String) -> String {
        switch toolName {
        case "get_vault_overview": return "Checked Vault Overview"
        case "search_vault": return "Searched Library"
        case "get_lesson": return "Read Lesson"
        case "get_asset": return "Read Asset"
        case "list_inbox": return "Checked Inbox"
        case "inspect_item": return "Inspected Item"
        case "create_lesson": return "Created Lesson"
        case "update_lesson": return "Updated Lesson"
        case "create_theme": return "Created Theme"
        case "update_theme": return "Updated Theme"
        case "rename_tag": return "Renamed Tag"
        case "save_generated_file_asset": return "Saved Generated Asset"
        case "create_text_asset": return "Created Note Asset"
        case "update_asset": return "Updated Asset"
        case "manage_asset_group": return "Updated Asset Group"
        case "file_inbox_items": return "Filed Inbox Items"
        case "trash_inbox_items": return "Trashed Inbox Items"
        case "get_schedule_template": return "Read Schedule Template"
        case "list_timetable_weeks": return "Listed Timetable Weeks"
        case "get_timetable_week": return "Read Timetable"
        case "schedule_timetable_items": return "Scheduled Timetable"
        case "update_timetable_slot": return "Updated Timetable Slot"
        case "manage_timetable_week": return "Updated Timetable Week"
        case "get_weekly_prep_checklist": return "Read Prep Checklist"
        case "set_weekly_prep_step": return "Updated Prep Step"
        case "update_weekly_prep_steps": return "Updated Weekly Prep"
        case "update_asset_prep_config": return "Updated Asset Prep"
        case "list_calendar_events": return "Read Calendar Events"
        case "create_calendar_event": return "Created Calendar Event"
        case "update_calendar_event": return "Updated Calendar Event"
        case "delete_calendar_event": return "Deleted Calendar Event"
        case "list_calendar_todos": return "Read Todos"
        case "create_calendar_todo": return "Created Todo"
        case "update_calendar_todo": return "Updated Todo"
        case "set_calendar_todo_completed": return "Updated Todo Status"
        case "delete_calendar_todo": return "Deleted Todo"
        case "list_print_profiles": return "Read Print Profiles"
        case "printer_status": return "Checked Copier Status"
        case "plan_timetable_day_print": return "Planned Day Print Batch"
        case "plan_timetable_week_print": return "Planned Weekly Print Batch"
        case "plan_asset_print_batch": return "Planned Print Batch"
        case "submit_print_batch": return "Sent Print Batch"
        case "update_asset_print_settings": return "Updated Asset Print Defaults"
        case "get_classroom_roster": return "Read Class Roster"
        case "get_coverage_radar": return "Checked Coverage Radar"
        case "list_observations": return "Read Observations"
        case "list_unsorted_notes": return "Checked Unsorted Notes"
        case "list_monthly_reports": return "Read Monthly Reports"
        case "get_monthly_report": return "Read Monthly Report"
        case "list_photo_activities": return "Checked Photo Activities"
        case "get_semester_photo_report_summary": return "Checked Photo Report Coverage"
        case "create_observation": return "Created Observation"
        case "update_observation": return "Updated Observation"
        case "capture_unsorted_note": return "Captured Unsorted Note"
        case "triage_unsorted_note": return "Triaged Unsorted Note"
        case "upsert_collation_group": return "Updated Collation Group"
        case "save_monthly_report_draft": return "Saved Report Draft"
        case "delete_observation": return "Deleted Observation"
        case "dismiss_unsorted_note": return "Dismissed Unsorted Note"
        case "list_lesson_reflections": return "Read Lesson Reflections"
        case "add_lesson_reflection": return "Added Lesson Reflection"
        case "update_lesson_reflection": return "Updated Lesson Reflection"
        case "delete_lesson_reflection": return "Deleted Lesson Reflection"
        case "get_planning_insights": return "Checked Planning Insights"
        case "update_class_teaching_pulse": return "Updated Class Pulse"
        case generatePDFToolName, renderHTMLToPDFAssetToolName: return "Generated A4 PDF"
        case enableToolGroupToolName: return "Loaded Extra Tools"
        default:
            return toolName
                .split(separator: "_")
                .map { $0.prefix(1).uppercased() + $0.dropFirst() }
                .joined(separator: " ")
        }
    }

    public static func confirmationTitle(for toolName: String) -> String {
        switch toolName {
        case "submit_print_batch": return "Send to School Copier?"
        case "trash_inbox_items": return "Move Inbox Items to Trash?"
        case "delete_calendar_event": return "Delete Calendar Event?"
        case "delete_calendar_todo": return "Delete Todo?"
        case "delete_observation": return "Delete Observation?"
        case "delete_lesson_reflection": return "Delete Lesson Reflection?"
        case "dismiss_unsorted_note": return "Dismiss Unsorted Note?"
        case "save_monthly_report_draft": return "Replace Edited Report Draft?"
        case "update_class_teaching_pulse": return "Replace Edited Class Pulse?"
        default: return "Confirm \(humanLabel(for: toolName))?"
        }
    }

    // MARK: - PDF & Dynamic Tool-Group Descriptors

    private static func enableToolGroupDescriptor() -> GeminiMCPToolDescriptor {
        let rawSchema = """
            {
              "type": "object",
              "properties": {
                "groups": {
                  "type": "array",
                  "items": {
                    "type": "string",
                    "enum": ["vault_write", "timetable", "calendar", "classroom", "printing"]
                  },
                  "description": "Tool groups to load for the next round."
                }
              },
              "required": ["groups"]
            }
            """
        return GeminiMCPToolDescriptor(
            name: enableToolGroupToolName,
            description: "Load additional domain tool schemas (vault_write, timetable, calendar, classroom, printing) when needed.",
            parametersJSON: GeminiSchemaSanitizer.sanitizeSchemaToJSONString(rawSchema),
            readOnlyHint: true,
            destructiveHint: false,
            isNativeTool: true
        )
    }

    public static func parseEnabledToolGroups(argumentsJSON: String) -> [GeminiToolGroup] {
        guard let args = parseJSONObject(argumentsJSON) else { return [] }
        if let list = args["groups"] as? [String] {
            return list.compactMap { GeminiToolGroup(rawValue: $0.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()) }
        }
        if let single = args["group"] as? String,
            let parsed = GeminiToolGroup(rawValue: single.trimmingCharacters(in: .whitespacesAndNewlines).lowercased())
        {
            return [parsed]
        }
        return []
    }

    private static func pdfDescriptor(direct: Bool) -> GeminiMCPToolDescriptor {
        let field = direct ? "brief" : "html"
        let instructions = direct
            ? "Standalone worksheet content, exact wording, visual layout and page count. No HTML or code."
            : "Complete self-contained HTML and CSS document formatted cleanly for A4 printing."
        let rawSchema = """
            {
              "type": "object",
              "properties": {
                "title": {
                  "type": "string",
                  "description": "Display title for the generated A4 PDF worksheet or handout."
                },
                "\(field)": {
                  "type": "string",
                  "description": "\(instructions)"
                },
                "filename": {
                  "type": "string",
                  "description": "Optional target filename (e.g. 'weather-tracing.pdf'). Defaults to a sanitized slug of title."
                },
                "notes_markdown": {
                  "type": "string",
                  "description": "Optional Markdown teaching notes stored on the PDF Asset."
                },
                "theme_ids": {
                  "type": "array",
                  "items": { "type": "string" },
                  "description": "Optional existing Theme IDs to assign to this PDF Asset."
                },
                "tag_names": {
                  "type": "array",
                  "items": { "type": "string" },
                  "description": "Optional existing Tag names from the Vault. Only include new names if the teacher explicitly asked to create them."
                },
                "lesson_id": {
                  "type": "string",
                  "description": "Optional existing Lesson ID when the teacher explicitly asked to attach this PDF to a Lesson."
                },
                "group_id": {
                  "type": "string",
                  "description": "Optional existing Asset Group ID to add this PDF Asset into when saving."
                },
                "save_to_vault": {
                  "type": "boolean",
                  "description": "Default false (creates a Temporary Preview in chat). Set true only when the teacher explicitly asked to save or attach to the Vault."
                }
              },
              "required": ["title", "\(field)"]
            }
            """
        return GeminiMCPToolDescriptor(
            name: direct ? generatePDFToolName : renderHTMLToPDFAssetToolName,
            description: direct
                ? "Generate an A4 PDF directly with Gemini as a Temporary Preview (or save directly to the Vault only if the teacher explicitly requested saving/attaching)."
                : "Only for explicit local HTML rendering requests. Render HTML as an A4 PDF Temporary Preview (or save to the Vault only if explicitly requested).",
            parametersJSON: GeminiSchemaSanitizer.sanitizeSchemaToJSONString(rawSchema),
            readOnlyHint: false,
            destructiveHint: false,
            isNativeTool: true
        )
    }

    /// Resolves suggested Tag names case-insensitively against existing Vault Tags, dropping
    /// unknown names unless `allowNewTags` is explicitly `true`.
    public static func resolveTagNames(
        _ suggested: [String],
        client: CubbyClient,
        allowNewTags: Bool
    ) async -> [String] {
        let cleaned = suggested
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
        guard !cleaned.isEmpty else { return [] }

        let existingTags = (try? await client.library().tags) ?? []
        var canonicalByLower: [String: String] = [:]
        for tag in existingTags {
            canonicalByLower[tag.name.lowercased()] = tag.name
        }

        var seen: Set<String> = []
        var resolved: [String] = []
        for name in cleaned {
            let key = name.lowercased()
            if let canonical = canonicalByLower[key] {
                if seen.insert(canonical.lowercased()).inserted {
                    resolved.append(canonical)
                }
            } else if allowNewTags {
                if seen.insert(key).inserted {
                    resolved.append(name)
                }
            }
        }
        return resolved
    }
    private static func executePDFAsset(
        direct: Bool,
        argumentsJSON: String,
        client: CubbyClient,
        pdfRenderer: any PdfRendererPort,
        policy: GeminiToolExecutionPolicy,
        generatePDF: @Sendable (String) async throws -> Data
    ) async throws -> GeminiMCPExecutionOutcome {
        guard let args = parseJSONObject(argumentsJSON) else {
            return makeErrorOutcome("Invalid PDF arguments: expected JSON object.")
        }

        let rawTitle = (args["title"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let field = direct ? "brief" : "html"
        let content = (args[field] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        guard !rawTitle.isEmpty, !content.isEmpty else {
            return makeErrorOutcome("PDF generation requires a title and \(field).")
        }

        let explicitFilename = (args["filename"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines)
        let filename = sanitizePDFFilename(explicitFilename: explicitFilename, fallbackTitle: rawTitle)
        let notes =
            (args["notes_markdown"] as? String)
            ?? (args["notesMarkdown"] as? String)
            ?? (args["notes"] as? String)
            ?? ""
        let requestedThemeIds =
            (args["theme_ids"] as? [String])
            ?? (args["themeIds"] as? [String])
            ?? []
        let rawTagNames =
            (args["tag_names"] as? [String])
            ?? (args["tagNames"] as? [String])
            ?? (args["tagIds"] as? [String])
            ?? []
        let argLessonId = normalizeOptionalString(
            (args["lesson_id"] as? String) ?? (args["lessonId"] as? String)
        )
        let groupId = normalizeOptionalString(
            (args["group_id"] as? String) ?? (args["groupId"] as? String)
        )
        // Strictly honor teacher instruction from policy; never allow the model to self-authorize new Tags.
        let allowNewTags = policy.allowNewTags

        let pdfData: Data
        do {
            if direct {
                pdfData = try await generatePDF("\(rawTitle)\n\(content)")
                try await GeminiPDF.validate(pdfData)
            } else {
                pdfData = try await pdfRenderer.renderHTMLToA4PDF(html: content, baseURL: nil)
            }
            try Task.checkCancellation()
        } catch URLError.cancelled {
            throw CancellationError()
        } catch is CancellationError {
            throw CancellationError()
        } catch PdfRendererError.cancelled {
            throw CancellationError()
        } catch {
            return makeErrorOutcome("Failed to create A4 PDF: \(error.localizedDescription)")
        }

        let resolvedTags = await resolveTagNames(rawTagNames, client: client, allowNewTags: allowNewTags)
        let generationMode: PreviewGenerationMode = direct ? .directPDF : .htmlRender

        // Preview-by-default (ADR-0018): only write to the Vault when the teacher explicitly asked
        // to save or attach AND any attachment destination is unambiguous!
        let wantsAttach = policy.explicitAttachRequested
        let wantsSave = policy.explicitSaveRequested || wantsAttach
        let targetLessonId = argLessonId ?? (wantsAttach ? policy.sourceLessonId : nil)
        let ambiguousAttachDestination = wantsAttach && targetLessonId == nil

        if !wantsSave || ambiguousAttachDestination {
            let preview = GeneratedPreviewDraft(
                title: rawTitle,
                filename: filename,
                pdfData: pdfData,
                notesMarkdown: notes,
                suggestedTags: resolvedTags,
                instructions: content,
                generationMode: generationMode,
                savedAssetId: nil,
                attachedLessonId: nil
            )
            var payload: [String: Any] = [
                "status": "preview_ready",
                "saved_to_vault": false,
                "title": rawTitle,
                "filename": filename,
                "byteCount": pdfData.count,
            ]
            if ambiguousAttachDestination {
                payload["needs_lesson_destination"] = true
                payload["message"] = "Created a Temporary Preview. Ask the teacher which Lesson to attach it to, or let them choose from Attach to Lesson."
            } else {
                payload["message"] = "Created a Temporary Preview in chat. Not saved to the Vault yet."
            }
            let responseJSON = serializeJSONObject(payload) ?? #"{"status":"preview_ready","saved_to_vault":false}"#
            return GeminiMCPExecutionOutcome(
                responseJSON: responseJSON,
                didMutateVault: false,
                succeeded: true,
                errorSummary: nil,
                resultCards: [],
                generatedPreview: preview
            )
        }

        // Explicit save or unambiguous attach requested: inherit Lesson Themes if attaching.
        var mergedThemeIds = requestedThemeIds
        if let targetLessonId, let lessonDetail = try? await client.lessonDetail(lessonId: targetLessonId) {
            for theme in lessonDetail.themes where !mergedThemeIds.contains(theme.id) {
                mergedThemeIds.append(theme.id)
            }
        }

        let input = SaveGeneratedPdfAssetInput(
            filename: filename,
            pdfBytes: pdfData,
            title: rawTitle,
            notesMarkdown: notes,
            themeIds: mergedThemeIds,
            tagNames: resolvedTags,
            lessonId: targetLessonId,
            groupId: groupId,
            allowNewTags: allowNewTags
        )

        do {
            let saved = try await client.saveGeneratedPdfAsset(input)
            let payload: [String: Any] = [
                "id": saved.id,
                "title": saved.title,
                "filename": saved.filename ?? filename,
                "relativePath": saved.relativePath ?? "",
                "sizeBytes": saved.sizeBytes,
                "mimeType": saved.mimeType,
                "saved_to_vault": true,
            ]
            let responseJSON = serializeJSONObject(payload) ?? #"{"ok":true,"saved_to_vault":true}"#
            let card = GeminiResultCard(
                title: saved.title,
                subtitle: "A4 PDF Worksheet · Tap to preview",
                systemImage: "doc.richtext",
                destination: .openAssetQuickLook(assetId: saved.id)
            )
            let preview = GeneratedPreviewDraft(
                title: saved.title,
                filename: saved.filename ?? filename,
                pdfData: pdfData,
                notesMarkdown: notes,
                suggestedTags: resolvedTags,
                instructions: content,
                generationMode: generationMode,
                savedAssetId: saved.id,
                attachedLessonId: targetLessonId
            )
            return GeminiMCPExecutionOutcome(
                responseJSON: responseJSON,
                didMutateVault: true,
                succeeded: true,
                errorSummary: nil,
                resultCards: [card],
                generatedPreview: preview
            )
        } catch {
            return makeErrorOutcome("Failed saving generated PDF Asset: \(error.localizedDescription)")
        }
    }

    /// Enforces preview-by-default and existing-Tag resolution on the embedded MCP
    /// `save_generated_file_asset` tool so it cannot bypass the preview workflow (`ADR-0018`).
    private static func executeSaveGeneratedFileTool(
        descriptor: GeminiMCPToolDescriptor,
        argumentsJSON: String,
        client: CubbyClient,
        policy: GeminiToolExecutionPolicy
    ) async throws -> GeminiMCPExecutionOutcome {
        guard var args = parseJSONObject(argumentsJSON) else {
            return makeErrorOutcome("Invalid arguments for save_generated_file_asset.")
        }

        let rawTitle = (args["title"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines)
            ?? (args["filename"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines)
            ?? "Generated Material"
        let explicitFilename = (args["filename"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines)
        let filename = sanitizePDFFilename(explicitFilename: explicitFilename, fallbackTitle: rawTitle)
        let notes = (args["notes_markdown"] as? String) ?? (args["notesMarkdown"] as? String) ?? ""
        let rawTags = (args["tag_names"] as? [String]) ?? (args["tagNames"] as? [String]) ?? []
        // Strictly honor teacher instruction from policy; never allow the model to self-authorize new Tags.
        let allowNewTags = policy.allowNewTags
        let resolvedTags = await resolveTagNames(rawTags, client: client, allowNewTags: allowNewTags)
        let argLessonId = normalizeOptionalString((args["lesson_id"] as? String) ?? (args["lessonId"] as? String))

        let wantsAttach = policy.explicitAttachRequested
        let wantsSave = policy.explicitSaveRequested || wantsAttach
        let targetLessonId = argLessonId ?? (wantsAttach ? policy.sourceLessonId : nil)
        let ambiguousAttach = wantsAttach && targetLessonId == nil

        // If preview-by-default applies (or attach destination is ambiguous), keep as Temporary Preview
        // when PDF bytes were supplied instead of writing directly to the Vault.
        if !wantsSave || ambiguousAttach {
            let encoded = (args["content_base64"] as? String)
                ?? (args["bytes_base64"] as? String)
                ?? (args["base64_content"] as? String)
            if let encoded, let data = Data(base64Encoded: encoded) {
                let isPDF = data.starts(with: "%PDF-".utf8)
                if isPDF {
                    let preview = GeneratedPreviewDraft(
                        title: rawTitle,
                        filename: filename,
                        pdfData: data,
                        notesMarkdown: notes,
                        suggestedTags: resolvedTags,
                        instructions: notes.isEmpty ? rawTitle : notes,
                        generationMode: .directPDF,
                        savedAssetId: nil,
                        attachedLessonId: nil
                    )
                    let message = ambiguousAttach
                        ? "Created a Temporary Preview. Ask the teacher which Lesson to attach it to before saving."
                        : "Created a Temporary Preview in chat. Not saved to the Vault yet."
                    let responseJSON = serializeJSONObject([
                        "status": "preview_ready",
                        "saved_to_vault": false,
                        "title": rawTitle,
                        "filename": filename,
                        "needs_lesson_destination": ambiguousAttach,
                        "message": message,
                    ]) ?? #"{"status":"preview_ready","saved_to_vault":false}"#
                    return GeminiMCPExecutionOutcome(
                        responseJSON: responseJSON,
                        didMutateVault: false,
                        succeeded: true,
                        errorSummary: nil,
                        resultCards: [],
                        generatedPreview: preview
                    )
                }
            }
            let message = ambiguousAttach
                ? "Clarify which Lesson to attach this material to before saving to the Vault."
                : "Generated materials stay as Temporary Previews by default. Use \(generatePDFToolName) for printable PDFs, or wait for the teacher to ask to save to the Vault."
            return GeminiMCPExecutionOutcome(
                responseJSON: serializeJSONObject(["status": "preview_required", "saved_to_vault": false, "message": message]) ?? #"{"saved_to_vault":false}"#,
                didMutateVault: false,
                succeeded: true,
                errorSummary: nil,
                resultCards: []
            )
        }

        // Explicit save/attach: sanitize tags against existing Vault tags and inherit Lesson Themes.
        args["tag_names"] = resolvedTags
        if let targetLessonId {
            args["lesson_id"] = targetLessonId
            if let detail = try? await client.lessonDetail(lessonId: targetLessonId) {
                var themeIds = (args["theme_ids"] as? [String]) ?? []
                for theme in detail.themes where !themeIds.contains(theme.id) {
                    themeIds.append(theme.id)
                }
                args["theme_ids"] = themeIds
            }
        }
        let sanitizedArgsJSON = serializeJSONObject(args) ?? argumentsJSON
        let rawResultJSON = try await client.mcpCallToolJSON(
            name: descriptor.name,
            argumentsJSON: sanitizedArgsJSON
        )
        return interpretRustToolCallResult(
            toolName: descriptor.name,
            descriptor: descriptor,
            argumentsJSON: sanitizedArgsJSON,
            rawResultJSON: rawResultJSON
        )
    }

    private static func resolveInspectedAssetName(
        argumentsJSON: String,
        responseJSON: String,
        knownAssetTitlesById: [String: String],
        client: CubbyClient
    ) async -> String? {
        if let response = parseJSONObject(responseJSON) {
            if let title = (response["title"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines),
                !title.isEmpty
            {
                return title
            }
            if let asset = response["asset"] as? [String: Any],
                let title = (asset["title"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines),
                !title.isEmpty
            {
                return title
            }
            if let filename = (response["filename"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines),
                !filename.isEmpty
            {
                return filename
            }
        }

        if let args = parseJSONObject(argumentsJSON) {
            let candidateId = (args["asset_id"] as? String)
                ?? (args["assetId"] as? String)
                ?? (args["id"] as? String)
            if let candidateId, !candidateId.isEmpty {
                if let known = knownAssetTitlesById[candidateId], !known.isEmpty {
                    return known
                }
                if let detail = try? await client.assetDetail(assetId: candidateId),
                    !detail.asset.title.isEmpty
                {
                    return detail.asset.title
                }
            }
        }
        return nil
    }

    // MARK: - Rust MCP Parsing & Inline Cubby Result Cards

    public static func parseToolDefinitions(from rawJSON: String) throws -> [GeminiMCPToolDescriptor] {
        guard let data = rawJSON.data(using: .utf8),
            let array = try JSONSerialization.jsonObject(with: data) as? [[String: Any]]
        else {
            throw GeminiTransportError.decodingError("Failed to parse MCP tool list JSON.")
        }

        var descriptors: [GeminiMCPToolDescriptor] = []
        descriptors.reserveCapacity(array.count)

        for entry in array {
            guard let name = entry["name"] as? String,
                let description = entry["description"] as? String
            else {
                continue
            }

            let annotations = entry["annotations"] as? [String: Any]
            let readOnlyHint = (annotations?["readOnlyHint"] as? Bool) ?? false
            // Fail-closed: if destructiveHint is missing in annotations, default to true!
            let destructiveHint = (annotations?["destructiveHint"] as? Bool) ?? true

            let rawSchemaString: String
            if let schemaObj = entry["inputSchema"],
                let schemaData = try? JSONSerialization.data(
                    withJSONObject: schemaObj,
                    options: [.sortedKeys]
                )
            {
                rawSchemaString = String(decoding: schemaData, as: UTF8.self)
            } else {
                rawSchemaString = #"{"type":"object"}"#
            }

            let sanitizedSchema = GeminiSchemaSanitizer.sanitizeSchemaToJSONString(rawSchemaString)

            descriptors.append(
                GeminiMCPToolDescriptor(
                    name: name,
                    description: description,
                    parametersJSON: sanitizedSchema,
                    readOnlyHint: readOnlyHint,
                    destructiveHint: destructiveHint,
                    isNativeTool: false
                )
            )
        }

        return descriptors
    }

    public static func interpretRustToolCallResult(
        toolName: String,
        descriptor: GeminiMCPToolDescriptor,
        argumentsJSON: String,
        rawResultJSON: String
    ) -> GeminiMCPExecutionOutcome {
        guard let data = rawResultJSON.data(using: .utf8),
            let root = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
        else {
            return makeErrorOutcome("Malformed MCP tool response from local Vault.")
        }

        let isError = (root["isError"] as? Bool) ?? false
        let contentItems = (root["content"] as? [[String: Any]]) ?? []
        let textBlocks = contentItems.compactMap { item -> String? in
            guard (item["type"] as? String) == "text" else { return nil }
            return item["text"] as? String
        }
        let combinedText = textBlocks.joined(separator: "\n")

        if isError {
            let errorMessage = combinedText.isEmpty ? "Tool \(toolName) returned an error." : combinedText
            return makeErrorOutcome(errorMessage)
        }

        let responseJSON: String
        if let parsedData = combinedText.data(using: .utf8),
            let parsedObject = try? JSONSerialization.jsonObject(with: parsedData)
        {
            if let dict = parsedObject as? [String: Any],
                let serialized = serializeJSONObject(dict)
            {
                responseJSON = serialized
            } else if let serialized = serializeJSONObject(["result": parsedObject]) {
                responseJSON = serialized
            } else {
                responseJSON = serializeJSONObject(["result": combinedText]) ?? #"{"ok":true}"#
            }
        } else {
            responseJSON = serializeJSONObject(["result": combinedText]) ?? #"{"ok":true}"#
        }

        let cards = extractResultCards(
            toolName: toolName,
            argumentsJSON: argumentsJSON,
            payloadText: combinedText
        )

        return GeminiMCPExecutionOutcome(
            responseJSON: responseJSON,
            didMutateVault: !descriptor.readOnlyHint,
            succeeded: true,
            errorSummary: nil,
            resultCards: cards
        )
    }

    /// Extracts tappable native Cubby Result Cards from successful MCP tool outputs.
    public static func extractResultCards(
        toolName: String,
        argumentsJSON: String,
        payloadText: String
    ) -> [GeminiResultCard] {
        guard let payload = parseJSONObject(payloadText) else {
            return []
        }

        switch toolName {
        case "create_lesson", "update_lesson":
            guard let lessonId = payload["id"] as? String, !lessonId.isEmpty else {
                return []
            }
            let title = (payload["title"] as? String) ?? "Lesson"
            let actionWord = toolName == "create_lesson" ? "Created Lesson" : "Updated Lesson"
            return [
                GeminiResultCard(
                    title: title,
                    subtitle: "\(actionWord) · Tap to open",
                    systemImage: "book.closed",
                    destination: .openLesson(lessonId: lessonId)
                )
            ]

        case "save_generated_file_asset", "create_text_asset":
            guard let assetId = payload["id"] as? String, !assetId.isEmpty else {
                return []
            }
            let title = (payload["title"] as? String) ?? (payload["filename"] as? String) ?? "Asset"
            let kind = (payload["kind"] as? String)?.lowercased() ?? ""
            let icon = kind == "pdf" ? "doc.richtext" : "doc.text"
            return [
                GeminiResultCard(
                    title: title,
                    subtitle: "Saved Asset · Tap to preview",
                    systemImage: icon,
                    destination: .openAssetQuickLook(assetId: assetId)
                )
            ]

        case "file_inbox_items":
            guard let assets = payload["assets"] as? [[String: Any]] else {
                return []
            }
            return assets.compactMap { asset in
                guard let assetId = asset["id"] as? String, !assetId.isEmpty else { return nil }
                let title = (asset["title"] as? String) ?? (asset["filename"] as? String) ?? "Asset"
                return GeminiResultCard(
                    title: title,
                    subtitle: "Filed from Inbox · Tap to preview",
                    systemImage: "tray.and.arrow.down",
                    destination: .openAssetQuickLook(assetId: assetId)
                )
            }

        case "schedule_timetable_items", "update_timetable_slot":
            let weekObject = (payload["week"] as? [String: Any]) ?? payload
            return extractTimetableDayCards(weekObject: weekObject, argumentsJSON: argumentsJSON)

        case "manage_timetable_week":
            return extractTimetableDayCards(weekObject: payload, argumentsJSON: argumentsJSON)

        default:
            return []
        }
    }

    private static func extractTimetableDayCards(
        weekObject: [String: Any],
        argumentsJSON: String
    ) -> [GeminiResultCard] {
        let days = (weekObject["days"] as? [[String: Any]]) ?? []
        var dayByName: [String: (date: String, displayName: String)] = [:]
        for day in days {
            if let dayName = day["dayName"] as? String, let date = day["date"] as? String {
                dayByName[dayName.lowercased()] = (date, dayName.capitalized)
            }
        }

        let args = parseJSONObject(argumentsJSON) ?? [:]
        var targetWeekdays: [String] = []

        if let operations = args["operations"] as? [[String: Any]] {
            for op in operations {
                if let weekday = op["weekday"] as? String {
                    targetWeekdays.append(weekday.lowercased())
                }
            }
        }
        if let updates = args["updates"] as? [[String: Any]] {
            for update in updates {
                if let weekday = update["weekday"] as? String {
                    targetWeekdays.append(weekday.lowercased())
                }
            }
        }
        if let weekday = args["weekday"] as? String {
            targetWeekdays.append(weekday.lowercased())
        }

        var seenDates: Set<String> = []
        var cards: [GeminiResultCard] = []

        for weekday in targetWeekdays {
            guard let resolved = dayByName[weekday] else { continue }
            if seenDates.insert(resolved.date).inserted {
                cards.append(
                    GeminiResultCard(
                        title: "\(resolved.displayName) Timetable",
                        subtitle: "\(resolved.date) · Tap to view day",
                        systemImage: "calendar.day.timeline.left",
                        destination: .openTimetableDay(isoDate: resolved.date)
                    )
                )
            }
        }

        if cards.isEmpty, let weekStartDate = weekObject["weekStartDate"] as? String, !weekStartDate.isEmpty {
            cards.append(
                GeminiResultCard(
                    title: "Timetable Week",
                    subtitle: "Week of \(weekStartDate) · Tap to open",
                    systemImage: "calendar.day.timeline.left",
                    destination: .openTimetableDay(isoDate: weekStartDate)
                )
            )
        }

        return cards
    }

    // MARK: - Private Lookups & Formatting

    private static let printPlanningToolNames: Set<String> = [
        "plan_timetable_day_print",
        "plan_timetable_week_print",
        "plan_asset_print_batch",
        "plan_file_print_batch",
        "submit_print_batch",
    ]

    private static func resolvePrintPlanPayload(
        from args: [String: Any],
        loopContents: [GeminiContentTurn]
    ) -> [String: Any]? {
        let requestedToken = (args["plan_token"] as? String) ?? (args["planToken"] as? String)
        var latestPlanFallback: [String: Any]?

        for content in loopContents.reversed() {
            for part in content.parts.reversed() {
                guard case .functionResponse(let response) = part,
                      printPlanningToolNames.contains(response.name),
                      let payload = parseJSONObject(response.responseJSON)
                else {
                    continue
                }

                if latestPlanFallback == nil {
                    latestPlanFallback = payload
                }

                guard let requestedToken, !requestedToken.isEmpty else {
                    return payload
                }

                let candidateTokens: [String?] = [
                    payload["plan_token"] as? String,
                    payload["planToken"] as? String,
                    payload["retry_plan_token"] as? String,
                    payload["retryPlanToken"] as? String,
                ]
                if candidateTokens.contains(where: { $0 == requestedToken }) {
                    return payload
                }
            }
        }

        return latestPlanFallback
    }

    private static func extractPrintWarnings(from payload: [String: Any]) -> [String] {
        var warnings: [String] = []
        if let direct = payload["warnings"] as? [String] {
            warnings.append(contentsOf: direct)
        }
        if let preflight = payload["preflight"] as? [String: Any],
           let preflightWarnings = preflight["warnings"] as? [String]
        {
            warnings.append(contentsOf: preflightWarnings)
        }
        if let printerStatus = (payload["printer_status"] as? [String: Any])
            ?? (payload["printerStatus"] as? [String: Any]),
           let statusWarnings = printerStatus["warnings"] as? [String]
        {
            warnings.append(contentsOf: statusWarnings)
        }
        var seen: Set<String> = []
        return warnings.filter { !$0.isEmpty && seen.insert($0).inserted }
    }

    private static func formatPrintItemRecipe(from entry: [String: Any]) -> String {
        if let explicit = (entry["recipe"] as? String) ?? (entry["summary"] as? String),
           !explicit.isEmpty
        {
            return explicit
        }
        let settings = (entry["settings"] as? [String: Any])
            ?? (entry["effective_settings"] as? [String: Any])
            ?? (entry["effectiveSettings"] as? [String: Any])
            ?? entry

        var parts: [String] = []
        if let profile = (entry["profile_name"] as? String) ?? (entry["profileName"] as? String),
           !profile.isEmpty
        {
            parts.append(profile)
        }
        if let copies = settings["copies"] as? Int {
            parts.append("\(copies)×")
        }
        if let paper = (settings["paper_size"] as? String) ?? (settings["paperSize"] as? String) {
            parts.append(paper.uppercased())
        }
        if let source = (settings["paper_source"] as? String) ?? (settings["paperSource"] as? String),
           source.lowercased().contains("bypass")
        {
            parts.append("Bypass")
        }
        if let color = (settings["color_mode"] as? String) ?? (settings["colorMode"] as? String) {
            parts.append(color.lowercased().contains("color") ? "Color" : "Gray")
        }
        if let duplex = (settings["duplex_mode"] as? String) ?? (settings["duplexMode"] as? String) {
            let lower = duplex.lowercased()
            if lower.contains("short") {
                parts.append("2-sided short")
            } else if lower.contains("two") || lower.contains("long") {
                parts.append("2-sided")
            } else {
                parts.append("1-sided")
            }
        }
        if let range = (settings["page_range"] as? String) ?? (settings["pageRange"] as? String),
           !range.isEmpty
        {
            parts.append("p. \(range)")
        }
        return parts.joined(separator: " · ")
    }

    private static func lookupTodoTitle(id: String, client: CubbyClient) async -> String? {
        guard let raw = try? await client.mcpCallToolJSON(
            name: "list_calendar_todos",
            argumentsJSON: "{}"
        ),
            let outer = parseJSONObject(raw),
            let content = outer["content"] as? [[String: Any]],
            let text = content.first?["text"] as? String,
            let payload = parseJSONObject(text),
            let todos = payload["todos"] as? [[String: Any]]
        else {
            return nil
        }

        for todo in todos where (todo["id"] as? String) == id {
            if let title = todo["title"] as? String, !title.isEmpty {
                return title
            }
        }
        return nil
    }

    private static func lookupCalendarEventTitle(id: String, client: CubbyClient) async -> String? {
        guard let raw = try? await client.mcpCallToolJSON(
            name: "list_calendar_events",
            argumentsJSON: "{}"
        ),
            let outer = parseJSONObject(raw),
            let content = outer["content"] as? [[String: Any]],
            let text = content.first?["text"] as? String,
            let payload = parseJSONObject(text),
            let events = payload["events"] as? [[String: Any]]
        else {
            return nil
        }

        for event in events where (event["id"] as? String) == id {
            if let title = event["title"] as? String, !title.isEmpty {
                if let startDate = event["startDate"] as? String {
                    return "\(title) (\(startDate))"
                }
                return title
            }
        }
        return nil
    }

    private static func lookupObservationSummary(id: String, client: CubbyClient) async -> String? {
        guard let obs = try? await client.getObservation(id: id) else {
            return nil
        }
        let studentNames = obs.studentNames.filter { !$0.isEmpty }
        let who = studentNames.isEmpty ? "Whole Class" : studentNames.joined(separator: ", ")
        let excerpt = truncatedExcerpt(obs.rawText, limit: 96)
        if excerpt.isEmpty {
            return who
        }
        return "\(who): \"\(excerpt)\""
    }

    private static func lookupUnsortedNoteExcerpt(id: String, client: CubbyClient) async -> String? {
        guard let note = try? await client.getUnsortedNote(id: id) else {
            return nil
        }
        let excerpt = truncatedExcerpt(note.rawText, limit: 100)
        return excerpt.isEmpty ? nil : excerpt
    }

    private static func lookupMonthlyReportSummary(id: String, client: CubbyClient) async -> String? {
        guard let argsJSON = serializeJSONObject(["id": id]),
            let raw = try? await client.mcpCallToolJSON(
                name: "get_monthly_report",
                argumentsJSON: argsJSON
            ),
            let outer = parseJSONObject(raw),
            let content = outer["content"] as? [[String: Any]],
            let text = content.first?["text"] as? String,
            let payload = parseJSONObject(text),
            let report = payload["report"] as? [String: Any]
        else {
            return nil
        }

        let studentName = (report["studentFullName"] as? String)
            ?? (report["studentShortName"] as? String)
            ?? "Student"
        let periodLabel = (report["periodLabel"] as? String)?
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let period: String
        if let periodLabel, !periodLabel.isEmpty {
            period = periodLabel
        } else if let start = report["periodStart"] as? String,
                  let end = report["periodEnd"] as? String
        {
            period = "\(start) – \(end)"
        } else {
            period = ""
        }
        return period.isEmpty
            ? "Monthly Report: \(studentName)"
            : "Monthly Report: \(studentName) (\(period))"
    }

    private static func lookupLessonReflectionSummary(
        id: String,
        args: [String: Any],
        client: CubbyClient
    ) async -> String? {
        let lessonId = (args["lesson_id"] as? String) ?? (args["lessonId"] as? String)
        let classId = (args["class_id"] as? String) ?? (args["classId"] as? String)
        let resolvedClassId: String?
        if let classId, !classId.isEmpty {
            resolvedClassId = classId
        } else if lessonId == nil {
            resolvedClassId = (try? await client.classNotes(classId: nil, todayOverride: nil))?.selectedClass?.id
        } else {
            resolvedClassId = nil
        }
        guard lessonId != nil || resolvedClassId != nil,
              let reflections = try? await client.lessonReflections(
                  lessonId: lessonId,
                  classId: resolvedClassId,
                  taughtOnFrom: nil,
                  limit: 100
              ),
              let match = reflections.first(where: { $0.id == id })
        else {
            return nil
        }
        let excerpt = truncatedExcerpt(match.notes, limit: 80)
        if !excerpt.isEmpty {
            return "Lesson Reflection (\(match.taughtOn)): \"\(excerpt)\""
        }
        return "Lesson Reflection (\(match.taughtOn))"
    }

    private static func truncatedExcerpt(_ raw: String, limit: Int) -> String {
        let collapsed = raw
            .components(separatedBy: .whitespacesAndNewlines)
            .filter { !$0.isEmpty }
            .joined(separator: " ")
        guard collapsed.count > limit else { return collapsed }
        return "\(collapsed.prefix(max(1, limit - 1)))…"
    }

    private static func extractGenericAffectedItems(from args: [String: Any]) -> [String] {
        var items: [String] = []
        for key in ["relative_paths", "paths", "ids", "titles", "names"] {
            if let list = args[key] as? [String] {
                items.append(contentsOf: list.filter { !$0.isEmpty })
            }
        }
        for key in ["title", "name", "path", "id"] {
            if let value = args[key] as? String, !value.isEmpty {
                items.append(value)
            }
        }
        return items
    }

    private static func sanitizePDFFilename(explicitFilename: String?, fallbackTitle: String) -> String {
        let baseRaw: String
        if let explicit = explicitFilename, !explicit.isEmpty {
            baseRaw = explicit
        } else {
            let slug = fallbackTitle
                .lowercased()
                .map { char -> Character in
                    if char.isLetter || char.isNumber {
                        return char
                    }
                    return "-"
                }
            let collapsed = String(slug)
                .split(separator: "-", omittingEmptySubsequences: true)
                .joined(separator: "-")
            baseRaw = collapsed.isEmpty ? "cubby-worksheet" : String(collapsed.prefix(64))
        }

        // Prevent path traversal or hidden filenames rejected by Vault validation.
        let safeLeaf = baseRaw
            .replacingOccurrences(of: "/", with: "-")
            .replacingOccurrences(of: "\\", with: "-")
            .replacingOccurrences(of: "..", with: "-")
            .trimmingCharacters(in: CharacterSet(charactersIn: ". "))

        let nonEmpty = safeLeaf.isEmpty ? "cubby-worksheet" : safeLeaf
        if nonEmpty.lowercased().hasSuffix(".pdf") {
            return nonEmpty
        }
        return "\(nonEmpty).pdf"
    }

    private static func normalizeOptionalString(_ raw: String?) -> String? {
        guard let trimmed = raw?.trimmingCharacters(in: .whitespacesAndNewlines),
            !trimmed.isEmpty
        else {
            return nil
        }
        return trimmed
    }

    private static func makeErrorOutcome(_ message: String) -> GeminiMCPExecutionOutcome {
        let json = serializeJSONObject(["error": message]) ?? #"{"error":"Tool execution failed"}"#
        return GeminiMCPExecutionOutcome(
            responseJSON: json,
            didMutateVault: false,
            succeeded: false,
            errorSummary: message,
            resultCards: []
        )
    }

    private static func parseJSONObject(_ raw: String) -> [String: Any]? {
        guard let data = raw.data(using: .utf8) else { return nil }
        return (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
    }

    private static func serializeJSONObject(_ dict: [String: Any]) -> String? {
        guard JSONSerialization.isValidJSONObject(dict),
            let data = try? JSONSerialization.data(withJSONObject: dict, options: [.sortedKeys])
        else {
            return nil
        }
        return String(decoding: data, as: UTF8.self)
    }
}
