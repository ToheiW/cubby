import CubbyClient
import Foundation

extension GeminiStore: PlanningChatTurnHost {
    func prepareInitialTurnContext(
        isCurrentTurn: @escaping @MainActor () -> Bool
    ) async -> InitialTurnPreparation {
        // Refresh attached Planning Context locally before Send (never reattaching removed context,
        // never substituting missing Slots/files, preserving typed instructions).
        var sentContextSnapshot: PlanningContextSnapshot? = nil
        var sentClassPulseSnapshot: PlanningClassPulseSnapshot? = nil
        var selectedFileAttachments: [GeminiAttachment] = []
        let sentScopeKey: String? = (activeThreadId == nil) ? currentScope.storageKey : nil
        let usedShortcut = (activeThreadId == nil) ? activeShortcut : nil

        if activeThreadId == nil {
            await refreshAvailableClassPulse()
            guard isCurrentTurn() else {
                return .ready(
                    InitialTurnPreparation.Ready(
                        sentContext: nil,
                        sentClassPulse: nil,
                        selectedFileAttachments: [],
                        sentScopeKey: sentScopeKey,
                        usedShortcut: usedShortcut
                    )
                )
            }
            if includeClassPulse, let pulse = availableClassPulse {
                sentClassPulseSnapshot = pulse
            }
        }

        if activeThreadId == nil,
            case .lesson(let lessonId, let slotOrigin) = currentScope,
            !isContextRemoved
        {
            let previousUnavailableNotice = unavailableSourceNotice
            let assembly = await PlanningContextAssembler.assemble(
                client: client,
                vaultId: resolvedVaultId,
                lessonId: lessonId,
                slotOrigin: slotOrigin,
                selectedAssetIds: selectedContextAssetIds,
                previousFingerprint: lastDraftFingerprint,
                activeClassId: availableClassPulse?.classId
            )
            guard isCurrentTurn() else {
                return .abortedUnavailableSource
            }
            selectedContextAssetIds = assembly.validSelectedAssetIds
            unavailableSourceNotice = assembly.unavailableNotice
            if assembly.didUpdateSinceDraft {
                contextUpdateNotice = PlanningContextAssembler.updatedDraftNotice
            }
            if let snapshot = assembly.snapshot?.withSelectedAssetIds(assembly.validSelectedAssetIds) {
                planningContext = snapshot
                lastDraftFingerprint = snapshot.contentFingerprint
                sentContextSnapshot = snapshot
                let fileResult = await PlanningContextAssembler.loadSelectedFileAttachments(from: snapshot)
                guard isCurrentTurn() else {
                    return .abortedUnavailableSource
                }
                selectedFileAttachments = fileResult.attachments
                if !fileResult.missingTitles.isEmpty {
                    let msg = "Selected file unavailable and could not be attached: \(fileResult.missingTitles.joined(separator: ", "))."
                    unavailableSourceNotice = [unavailableSourceNotice, msg]
                        .compactMap { $0 }
                        .joined(separator: " ")
                }
            } else {
                planningContext = nil
            }

            // If a Lesson, Slot, or selected file became newly unavailable right at Send time,
            // pause before sending so the teacher sees what can no longer be included with their
            // draft preserved intact (never substituting another Slot or file).
            if let newNotice = unavailableSourceNotice, newNotice != previousUnavailableNotice {
                return .abortedUnavailableSource
            }
        }

        return .ready(
            InitialTurnPreparation.Ready(
                sentContext: sentContextSnapshot,
                sentClassPulse: sentClassPulseSnapshot,
                selectedFileAttachments: selectedFileAttachments,
                sentScopeKey: sentScopeKey,
                usedShortcut: usedShortcut
            )
        )
    }

    func commitUserMessage(
        _ message: GeminiChatMessage,
        createdNewThread: Bool,
        sentScopeKey: String?
    ) async {
        lastRetryablePrompt = nil
        lastRetryAttachments = []
        if createdNewThread {
            await savePreferences()
            if let sentScopeKey {
                draftSaveTask?.cancel()
                try? await chatDatabase.deleteDraft(vaultId: resolvedVaultId, scopeKey: sentScopeKey)
                activeShortcut = nil
            }
        }
        try? await chatDatabase.upsertMessage(message)
    }

    func clearBannerIfMatching(requestId: String) {
        if activeBanner?.identity.requestId == requestId {
            activeBanner = nil
        }
    }

    func notifyVaultDidMutate() {
        onVaultDidMutate?()
    }

    func triggerResumeReload() async {
        await resumeSavedWork()
    }

    func refreshRecentMaterials() async {
        await refreshRecentMaterials(limit: 50)
    }
}
