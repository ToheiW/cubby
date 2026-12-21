import CoreGraphics
import CubbyClient
import Dispatch
import Foundation
import os
import SQLite3

public nonisolated enum GeminiChatDatabaseError: Error, Equatable, Sendable, LocalizedError {
    case invalidDatabasePath(String)
    case openFailed(String)
    case executionFailed(String)
    case encodingFailed(String)

    public var errorDescription: String? {
        switch self {
        case .invalidDatabasePath(let path):
            return "Gemini chat database must stay outside the synced Vault: \(path)"
        case .openFailed(let message):
            return "Failed to open local Gemini chat database: \(message)"
        case .executionFailed(let message):
            return "Local Gemini chat database error: \(message)"
        case .encodingFailed(let message):
            return "Failed to encode Gemini chat record: \(message)"
        }
    }
}

/// Dedicated iPhone-local SQLite persistence for multi-day Gemini chat threads, messages,
/// tool-activity pills, and inline Cubby result cards (`ADR-0016`).
///
/// Stored strictly inside `<Application Support>/CubbyLocal/gemini-chat.sqlite` (never inside
/// `CubbyVault/vault.db` and never synced to MacBook). Every SQLite call runs serialized on a
/// dedicated GCD queue off `MainActor` and off Swift's cooperative thread pool, closing the handle
/// after each batched operation to avoid holding background SQLite locks (`0xDEAD10CC` hygiene).
public nonisolated struct GeminiChatDatabase: Sendable {
    public let databaseURL: URL
    private let queue: DispatchQueue

    public init(databaseURL: URL) throws {
        try Self.validateDatabasePath(databaseURL)
        self.databaseURL = databaseURL
        self.queue = DispatchQueue(
            label: "com.cubby.lessonvault.gemini-chat-db.\(UUID().uuidString)",
            qos: .userInitiated
        )
    }

    public init(storage: PrivateVaultStorage) throws {
        try self.init(databaseURL: storage.geminiChatDatabaseURL)
    }

    private static func validateDatabasePath(_ url: URL) throws {
        let normalized = url.standardizedFileURL.path
        let filename = url.lastPathComponent.lowercased()
        if filename == PrivateVaultStorage.vaultDatabaseFilename.lowercased()
            || normalized.contains("/\(PrivateVaultStorage.vaultFolderName)/")
            || normalized.contains("/Shared/AppGroup/")
            || normalized.contains("/Group Containers/")
        {
            throw GeminiChatDatabaseError.invalidDatabasePath(normalized)
        }
    }

    private func runSerialized<T: Sendable>(
        _ operation: @escaping @Sendable () throws -> T
    ) async throws -> T {
        try await withCheckedThrowingContinuation { continuation in
            queue.async {
                do {
                    continuation.resume(returning: try operation())
                } catch {
                    continuation.resume(throwing: error)
                }
            }
        }
    }

    /// Creates parent directories, applies iOS data protection, and initializes schema tables.
    public func initialize() async throws {
        let dbURL = databaseURL
        try await runSerialized {
            try Self.withDatabase(at: dbURL) { db in
                try Self.migrateSchema(db)
            }
            CubbyLog.gemini.info("Initialized local Gemini chat database")
        }
    }

    private var preferencesURL: URL {
        databaseURL.deletingPathExtension().appendingPathExtension("models.json")
    }

    func loadModelPreferences() async throws -> GeminiModelPreferences {
        try await runSerialized {
            guard FileManager.default.fileExists(atPath: preferencesURL.path) else {
                return GeminiModelPreferences()
            }
            return try JSONDecoder().decode(GeminiModelPreferences.self, from: Data(contentsOf: preferencesURL))
        }
    }

    func saveModelPreferences(_ preferences: GeminiModelPreferences) async throws {
        try await runSerialized {
            let data = try JSONEncoder().encode(preferences)
            try data.write(to: preferencesURL, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
        }
    }

    public func listThreads() async throws -> [GeminiChatThread] {
        let dbURL = databaseURL
        return try await runSerialized {
            try Self.withDatabase(at: dbURL) { db in
                try Self.migrateSchema(db)
                let sql = """
                    SELECT
                        t.id,
                        t.title,
                        t.created_at,
                        t.updated_at,
                        COUNT(m.id) AS message_count
                    FROM gemini_threads t
                    LEFT JOIN gemini_messages m ON m.thread_id = t.id
                    GROUP BY t.id
                    ORDER BY t.updated_at DESC, t.created_at DESC;
                    """
                var statement: OpaquePointer?
                guard sqlite3_prepare_v2(db, sql, -1, &statement, nil) == SQLITE_OK else {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }
                defer { sqlite3_finalize(statement) }

                var threads: [GeminiChatThread] = []
                while true {
                    let step = sqlite3_step(statement)
                    if step == SQLITE_ROW {
                        let id = Self.columnString(statement, index: 0)
                        let title = Self.columnString(statement, index: 1)
                        let createdAt = Date(timeIntervalSince1970: sqlite3_column_double(statement, 2))
                        let updatedAt = Date(timeIntervalSince1970: sqlite3_column_double(statement, 3))
                        let messageCount = Int(sqlite3_column_int64(statement, 4))
                        threads.append(
                            GeminiChatThread(
                                id: id,
                                title: title,
                                createdAt: createdAt,
                                updatedAt: updatedAt,
                                messageCount: messageCount
                            )
                        )
                    } else if step == SQLITE_DONE {
                        break
                    } else {
                        throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                    }
                }
                return threads
            }
        }
    }

    @discardableResult
    public func createThread(
        id: String = UUID().uuidString,
        title: String = GeminiDefaults.defaultThreadTitle,
        now: Date = Date()
    ) async throws -> GeminiChatThread {
        let dbURL = databaseURL
        let trimmed = title.trimmingCharacters(in: .whitespacesAndNewlines)
        let resolvedTitle = trimmed.isEmpty ? GeminiDefaults.defaultThreadTitle : trimmed
        let thread = GeminiChatThread(
            id: id,
            title: resolvedTitle,
            createdAt: now,
            updatedAt: now,
            messageCount: 0
        )

        try await runSerialized {
            try Self.withDatabase(at: dbURL) { db in
                try Self.migrateSchema(db)
                let sql = """
                    INSERT INTO gemini_threads (id, title, created_at, updated_at)
                    VALUES (?1, ?2, ?3, ?4);
                    """
                var statement: OpaquePointer?
                guard sqlite3_prepare_v2(db, sql, -1, &statement, nil) == SQLITE_OK else {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }
                defer { sqlite3_finalize(statement) }

                Self.bindText(statement, index: 1, value: thread.id)
                Self.bindText(statement, index: 2, value: thread.title)
                sqlite3_bind_double(statement, 3, thread.createdAt.timeIntervalSince1970)
                sqlite3_bind_double(statement, 4, thread.updatedAt.timeIntervalSince1970)

                guard sqlite3_step(statement) == SQLITE_DONE else {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }
            }
        }
        return thread
    }

    public func updateThreadTitle(
        threadId: String,
        title: String,
        updatedAt: Date = Date()
    ) async throws {
        let dbURL = databaseURL
        let trimmed = title.trimmingCharacters(in: .whitespacesAndNewlines)
        let resolvedTitle = trimmed.isEmpty ? GeminiDefaults.defaultThreadTitle : trimmed

        try await runSerialized {
            try Self.withDatabase(at: dbURL) { db in
                try Self.migrateSchema(db)
                let sql = """
                    UPDATE gemini_threads
                    SET title = ?1, updated_at = ?2
                    WHERE id = ?3;
                    """
                var statement: OpaquePointer?
                guard sqlite3_prepare_v2(db, sql, -1, &statement, nil) == SQLITE_OK else {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }
                defer { sqlite3_finalize(statement) }

                Self.bindText(statement, index: 1, value: resolvedTitle)
                sqlite3_bind_double(statement, 2, updatedAt.timeIntervalSince1970)
                Self.bindText(statement, index: 3, value: threadId)

                guard sqlite3_step(statement) == SQLITE_DONE else {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }
            }
        }
    }

    public func deleteThread(threadId: String) async throws {
        let dbURL = databaseURL
        try await runSerialized {
            try Self.withDatabase(at: dbURL) { db in
                try Self.migrateSchema(db)
                let sql = "DELETE FROM gemini_threads WHERE id = ?1;"
                var statement: OpaquePointer?
                guard sqlite3_prepare_v2(db, sql, -1, &statement, nil) == SQLITE_OK else {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }
                defer { sqlite3_finalize(statement) }

                Self.bindText(statement, index: 1, value: threadId)
                guard sqlite3_step(statement) == SQLITE_DONE else {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }
            }
        }
    }

    public func loadMessages(threadId: String) async throws -> [GeminiChatMessage] {
        let dbURL = databaseURL
        return try await runSerialized {
            try Self.withDatabase(at: dbURL) { db in
                try Self.migrateSchema(db)
                let sql = """
                    SELECT
                        id,
                        thread_id,
                        role,
                        text,
                        tool_activities_json,
                        result_cards_json,
                        attachments_json,
                        created_at,
                        sent_context_json,
                        preview_material_ids_json
                    FROM gemini_messages
                    WHERE thread_id = ?1
                    ORDER BY created_at ASC, rowid ASC;
                    """
                var statement: OpaquePointer?
                guard sqlite3_prepare_v2(db, sql, -1, &statement, nil) == SQLITE_OK else {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }
                defer { sqlite3_finalize(statement) }

                Self.bindText(statement, index: 1, value: threadId)

                let decoder = JSONDecoder()
                var messages: [GeminiChatMessage] = []

                while true {
                    let step = sqlite3_step(statement)
                    if step == SQLITE_ROW {
                        let id = Self.columnString(statement, index: 0)
                        let rowThreadId = Self.columnString(statement, index: 1)
                        let roleRaw = Self.columnString(statement, index: 2)
                        let role = GeminiRole(rawValue: roleRaw) ?? .model
                        let text = Self.columnString(statement, index: 3)
                        let activitiesRaw = Self.columnString(statement, index: 4)
                        let cardsRaw = Self.columnString(statement, index: 5)
                        let attachmentsRaw = Self.columnString(statement, index: 6)
                        let createdAt = Date(timeIntervalSince1970: sqlite3_column_double(statement, 7))
                        let sentContextRaw = Self.columnOptionalString(statement, index: 8)
                        let previewIdsRaw = Self.columnOptionalString(statement, index: 9)

                        let activities = (try? decoder.decode(
                            [ToolActivitySummary].self,
                            from: Data(activitiesRaw.utf8)
                        )) ?? []
                        let cards = (try? decoder.decode(
                            [GeminiResultCard].self,
                            from: Data(cardsRaw.utf8)
                        )) ?? []
                        let attachments = (try? decoder.decode(
                            [GeminiMessageAttachmentMeta].self,
                            from: Data(attachmentsRaw.utf8)
                        )) ?? []
                        let sentContext: PlanningContextSnapshot? = sentContextRaw.flatMap { raw in
                            try? decoder.decode(PlanningContextSnapshot.self, from: Data(raw.utf8))
                        }
                        let previewIds: [String] = previewIdsRaw.flatMap { raw in
                            try? decoder.decode([String].self, from: Data(raw.utf8))
                        } ?? []

                        messages.append(
                            GeminiChatMessage(
                                id: id,
                                threadId: rowThreadId,
                                role: role,
                                text: text,
                                createdAt: createdAt,
                                toolActivities: activities,
                                resultCards: cards,
                                attachments: attachments,
                                sentContext: sentContext,
                                previewMaterialIds: previewIds
                            )
                        )
                    } else if step == SQLITE_DONE {
                        break
                    } else {
                        throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                    }
                }
                return messages
            }
        }
    }

    public func upsertMessage(_ message: GeminiChatMessage) async throws {
        let dbURL = databaseURL
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]

        let activitiesJSON: String
        let cardsJSON: String
        let attachmentsJSON: String
        let sentContextJSON: String?
        let previewIdsJSON: String
        do {
            activitiesJSON = String(decoding: try encoder.encode(message.toolActivities), as: UTF8.self)
            cardsJSON = String(decoding: try encoder.encode(message.resultCards), as: UTF8.self)
            attachmentsJSON = String(decoding: try encoder.encode(message.attachments), as: UTF8.self)
            sentContextJSON = try message.sentContext.map {
                String(decoding: try encoder.encode($0), as: UTF8.self)
            }
            previewIdsJSON = String(decoding: try encoder.encode(message.previewMaterialIds), as: UTF8.self)
        } catch {
            throw GeminiChatDatabaseError.encodingFailed(error.localizedDescription)
        }

        try await runSerialized {
            try Self.withDatabase(at: dbURL) { db in
                try Self.migrateSchema(db)
                try Self.exec(db, sql: "BEGIN IMMEDIATE TRANSACTION;")
                var committed = false
                defer {
                    if !committed {
                        _ = try? Self.exec(db, sql: "ROLLBACK;")
                    }
                }

                let upsertSQL = """
                    INSERT INTO gemini_messages (
                        id,
                        thread_id,
                        role,
                        text,
                        tool_activities_json,
                        result_cards_json,
                        attachments_json,
                        created_at,
                        sent_context_json,
                        preview_material_ids_json
                    )
                    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                    ON CONFLICT(id) DO UPDATE SET
                        text = excluded.text,
                        tool_activities_json = excluded.tool_activities_json,
                        result_cards_json = excluded.result_cards_json,
                        attachments_json = excluded.attachments_json,
                        sent_context_json = COALESCE(excluded.sent_context_json, gemini_messages.sent_context_json),
                        preview_material_ids_json = excluded.preview_material_ids_json;
                    """
                var statement: OpaquePointer?
                guard sqlite3_prepare_v2(db, upsertSQL, -1, &statement, nil) == SQLITE_OK else {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }
                defer { sqlite3_finalize(statement) }

                Self.bindText(statement, index: 1, value: message.id)
                Self.bindText(statement, index: 2, value: message.threadId)
                Self.bindText(statement, index: 3, value: message.role.rawValue)
                Self.bindText(statement, index: 4, value: message.text)
                Self.bindText(statement, index: 5, value: activitiesJSON)
                Self.bindText(statement, index: 6, value: cardsJSON)
                Self.bindText(statement, index: 7, value: attachmentsJSON)
                sqlite3_bind_double(statement, 8, message.createdAt.timeIntervalSince1970)
                if let sentContextJSON {
                    Self.bindText(statement, index: 9, value: sentContextJSON)
                } else {
                    sqlite3_bind_null(statement, 9)
                }
                Self.bindText(statement, index: 10, value: previewIdsJSON)

                guard sqlite3_step(statement) == SQLITE_DONE else {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }

                let touchSQL = """
                    UPDATE gemini_threads
                    SET updated_at = MAX(updated_at, ?1)
                    WHERE id = ?2;
                    """
                var touchStatement: OpaquePointer?
                guard sqlite3_prepare_v2(db, touchSQL, -1, &touchStatement, nil) == SQLITE_OK else {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }
                defer { sqlite3_finalize(touchStatement) }

                sqlite3_bind_double(touchStatement, 1, Date().timeIntervalSince1970)
                Self.bindText(touchStatement, index: 2, value: message.threadId)

                guard sqlite3_step(touchStatement) == SQLITE_DONE else {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }

                try Self.exec(db, sql: "COMMIT;")
                committed = true
            }
        }
    }

    // MARK: - Scoped Drafts & Temporary Previews (`ADR-0018`)

    public func loadDraft(vaultId: String, scopeKey: String) async throws -> PlanningDraftState? {
        let dbURL = databaseURL
        return try await runSerialized {
            try Self.withDatabase(at: dbURL) { db in
                try Self.migrateSchema(db)
                let sql = """
                    SELECT draft_json
                    FROM gemini_drafts
                    WHERE vault_id = ?1 AND scope_key = ?2;
                    """
                var statement: OpaquePointer?
                guard sqlite3_prepare_v2(db, sql, -1, &statement, nil) == SQLITE_OK else {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }
                defer { sqlite3_finalize(statement) }

                Self.bindText(statement, index: 1, value: vaultId)
                Self.bindText(statement, index: 2, value: scopeKey)

                let step = sqlite3_step(statement)
                if step == SQLITE_ROW {
                    let raw = Self.columnString(statement, index: 0)
                    return try? JSONDecoder().decode(PlanningDraftState.self, from: Data(raw.utf8))
                } else if step == SQLITE_DONE {
                    return nil
                } else {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }
            }
        }
    }

    public func saveDraft(vaultId: String, scopeKey: String, draft: PlanningDraftState) async throws {
        let dbURL = databaseURL
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        let draftJSON: String
        do {
            draftJSON = String(decoding: try encoder.encode(draft), as: UTF8.self)
        } catch {
            throw GeminiChatDatabaseError.encodingFailed(error.localizedDescription)
        }

        try await runSerialized {
            try Self.withDatabase(at: dbURL) { db in
                try Self.migrateSchema(db)
                let sql = """
                    INSERT INTO gemini_drafts (vault_id, scope_key, draft_json, updated_at)
                    VALUES (?1, ?2, ?3, ?4)
                    ON CONFLICT(vault_id, scope_key) DO UPDATE SET
                        draft_json = excluded.draft_json,
                        updated_at = excluded.updated_at;
                    """
                var statement: OpaquePointer?
                guard sqlite3_prepare_v2(db, sql, -1, &statement, nil) == SQLITE_OK else {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }
                defer { sqlite3_finalize(statement) }

                Self.bindText(statement, index: 1, value: vaultId)
                Self.bindText(statement, index: 2, value: scopeKey)
                Self.bindText(statement, index: 3, value: draftJSON)
                sqlite3_bind_double(statement, 4, draft.updatedAt.timeIntervalSince1970)

                guard sqlite3_step(statement) == SQLITE_DONE else {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }
            }
        }
    }

    public func deleteDraft(vaultId: String, scopeKey: String) async throws {
        let dbURL = databaseURL
        try await runSerialized {
            try Self.withDatabase(at: dbURL) { db in
                try Self.migrateSchema(db)
                let sql = "DELETE FROM gemini_drafts WHERE vault_id = ?1 AND scope_key = ?2;"
                var statement: OpaquePointer?
                guard sqlite3_prepare_v2(db, sql, -1, &statement, nil) == SQLITE_OK else {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }
                defer { sqlite3_finalize(statement) }

                Self.bindText(statement, index: 1, value: vaultId)
                Self.bindText(statement, index: 2, value: scopeKey)

                guard sqlite3_step(statement) == SQLITE_DONE else {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }
            }
        }
    }

    public func loadPreviewMaterials(threadId: String) async throws -> [TemporaryPreviewMaterial] {
        let dbURL = databaseURL
        return try await runSerialized {
            try Self.withDatabase(at: dbURL) { db in
                try Self.migrateSchema(db)
                let sql = """
                    SELECT material_json
                    FROM gemini_preview_materials
                    WHERE thread_id = ?1
                    ORDER BY updated_at ASC, rowid ASC;
                    """
                var statement: OpaquePointer?
                guard sqlite3_prepare_v2(db, sql, -1, &statement, nil) == SQLITE_OK else {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }
                defer { sqlite3_finalize(statement) }

                Self.bindText(statement, index: 1, value: threadId)
                let decoder = JSONDecoder()
                var materials: [TemporaryPreviewMaterial] = []

                while true {
                    let step = sqlite3_step(statement)
                    if step == SQLITE_ROW {
                        let raw = Self.columnString(statement, index: 0)
                        if let material = try? decoder.decode(
                            TemporaryPreviewMaterial.self,
                            from: Data(raw.utf8)
                        ) {
                            materials.append(material)
                        }
                    } else if step == SQLITE_DONE {
                        break
                    } else {
                        throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                    }
                }
                return materials
            }
        }
    }

    public func upsertPreviewMaterial(_ material: TemporaryPreviewMaterial) async throws {
        let dbURL = databaseURL
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        let materialJSON: String
        do {
            materialJSON = String(decoding: try encoder.encode(material), as: UTF8.self)
        } catch {
            throw GeminiChatDatabaseError.encodingFailed(error.localizedDescription)
        }

        try await runSerialized {
            try Self.withDatabase(at: dbURL) { db in
                try Self.migrateSchema(db)
                let sql = """
                    INSERT INTO gemini_preview_materials (
                        id, thread_id, message_id, material_json, suggested_target_asset_id, updated_at
                    )
                    VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                    ON CONFLICT(id) DO UPDATE SET
                        material_json = excluded.material_json,
                        suggested_target_asset_id = excluded.suggested_target_asset_id,
                        updated_at = excluded.updated_at;
                    """
                var statement: OpaquePointer?
                guard sqlite3_prepare_v2(db, sql, -1, &statement, nil) == SQLITE_OK else {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }
                defer { sqlite3_finalize(statement) }

                Self.bindText(statement, index: 1, value: material.id)
                Self.bindText(statement, index: 2, value: material.threadId)
                Self.bindText(statement, index: 3, value: material.messageId)
                Self.bindText(statement, index: 4, value: materialJSON)
                if let suggestedTargetAssetId = material.effectiveSuggestedTargetAssetId {
                    Self.bindText(statement, index: 5, value: suggestedTargetAssetId)
                } else {
                    sqlite3_bind_null(statement, 5)
                }
                sqlite3_bind_double(statement, 6, Date().timeIntervalSince1970)

                guard sqlite3_step(statement) == SQLITE_DONE else {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }
            }
        }
    }

    public func loadPreviewMaterial(id materialId: String) async throws -> TemporaryPreviewMaterial? {
        let dbURL = databaseURL
        return try await runSerialized {
            try Self.withDatabase(at: dbURL) { db in
                try Self.migrateSchema(db)
                let sql = """
                    SELECT material_json
                    FROM gemini_preview_materials
                    WHERE id = ?1;
                    """
                var statement: OpaquePointer?
                guard sqlite3_prepare_v2(db, sql, -1, &statement, nil) == SQLITE_OK else {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }
                defer { sqlite3_finalize(statement) }

                Self.bindText(statement, index: 1, value: materialId)
                let step = sqlite3_step(statement)
                if step == SQLITE_ROW {
                    let raw = Self.columnString(statement, index: 0)
                    return try? JSONDecoder().decode(
                        TemporaryPreviewMaterial.self,
                        from: Data(raw.utf8)
                    )
                } else if step == SQLITE_DONE {
                    return nil
                } else {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }
            }
        }
    }

    @discardableResult
    public func deletePreviewMaterial(id materialId: String) async throws -> TemporaryPreviewMaterial? {
        let dbURL = databaseURL
        return try await runSerialized {
            try Self.withDatabase(at: dbURL) { db in
                try Self.migrateSchema(db)
                let selectSQL = """
                    SELECT material_json
                    FROM gemini_preview_materials
                    WHERE id = ?1;
                    """
                var selectStatement: OpaquePointer?
                guard sqlite3_prepare_v2(db, selectSQL, -1, &selectStatement, nil) == SQLITE_OK else {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }
                defer { sqlite3_finalize(selectStatement) }

                Self.bindText(selectStatement, index: 1, value: materialId)
                var deleted: TemporaryPreviewMaterial?
                let selectStep = sqlite3_step(selectStatement)
                if selectStep == SQLITE_ROW {
                    let raw = Self.columnString(selectStatement, index: 0)
                    deleted = try? JSONDecoder().decode(
                        TemporaryPreviewMaterial.self,
                        from: Data(raw.utf8)
                    )
                } else if selectStep != SQLITE_DONE {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }

                let deleteSQL = "DELETE FROM gemini_preview_materials WHERE id = ?1;"
                var deleteStatement: OpaquePointer?
                guard sqlite3_prepare_v2(db, deleteSQL, -1, &deleteStatement, nil) == SQLITE_OK else {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }
                defer { sqlite3_finalize(deleteStatement) }

                Self.bindText(deleteStatement, index: 1, value: materialId)
                guard sqlite3_step(deleteStatement) == SQLITE_DONE else {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }
                return deleted
            }
        }
    }

    /// Loads recently generated preview materials across all Planning Chats, newest first.
    ///
    /// Orders by the displayed version's `createdAt` timestamp descending (falling back to
    /// database `updated_at`) so saving or inspecting an older material does not reorder it
    /// ahead of newer creations. Resolves local file availability and PDF page count off `MainActor`.
    public func loadRecentPreviewMaterials(limit: Int = 50) async throws -> [RecentGeneratedMaterial] {
        let dbURL = databaseURL
        let previewStorage = TemporaryPreviewStorage(chatDatabaseURL: dbURL)
        let cappedLimit = max(0, limit)
        guard cappedLimit > 0 else { return [] }

        struct CandidateRow {
            let material: TemporaryPreviewMaterial
            let version: TemporaryPreviewVersion
            let threadTitle: String
            let updatedAt: Date
        }

        return try await runSerialized {
            // Read lightweight metadata inside SQLite, then close the database BEFORE touching
            // the filesystem or opening CoreGraphics PDF handles.
            var candidates: [CandidateRow] = try Self.withDatabase(at: dbURL) { db in
                try Self.migrateSchema(db)
                let sql = """
                    SELECT
                        pm.material_json,
                        t.title,
                        pm.updated_at
                    FROM gemini_preview_materials pm
                    INNER JOIN gemini_threads t ON t.id = pm.thread_id
                    ORDER BY pm.updated_at DESC, pm.rowid DESC;
                    """
                var statement: OpaquePointer?
                guard sqlite3_prepare_v2(db, sql, -1, &statement, nil) == SQLITE_OK else {
                    throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                }
                defer { sqlite3_finalize(statement) }

                let decoder = JSONDecoder()
                var rows: [CandidateRow] = []

                while true {
                    let step = sqlite3_step(statement)
                    if step == SQLITE_ROW {
                        let raw = Self.columnString(statement, index: 0)
                        let threadTitle = Self.columnString(statement, index: 1)
                        let updatedAt = Date(timeIntervalSince1970: sqlite3_column_double(statement, 2))
                        guard let material = try? decoder.decode(
                            TemporaryPreviewMaterial.self,
                            from: Data(raw.utf8)
                        ),
                            let version = material.displayedVersion
                        else {
                            continue
                        }
                        rows.append(
                            CandidateRow(
                                material: material,
                                version: version,
                                threadTitle: threadTitle,
                                updatedAt: updatedAt
                            )
                        )
                    } else if step == SQLITE_DONE {
                        break
                    } else {
                        throw GeminiChatDatabaseError.executionFailed(Self.lastErrorMessage(db))
                    }
                }
                return rows
            }

            candidates.sort { lhs, rhs in
                if lhs.version.createdAt != rhs.version.createdAt {
                    return lhs.version.createdAt > rhs.version.createdAt
                }
                if lhs.updatedAt != rhs.updatedAt {
                    return lhs.updatedAt > rhs.updatedAt
                }
                return lhs.material.id < rhs.material.id
            }

            let sliced = candidates.prefix(cappedLimit)
            let fileManager = FileManager.default
            return sliced.map { row in
                let material = row.material
                let version = row.version
                let fileURL = previewStorage.fileURL(forRelativePath: version.relativeFilePath)
                let isAvailable = fileManager.fileExists(atPath: fileURL.path)
                let pageCount: Int? = if isAvailable,
                    let pdf = CGPDFDocument(fileURL as CFURL),
                    pdf.numberOfPages > 0
                {
                    pdf.numberOfPages
                } else {
                    nil
                }

                return RecentGeneratedMaterial(
                    id: material.id,
                    materialId: material.id,
                    versionId: version.id,
                    threadId: material.threadId,
                    threadTitle: row.threadTitle,
                    messageId: material.messageId,
                    sourceLessonId: material.sourceLessonId,
                    title: version.title,
                    filename: version.filename,
                    relativeFilePath: version.relativeFilePath,
                    localFilePath: fileURL.path,
                    byteCount: version.byteCount,
                    generationMode: version.generationMode,
                    versionNumber: version.versionNumber,
                    versionCount: material.versions.count,
                    savedAssetId: version.savedAssetId,
                    suggestedTargetAssetId: material.effectiveSuggestedTargetAssetId,
                    attachedLessonIds: version.attachedLessonIds,
                    createdAt: version.createdAt,
                    updatedAt: row.updatedAt,
                    isFileAvailable: isAvailable,
                    pageCount: pageCount
                )
            }
        }
    }

    // MARK: - Private SQLite Helpers

    private static let sqliteTransient = unsafeBitCast(-1, to: sqlite3_destructor_type.self)

    private static func withDatabase<T>(
        at dbURL: URL,
        body: (OpaquePointer) throws -> T
    ) throws -> T {
        let directoryURL = dbURL.deletingLastPathComponent()
        let fileManager = FileManager.default
        try fileManager.createDirectory(
            at: directoryURL,
            withIntermediateDirectories: true,
            attributes: privateProtectionAttributes
        )

        var db: OpaquePointer?
        let flags = SQLITE_OPEN_CREATE | SQLITE_OPEN_READWRITE | SQLITE_OPEN_FULLMUTEX
        let openResult = sqlite3_open_v2(dbURL.path, &db, flags, nil)
        guard openResult == SQLITE_OK, let handle = db else {
            let message = db.map(lastErrorMessage) ?? "SQLite error code \(openResult)"
            if let db {
                sqlite3_close_v2(db)
            }
            throw GeminiChatDatabaseError.openFailed(message)
        }
        defer {
            sqlite3_close_v2(handle)
            applyDataProtectionIfSupported(at: dbURL, fileManager: fileManager)
        }

        try exec(handle, sql: "PRAGMA journal_mode = WAL;")
        try exec(handle, sql: "PRAGMA foreign_keys = ON;")
        try exec(handle, sql: "PRAGMA busy_timeout = 5000;")

        return try body(handle)
    }

    private static func migrateSchema(_ db: OpaquePointer) throws {
        let schemaSQL = """
            CREATE TABLE IF NOT EXISTS gemini_threads (
                id TEXT PRIMARY KEY NOT NULL,
                title TEXT NOT NULL,
                created_at REAL NOT NULL,
                updated_at REAL NOT NULL
            );

            CREATE TABLE IF NOT EXISTS gemini_messages (
                id TEXT PRIMARY KEY NOT NULL,
                thread_id TEXT NOT NULL REFERENCES gemini_threads(id) ON DELETE CASCADE,
                role TEXT NOT NULL,
                text TEXT NOT NULL,
                tool_activities_json TEXT NOT NULL,
                result_cards_json TEXT NOT NULL,
                attachments_json TEXT NOT NULL,
                created_at REAL NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_gemini_messages_thread_created
                ON gemini_messages(thread_id, created_at ASC);

            CREATE TABLE IF NOT EXISTS gemini_drafts (
                vault_id TEXT NOT NULL,
                scope_key TEXT NOT NULL,
                draft_json TEXT NOT NULL,
                updated_at REAL NOT NULL,
                PRIMARY KEY (vault_id, scope_key)
            );

            CREATE TABLE IF NOT EXISTS gemini_preview_materials (
                id TEXT PRIMARY KEY NOT NULL,
                thread_id TEXT NOT NULL REFERENCES gemini_threads(id) ON DELETE CASCADE,
                message_id TEXT NOT NULL,
                material_json TEXT NOT NULL,
                updated_at REAL NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_gemini_preview_materials_thread
                ON gemini_preview_materials(thread_id, updated_at ASC);
            """
        try exec(db, sql: schemaSQL)
        try ensureColumnExists(db, table: "gemini_messages", column: "sent_context_json", definition: "TEXT")
        try ensureColumnExists(db, table: "gemini_messages", column: "preview_material_ids_json", definition: "TEXT")
        try ensureColumnExists(db, table: "gemini_preview_materials", column: "suggested_target_asset_id", definition: "TEXT")
    }

    private static func ensureColumnExists(
        _ db: OpaquePointer,
        table: String,
        column: String,
        definition: String
    ) throws {
        var statement: OpaquePointer?
        let sql = "PRAGMA table_info(\(table));"
        guard sqlite3_prepare_v2(db, sql, -1, &statement, nil) == SQLITE_OK else {
            throw GeminiChatDatabaseError.executionFailed(lastErrorMessage(db))
        }
        defer { sqlite3_finalize(statement) }

        while sqlite3_step(statement) == SQLITE_ROW {
            if columnString(statement, index: 1) == column {
                return
            }
        }
        try exec(db, sql: "ALTER TABLE \(table) ADD COLUMN \(column) \(definition);")
    }

    private static func exec(_ db: OpaquePointer, sql: String) throws {
        var errorMessage: UnsafeMutablePointer<CChar>?
        let status = sqlite3_exec(db, sql, nil, nil, &errorMessage)
        if status != SQLITE_OK {
            let message = errorMessage.map { String(cString: $0) } ?? lastErrorMessage(db)
            if let errorMessage {
                sqlite3_free(errorMessage)
            }
            throw GeminiChatDatabaseError.executionFailed(message)
        }
    }

    private static func bindText(_ statement: OpaquePointer?, index: Int32, value: String) {
        sqlite3_bind_text(statement, index, value, -1, sqliteTransient)
    }

    private static func columnString(_ statement: OpaquePointer?, index: Int32) -> String {
        guard let cString = sqlite3_column_text(statement, index) else {
            return ""
        }
        return String(cString: cString)
    }

    private static func columnOptionalString(_ statement: OpaquePointer?, index: Int32) -> String? {
        guard sqlite3_column_type(statement, index) != SQLITE_NULL,
            let cString = sqlite3_column_text(statement, index)
        else {
            return nil
        }
        return String(cString: cString)
    }

    private static func lastErrorMessage(_ db: OpaquePointer) -> String {
        if let cString = sqlite3_errmsg(db) {
            return String(cString: cString)
        }
        return "Unknown SQLite error"
    }

    private static var privateProtectionAttributes: [FileAttributeKey: Any]? {
        #if os(iOS) || os(tvOS) || os(watchOS) || os(visionOS)
        return [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication]
        #else
        return nil
        #endif
    }

    private static func applyDataProtectionIfSupported(at dbURL: URL, fileManager: FileManager) {
        #if os(iOS) || os(tvOS) || os(watchOS) || os(visionOS)
        let candidates = [
            dbURL,
            URL(fileURLWithPath: "\(dbURL.path)-wal"),
            URL(fileURLWithPath: "\(dbURL.path)-shm"),
        ]
        for candidate in candidates where fileManager.fileExists(atPath: candidate.path) {
            try? fileManager.setAttributes(
                [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication],
                ofItemAtPath: candidate.path
            )
        }
        #else
        _ = (dbURL, fileManager)
        #endif
    }
}

extension GeminiChatDatabase {
    // Atomic sidecar on the chat queue so a cancellation cannot race a pending checkpoint.
    private nonisolated func jobURL(_ scope: String) -> URL {
        databaseURL.appendingPathExtension(scope + ".job")
    }

    func saveJob(_ job: GeminiJob, scope: String) async throws {
        try await runSerialized {
            var url = jobURL(scope)
            var options: Data.WritingOptions = .atomic
            #if os(iOS)
            options.insert(.completeFileProtectionUntilFirstUserAuthentication)
            #endif
            try JSONEncoder().encode(job).write(to: url, options: options)
            var values = URLResourceValues()
            values.isExcludedFromBackup = true
            try url.setResourceValues(values)
        }
    }

    func loadJob(scope: String) async throws -> GeminiJob? {
        try await runSerialized {
            let url = jobURL(scope)
            guard FileManager.default.fileExists(atPath: url.path) else { return nil }
            return try JSONDecoder().decode(GeminiJob.self, from: Data(contentsOf: url))
        }
    }

    func clearJob(scope: String) {
        queue.async {
            try? FileManager.default.removeItem(at: jobURL(scope))
        }
    }
}
