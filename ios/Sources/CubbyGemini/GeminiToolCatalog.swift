import CubbyClient
import Foundation
import os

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

nonisolated extension GeminiMCPHost {
    /// Loads the active `McpMode::EmbeddedMobile` tool catalog directly from Rust `CubbyClient`
    /// and appends the PDF and dynamic tool-group loader tools.
    public static func loadCatalog(client: CubbyClient) async throws -> GeminiMCPCatalog {
        let rawJSON = try await client.mcpListToolsJSON()
        var descriptors = try parseToolDefinitions(from: rawJSON).map(augmentEmbeddedToolDescriptor)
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
            PDFs default to Temporary Previews (do not claim saved unless saved_to_vault: true); save/attach only when asked, and ask which Lesson if ambiguous. When the teacher asks to remake, revise, or update an existing file-backed material on a Lesson, pass its existing Asset id as replace_asset_id when generating the PDF so the Temporary Preview suggests replacing that Asset in place—never claim the existing Asset was already overwritten; tell the teacher to review the preview and tap Replace or Update existing Asset. Suggest existing Tags only unless asked to create new ones. Use inspect_item on demand for unattached Assets. Call \(enableToolGroupToolName) if you need unloaded vault_write, timetable, calendar, classroom, or printing tools. If PDF generation fails, report without retrying. Keep replies concise, warm, and practical.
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

    private static func augmentEmbeddedToolDescriptor(
        _ descriptor: GeminiMCPToolDescriptor
    ) -> GeminiMCPToolDescriptor {
        guard descriptor.name == "save_generated_file_asset" else {
            return descriptor
        }
        guard var schema = parseJSONObject(descriptor.parametersJSON) else {
            return descriptor
        }
        var properties = (schema["properties"] as? [String: Any]) ?? [:]
        if properties["replace_asset_id"] == nil {
            properties["replace_asset_id"] = [
                "type": "string",
                "description": "Optional existing file-backed Asset ID when revising or remaking an existing material. Always stays a Temporary Preview so the teacher can review and tap Replace.",
            ]
            schema["properties"] = properties
        }
        let updatedParametersJSON: String
        if let encoded = serializeJSONObject(schema) {
            updatedParametersJSON = GeminiSchemaSanitizer.sanitizeSchemaToJSONString(encoded)
        } else {
            updatedParametersJSON = descriptor.parametersJSON
        }
        return GeminiMCPToolDescriptor(
            name: descriptor.name,
            description: descriptor.description,
            parametersJSON: updatedParametersJSON,
            readOnlyHint: descriptor.readOnlyHint,
            destructiveHint: descriptor.destructiveHint,
            isNativeTool: descriptor.isNativeTool
        )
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
                "replace_asset_id": {
                  "type": "string",
                  "description": "Optional existing file-backed Asset ID when remaking or revising an existing material. Always creates a Temporary Preview first so the teacher can inspect and tap Replace."
                },
                "save_to_vault": {
                  "type": "boolean",
                  "description": "Default false (creates a Temporary Preview in chat). Set true only when the teacher explicitly asked to save or attach a new Asset (ignored when replace_asset_id is provided)."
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
}
