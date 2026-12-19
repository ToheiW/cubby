import CubbyClient
import Foundation

nonisolated extension GeminiMCPHost {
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

    // MARK: - Lookups & Formatting

    private static let printPlanningToolNames: Set<String> = [
        "plan_timetable_day_print",
        "plan_timetable_week_print",
        "plan_asset_print_batch",
        "plan_file_print_batch",
        "submit_print_batch",
    ]

    static func resolvePrintPlanPayload(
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

    static func extractPrintWarnings(from payload: [String: Any]) -> [String] {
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

    static func formatPrintItemRecipe(from entry: [String: Any]) -> String {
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

    static func lookupTodoTitle(id: String, client: CubbyClient) async -> String? {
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

    static func lookupCalendarEventTitle(id: String, client: CubbyClient) async -> String? {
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

    static func lookupObservationSummary(id: String, client: CubbyClient) async -> String? {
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

    static func lookupUnsortedNoteExcerpt(id: String, client: CubbyClient) async -> String? {
        guard let note = try? await client.getUnsortedNote(id: id) else {
            return nil
        }
        let excerpt = truncatedExcerpt(note.rawText, limit: 100)
        return excerpt.isEmpty ? nil : excerpt
    }

    static func lookupMonthlyReportSummary(id: String, client: CubbyClient) async -> String? {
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

    static func lookupLessonReflectionSummary(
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

    static func extractGenericAffectedItems(from args: [String: Any]) -> [String] {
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

    static func sanitizePDFFilename(explicitFilename: String?, fallbackTitle: String) -> String {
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

    static func normalizeOptionalString(_ raw: String?) -> String? {
        guard let trimmed = raw?.trimmingCharacters(in: .whitespacesAndNewlines),
            !trimmed.isEmpty
        else {
            return nil
        }
        return trimmed
    }

    static func makeErrorOutcome(_ message: String) -> GeminiMCPExecutionOutcome {
        let json = serializeJSONObject(["error": message]) ?? #"{"error":"Tool execution failed"}"#
        return GeminiMCPExecutionOutcome(
            responseJSON: json,
            didMutateVault: false,
            succeeded: false,
            errorSummary: message,
            resultCards: []
        )
    }

    static func parseJSONObject(_ raw: String) -> [String: Any]? {
        guard let data = raw.data(using: .utf8) else { return nil }
        return (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
    }

    static func serializeJSONObject(_ dict: [String: Any]) -> String? {
        guard JSONSerialization.isValidJSONObject(dict),
            let data = try? JSONSerialization.data(withJSONObject: dict, options: [.sortedKeys])
        else {
            return nil
        }
        return String(decoding: data, as: UTF8.self)
    }
}
