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
}

public nonisolated enum GeminiToolSafetyDecision: Equatable, Sendable {
    case autoExecute(GeminiMCPToolDescriptor)
    case requiresConfirmation(GeminiMCPToolDescriptor)
    case unknownTool(String)
}

public nonisolated struct GeminiMCPExecutionOutcome: Equatable, Sendable {
    public let responseJSON: String
    public let didMutateVault: Bool
    public let succeeded: Bool
    public let errorSummary: String?
    public let resultCards: [GeminiResultCard]

    public init(
        responseJSON: String,
        didMutateVault: Bool,
        succeeded: Bool,
        errorSummary: String? = nil,
        resultCards: [GeminiResultCard] = []
    ) {
        self.responseJSON = responseJSON
        self.didMutateVault = didMutateVault
        self.succeeded = succeeded
        self.errorSummary = errorSummary
        self.resultCards = resultCards
    }
}

/// In-process embedded MCP host bridging Gemini tool calls to the real Rust `McpServer`
/// (`McpMode::EmbeddedMobile`) via `CubbyClient` plus the direct Gemini and local HTML PDF tools.
public nonisolated enum GeminiMCPHost: Sendable {
    public static let generatePDFToolName = "generate_pdf_asset"
    public static let renderHTMLToPDFAssetToolName = "render_html_to_pdf_asset"

    /// Loads the active `McpMode::EmbeddedMobile` tool catalog directly from Rust `CubbyClient`
    /// and appends the PDF tools.
    public static func loadCatalog(client: CubbyClient) async throws -> GeminiMCPCatalog {
        let rawJSON = try await client.mcpListToolsJSON()
        var descriptors = try parseToolDefinitions(from: rawJSON)
        descriptors.append(pdfDescriptor(direct: true))
        descriptors.append(pdfDescriptor(direct: false))
        CubbyLog.gemini.info(
            "Loaded embedded MCP tool catalog count=\(descriptors.count, privacy: .public)"
        )
        return GeminiMCPCatalog(descriptors: descriptors)
    }

    public static func augmentedSystemInstruction(from client: CubbyClient) -> String {
        let base = client.mcpInstructions
        let mobileAddendum = """
            When the teacher asks to create a printable worksheet, flashcards, coloring page, parent letter, or handout, call \(generatePDFToolName) with a complete standalone brief including all content and page requirements. Only use \(renderHTMLToPDFAssetToolName) if the teacher explicitly requests local HTML rendering. If PDF generation fails, report the failure without retrying or claiming a file was saved. Keep final replies concise, warm, and practical for busy preschool teachers.
            """
        return "\(base)\n\n\(mobileAddendum)"
    }

    /// Fail-closed safety classifier:
    /// - Unknown tools are NEVER auto-executed.
    /// - Tools with `destructiveHint == true` OR `submit_print_batch` MUST pause for explicit confirmation.
    /// - Only known tools explicitly marked `destructiveHint == false` auto-execute.
    public static func evaluateSafety(
        for call: GeminiFunctionCall,
        in catalog: GeminiMCPCatalog
    ) -> GeminiToolSafetyDecision {
        guard let descriptor = catalog.descriptor(for: call.name) else {
            return .unknownTool(call.name)
        }
        if descriptor.destructiveHint || descriptor.name == "submit_print_batch" {
            return .requiresConfirmation(descriptor)
        }
        return .autoExecute(descriptor)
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
    /// Rust `McpMode::EmbeddedMobile` tool via `CubbyClient`).
    public static func executeTool(
        call: GeminiFunctionCall,
        descriptor: GeminiMCPToolDescriptor,
        client: CubbyClient,
        pdfRenderer: any PdfRendererPort,
        generatePDF: @Sendable (String) async throws -> Data
    ) async throws -> GeminiMCPExecutionOutcome {
        if descriptor.isNativeTool {
            return try await executePDFAsset(
                direct: descriptor.name == generatePDFToolName,
                argumentsJSON: call.argumentsJSON,
                client: client,
                pdfRenderer: pdfRenderer,
                generatePDF: generatePDF
            )
        }

        let rawResultJSON = try await client.mcpCallToolJSON(
            name: descriptor.name,
            argumentsJSON: call.argumentsJSON
        )
        return interpretRustToolCallResult(
            toolName: descriptor.name,
            descriptor: descriptor,
            argumentsJSON: call.argumentsJSON,
            rawResultJSON: rawResultJSON
        )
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
        case generatePDFToolName, renderHTMLToPDFAssetToolName: return "Generated A4 PDF"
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
        default: return "Confirm \(humanLabel(for: toolName))?"
        }
    }

    // MARK: - PDF tools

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
                  "description": "Optional Tag names (reused case-insensitively or created when new)."
                },
                "lesson_id": {
                  "type": "string",
                  "description": "Optional existing Lesson ID to link this PDF Asset to."
                },
                "group_id": {
                  "type": "string",
                  "description": "Optional existing Asset Group ID to add this PDF Asset into."
                }
              },
              "required": ["title", "\(field)"]
            }
            """
        return GeminiMCPToolDescriptor(
            name: direct ? generatePDFToolName : renderHTMLToPDFAssetToolName,
            description: direct
                ? "Generate an A4 PDF directly with Gemini and save it in the Vault for Quick Look and sync."
                : "Only for explicit local HTML rendering requests. Save HTML as an A4 PDF in the Vault.",
            parametersJSON: GeminiSchemaSanitizer.sanitizeSchemaToJSONString(rawSchema),
            readOnlyHint: false,
            destructiveHint: false,
            isNativeTool: true
        )
    }

    private static func executePDFAsset(
        direct: Bool,
        argumentsJSON: String,
        client: CubbyClient,
        pdfRenderer: any PdfRendererPort,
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
        let themeIds =
            (args["theme_ids"] as? [String])
            ?? (args["themeIds"] as? [String])
            ?? []
        let tagNames =
            (args["tag_names"] as? [String])
            ?? (args["tagNames"] as? [String])
            ?? (args["tagIds"] as? [String])
            ?? []
        let lessonId = normalizeOptionalString(
            (args["lesson_id"] as? String) ?? (args["lessonId"] as? String)
        )
        let groupId = normalizeOptionalString(
            (args["group_id"] as? String) ?? (args["groupId"] as? String)
        )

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

        let input = SaveGeneratedPdfAssetInput(
            filename: filename,
            pdfBytes: pdfData,
            title: rawTitle,
            notesMarkdown: notes,
            themeIds: themeIds,
            tagNames: tagNames,
            lessonId: lessonId,
            groupId: groupId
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
            ]
            let responseJSON = serializeJSONObject(payload) ?? #"{"ok":true}"#
            let card = GeminiResultCard(
                title: saved.title,
                subtitle: "A4 PDF Worksheet · Tap to preview",
                systemImage: "doc.richtext",
                destination: .openAssetQuickLook(assetId: saved.id)
            )
            return GeminiMCPExecutionOutcome(
                responseJSON: responseJSON,
                didMutateVault: true,
                succeeded: true,
                errorSummary: nil,
                resultCards: [card]
            )
        } catch {
            return makeErrorOutcome("Failed saving generated PDF Asset: \(error.localizedDescription)")
        }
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
