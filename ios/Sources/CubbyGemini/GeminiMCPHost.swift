import CubbyClient
import Foundation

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
    public let suggestedTargetAssetId: String?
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
        suggestedTargetAssetId: String? = nil,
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
        self.suggestedTargetAssetId = suggestedTargetAssetId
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
        let replaceAssetId = normalizeOptionalString(
            (args["replace_asset_id"] as? String) ?? (args["replaceAssetId"] as? String)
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

        // Preview-by-default (ADR-0018): NEVER silently overwrite an existing Asset during a tool
        // call when `replace_asset_id` is passed, and only write a new Asset when the teacher
        // explicitly asked to save or attach AND any attachment destination is unambiguous.
        let wantsAttach = policy.explicitAttachRequested
        let wantsSave = policy.explicitSaveRequested || wantsAttach
        let targetLessonId = argLessonId ?? (wantsAttach ? policy.sourceLessonId : nil)
        let ambiguousAttachDestination = wantsAttach && targetLessonId == nil

        if replaceAssetId != nil || !wantsSave || ambiguousAttachDestination {
            let preview = GeneratedPreviewDraft(
                title: rawTitle,
                filename: filename,
                pdfData: pdfData,
                notesMarkdown: notes,
                suggestedTags: resolvedTags,
                instructions: content,
                generationMode: generationMode,
                savedAssetId: nil,
                suggestedTargetAssetId: replaceAssetId,
                attachedLessonId: nil
            )
            var payload: [String: Any] = [
                "status": "preview_ready",
                "saved_to_vault": false,
                "title": rawTitle,
                "filename": filename,
                "byteCount": pdfData.count,
            ]
            if let replaceAssetId {
                payload["suggested_target_asset_id"] = replaceAssetId
                payload["message"] = "Created a Temporary Preview targeting existing Asset \(replaceAssetId). The existing Asset has not been modified yet—tell the teacher to inspect the preview and tap Replace or Update existing Asset."
            } else if ambiguousAttachDestination {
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
        let replaceAssetId = normalizeOptionalString(
            (args["replace_asset_id"] as? String) ?? (args["replaceAssetId"] as? String)
        )

        let wantsAttach = policy.explicitAttachRequested
        let wantsSave = policy.explicitSaveRequested || wantsAttach
        let targetLessonId = argLessonId ?? (wantsAttach ? policy.sourceLessonId : nil)
        let ambiguousAttach = wantsAttach && targetLessonId == nil

        // Always stay preview-first when `replace_asset_id` is passed (never silently overwrite an
        // existing Asset or create a duplicate during a tool call), or when preview-by-default applies.
        if replaceAssetId != nil || !wantsSave || ambiguousAttach {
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
                        suggestedTargetAssetId: replaceAssetId,
                        attachedLessonId: nil
                    )
                    var payload: [String: Any] = [
                        "status": "preview_ready",
                        "saved_to_vault": false,
                        "title": rawTitle,
                        "filename": filename,
                        "needs_lesson_destination": ambiguousAttach && replaceAssetId == nil,
                    ]
                    if let replaceAssetId {
                        payload["suggested_target_asset_id"] = replaceAssetId
                        payload["message"] = "Created a Temporary Preview targeting existing Asset \(replaceAssetId). The existing Asset has not been modified yet—tell the teacher to inspect the preview and tap Replace or Update existing Asset."
                    } else if ambiguousAttach {
                        payload["message"] = "Created a Temporary Preview. Ask the teacher which Lesson to attach it to before saving."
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
            }
            let message: String
            if let replaceAssetId {
                message = "Existing Assets are never overwritten silently during a tool call. Use \(generatePDFToolName) or \(renderHTMLToPDFAssetToolName) with replace_asset_id \"\(replaceAssetId)\" to create a Temporary Preview so the teacher can review and tap Replace."
            } else if ambiguousAttach {
                message = "Clarify which Lesson to attach this material to before saving to the Vault."
            } else {
                message = "Generated materials stay as Temporary Previews by default. Use \(generatePDFToolName) for printable PDFs, or wait for the teacher to ask to save to the Vault."
            }
            return GeminiMCPExecutionOutcome(
                responseJSON: serializeJSONObject(["status": "preview_required", "saved_to_vault": false, "message": message]) ?? #"{"saved_to_vault":false}"#,
                didMutateVault: false,
                succeeded: true,
                errorSummary: nil,
                resultCards: []
            )
        }

        // Explicit save/attach: strip mobile-only preview hints before forwarding to Rust
        // (`#[serde(deny_unknown_fields)]`), sanitize tags, and inherit Lesson Themes.
        args.removeValue(forKey: "replace_asset_id")
        args.removeValue(forKey: "replaceAssetId")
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
}
