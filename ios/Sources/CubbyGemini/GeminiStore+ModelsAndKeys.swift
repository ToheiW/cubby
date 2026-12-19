import CryptoKit
import CubbyClient
import Foundation
import os

extension GeminiStore {
    // MARK: - Lifecycle & API Key Management

    public func load() async {
        guard !isBusy, !isAwaitingConfirmation else { return }
        refreshAPIKeyStatus()
        threadSelectionGeneration &+= 1
        let selectionGen = threadSelectionGeneration

        do {
            try await chatDatabase.initialize()
            await ensureVaultIdLoaded()
            if !isLoaded {
                preferences = (try? await chatDatabase.loadModelPreferences()) ?? GeminiModelPreferences()
                validateCatalogKey()
            }
            let loadedThreads = try await chatDatabase.listThreads()
            guard selectionGen == threadSelectionGeneration else { return }
            self.threads = loadedThreads

            let saved = try await chatDatabase.loadJob(scope: jobScope)
            guard selectionGen == threadSelectionGeneration, !isBusy, !isAwaitingConfirmation else { return }
            let targetThreadId: String?
            if let saved, loadedThreads.contains(where: { $0.id == saved.thread }) {
                targetThreadId = saved.thread
            } else if let currentId = activeThreadId,
                loadedThreads.contains(where: { $0.id == currentId })
            {
                targetThreadId = currentId
            } else {
                targetThreadId = loadedThreads.first?.id
            }

            if let targetThreadId {
                self.activeThreadId = targetThreadId
                let loadedMessages = try await chatDatabase.loadMessages(threadId: targetThreadId)
                let loadedPreviews = try await chatDatabase.loadPreviewMaterials(threadId: targetThreadId)
                guard selectionGen == threadSelectionGeneration, activeThreadId == targetThreadId else {
                    return
                }
                self.messages = loadedMessages
                self.installLoadedPreviews(loadedPreviews)
            } else {
                self.activeThreadId = nil
                self.messages = []
                self.previewsByMaterialId = [:]
            }

            if cachedCatalog == nil {
                cachedCatalog = try await GeminiMCPHost.loadCatalog(client: client)
            }
            await refreshAvailableClassPulse()
            self.isLoaded = true
            if let saved, let cachedCatalog, selectionGen == threadSelectionGeneration, !isBusy, !isAwaitingConfirmation {
                if saved.thread != activeThreadId {
                    chatDatabase.clearJob(scope: jobScope)
                } else if isOffline || !hasConfiguredAPIKey {
                    currentJob = saved
                    resumePending = true
                    turnState = .failed(GeminiFailure(message: "Progress saved. Waiting for a connection or API key."))
                } else { try await restore(saved, catalog: cachedCatalog) }
            }
        } catch {
            CubbyLog.gemini.error(
                "Failed loading GeminiStore: \(error.localizedDescription, privacy: .public)"
            )
            self.isLoaded = true
        }
    }

    public func refreshAPIKeyStatus() {
        let key = (try? keychain.readGeminiAPIKey())?.trimmingCharacters(in: .whitespacesAndNewlines)
        hasConfiguredAPIKey = (key?.isEmpty == false)
    }

    public func saveAPIKey(_ rawKey: String) throws {
        let trimmed = rawKey.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            throw KeychainError.encodingFailed
        }
        try keychain.writeGeminiAPIKey(trimmed)
        validateCatalogKey()
        hasConfiguredAPIKey = true
        if resumePending { Task { await resumeSavedWork() } }
        if case .failed(let failure) = turnState, failure.isUnauthorized {
            offerPendingRetry()
        }
    }

    public func clearAPIKey() throws {
        cancelCurrentTurn()
        try keychain.deleteGeminiAPIKey()
        validateCatalogKey()
        hasConfiguredAPIKey = false
    }

    /// Masked summary of the saved API key (e.g. `"AIza••••9f2K"`) for Settings status display.
    public var maskedAPIKeyHint: String? {
        guard hasConfiguredAPIKey,
              let key = (try? keychain.readGeminiAPIKey())?.trimmingCharacters(in: .whitespacesAndNewlines),
              !key.isEmpty
        else {
            return nil
        }
        if key.count <= 8 {
            return "Saved on this iPhone"
        }
        return "\(key.prefix(4))••••\(key.suffix(4))"
    }

    /// Returns true if the given chat owns any Temporary Preview version that has not yet been
    /// saved as a Vault Asset, so UI can warn before deleting the chat.
    public func hasUnsavedPreviews(inThreadId threadId: String) async -> Bool {
        if activeThreadId == threadId {
            return previewsByMaterialId.values.contains { material in
                material.threadId == threadId && material.versions.contains(where: { $0.savedAssetId == nil })
            }
        }
        guard let materials = try? await chatDatabase.loadPreviewMaterials(threadId: threadId) else {
            return false
        }
        return materials.contains { material in
            material.versions.contains(where: { $0.savedAssetId == nil })
        }
    }

    // MARK: - Model picker

    private func validateCatalogKey() {
        let key = try? keychain.readGeminiAPIKey()
        let fingerprint = key.map { Data(SHA256.hash(data: Data($0.utf8))) }
        if preferences.keyFingerprint != fingerprint {
            refreshingModels = false
            modelKeyRevision += 1
            preferences.catalog = nil
            preferences.keyFingerprint = fingerprint
        }
    }

    func savePreferences() async {
        do {
            try await chatDatabase.saveModelPreferences(preferences)
        } catch {
            modelNotice = "Couldn’t save Gemini settings on this device."
        }
    }

    public func refreshModels() async {
        guard !refreshingModels, let key = try? keychain.readGeminiAPIKey(), !key.isEmpty else { return }
        let revision = modelKeyRevision
        refreshingModels = true
        modelNotice = nil
        defer { if revision == modelKeyRevision { refreshingModels = false } }
        do {
            let ids = try await transport.listModels(apiKey: key)
            guard key == (try? keychain.readGeminiAPIKey()), !Task.isCancelled else { return }
            preferences.catalog = ids
            await savePreferences()
        } catch {
            if revision == modelKeyRevision && !Task.isCancelled {
                modelNotice = "Couldn’t refresh models. Check your connection and API key."
            }
        }
    }

    public func modelTitle(for id: String) -> String { preferences.title(for: id) }
    public func nickname(for id: String) -> String { preferences.nicknames[id] ?? "" }

    public func renameModel(_ id: String, nickname: String) async {
        let name = nickname.trimmingCharacters(in: .whitespacesAndNewlines)
        preferences.nicknames[id] = name.isEmpty ? nil : name
        await savePreferences()
    }

    func offerPendingRetry() {
        if lastRetryablePrompt != nil {
            turnState = .failed(GeminiFailure(message: "Ready to retry your previous message."))
        } else {
            turnState = .idle
        }
    }

    public func selectModel(_ id: String) async {
        guard canChangeModel, availableModels.contains(id) else { return }
        if modelUnavailable, case .failed = turnState { offerPendingRetry() }
        preferences.lastSelected = id
        if let activeThreadId { preferences.byThread[activeThreadId] = id }
        await savePreferences()
    }
}
