import CubbyClient
import Foundation
import os

extension GeminiStore {
    // MARK: - Vault Identity & Scoped Draft Persistence

    func ensureVaultIdLoaded() async {
        if !resolvedVaultId.isEmpty { return }
        if let status = try? await client.syncStatus(), !status.vaultId.isEmpty {
            resolvedVaultId = status.vaultId
        } else {
            resolvedVaultId = client.vaultPath
        }
    }

    func scheduleScopedDraftSave() {
        guard activeThreadId == nil, !isRestoringScopedDraft else { return }
        let scope = currentScope
        let draft = currentDraftSnapshot(for: scope)
        let db = chatDatabase
        draftSaveTask?.cancel()
        draftSaveTask = Task { @MainActor [weak self] in
            guard let self else { return }
            await self.ensureVaultIdLoaded()
            guard !Task.isCancelled else { return }
            let vaultId = self.resolvedVaultId
            if draft.isMeaningfullyEmpty {
                try? await db.deleteDraft(vaultId: vaultId, scopeKey: scope.storageKey)
            } else {
                try? await db.saveDraft(vaultId: vaultId, scopeKey: scope.storageKey, draft: draft)
            }
        }
    }

    func persistCurrentDraftIfNeeded() async {
        guard activeThreadId == nil else { return }
        draftSaveTask?.cancel()
        await ensureVaultIdLoaded()
        let scope = currentScope
        let draft = currentDraftSnapshot(for: scope)
        if draft.isMeaningfullyEmpty {
            try? await chatDatabase.deleteDraft(vaultId: resolvedVaultId, scopeKey: scope.storageKey)
        } else {
            try? await chatDatabase.saveDraft(
                vaultId: resolvedVaultId,
                scopeKey: scope.storageKey,
                draft: draft
            )
        }
    }

    private func currentDraftSnapshot(for scope: PlanningDraftScope) -> PlanningDraftState {
        PlanningDraftState(
            scope: scope,
            text: draftText,
            audienceRawValue: draftAudience.rawValue,
            selectedAssetIds: selectedContextAssetIds,
            isContextRemoved: isContextRemoved,
            includeClassPulse: includeClassPulse,
            activeShortcut: activeShortcut,
            lastSnapshotFingerprint: lastDraftFingerprint,
            updatedAt: Date()
        )
    }

    // MARK: - Conflict-Checked Session Entry

    /// Opens a contextual draft for a Lesson (and optional explicit Timetable Slot).
    ///
    /// Returns `false` and populates `activeRequestConflict` if another request or paused
    /// confirmation is active, without mutating or cancelling anything.
    @discardableResult
    public func openContextualDraft(
        lessonId: String,
        slot: PlanningSlotOrigin? = nil
    ) async -> Bool {
        let targetScope = PlanningDraftScope.lesson(lessonId: lessonId, slot: slot)
        if hasActiveRequest {
            if activeThreadId == nil && currentScope == targetScope {
                return true
            }
            activeRequestConflict = makeConflict(
                for: .contextualNewChat(lessonId: lessonId, slot: slot)
            )
            return false
        }
        await transitionToDraftScope(targetScope)
        return true
    }

    /// Opens a general (non-contextual) draft in the Gemini tab.
    ///
    /// Returns `false` and populates `activeRequestConflict` if another request or paused
    /// confirmation is active.
    @discardableResult
    public func openGeneralDraft() async -> Bool {
        if hasActiveRequest {
            if activeThreadId == nil && currentScope == .general {
                return true
            }
            activeRequestConflict = makeConflict(for: .generalNewChat)
            return false
        }
        await transitionToDraftScope(.general)
        return true
    }

    /// Opens a fresh Classroom triage draft pre-populated with waiting **Unsorted Notes**
    /// (never leaving the teacher to copy/paste raw notes manually).
    ///
    /// Respects active-request conflict detection just like `openGeneralDraft()`.
    @discardableResult
    public func openClassroomTriageDraft(notes: [MobileUnsortedNote]) async -> Bool {
        guard !notes.isEmpty else {
            return await openGeneralDraft()
        }
        let prompt = Self.classroomTriagePrompt(for: notes)
        if hasActiveRequest {
            activeRequestConflict = makeConflict(for: .classroomTriage(prompt: prompt))
            return false
        }
        await transitionToDraftScope(.general)
        draftText = prompt
        return true
    }

    /// Formats waiting **Unsorted Notes** into a ready-to-send Classroom triage prompt for Gemini.
    public static func classroomTriagePrompt(for notes: [MobileUnsortedNote]) -> String {
        guard !notes.isEmpty else {
            return "Help me triage my waiting Class Unsorted Notes."
        }
        let header = notes.count == 1
            ? "Please triage this waiting Class Unsorted Note into structured Observation(s):"
            : "Please triage these \(notes.count) waiting Class Unsorted Notes into structured Observations:"
        let lines = notes.enumerated().map { index, note -> String in
            let datePrefix = String(note.capturedAt.prefix(10))
            let trimmed = note.rawText.trimmingCharacters(in: .whitespacesAndNewlines)
            return "\(index + 1). [id: \(note.id) | \(datePrefix)] \(trimmed)"
        }.joined(separator: "\n")
        return """
        \(header)

        \(lines)

        Check my Class roster and Learning Domains first, split multi-Student notes accurately into separate Observations without guessing ambiguous student names, and ask me before dismissing anything that shouldn't become an Observation.
        """
    }

    /// Opens a fresh Planning Chat draft pre-populated to refresh the active Class's **Class Pulse**
    /// using `get_planning_insights(mode: "refresh")` and `update_class_teaching_pulse` (`ADR-0021`).
    @discardableResult
    public func openClassPulseRefreshDraft(
        pulse: MobileClassPulse? = nil,
        className: String? = nil
    ) async -> Bool {
        let prompt = Self.classPulseRefreshPrompt(pulse: pulse, className: className)
        if hasActiveRequest {
            activeRequestConflict = makeConflict(for: .classPulseRefresh(prompt: prompt))
            return false
        }
        await transitionToDraftScope(.general)
        includeClassPulse = true
        draftText = prompt
        scheduleScopedDraftSave()
        return true
    }

    /// Formats a ready-to-send prompt for refreshing the **Class Pulse** from recent **Observations**
    /// and **Lesson Reflections** while keeping the pinned **Active Theme** intact.
    public static func classPulseRefreshPrompt(
        pulse: MobileClassPulse? = nil,
        className: String? = nil
    ) -> String {
        let target = className.flatMap { $0.isEmpty ? nil : $0 } ?? "my active Class"
        let themeNote: String
        if let themeName = pulse?.activeTheme?.name, !themeName.isEmpty {
            if let focus = pulse?.themeFocusNote?.trimmingCharacters(in: .whitespacesAndNewlines), !focus.isEmpty {
                themeNote = "Keep the pinned Active Theme (\(themeName) — \(focus)) unchanged."
            } else {
                themeNote = "Keep the pinned Active Theme (\(themeName)) unchanged."
            }
        } else {
            themeNote = "Preserve any pinned Active Theme and focus note unless I ask to change them."
        }
        return """
        Please refresh the Class Pulse for \(target):
        1. Call get_planning_insights with mode "refresh" to review recent planning-eligible Observations and Lesson Reflections.
        2. Draft 5–8 concise class-level bullets (~150 words) covering interests/hooks, attention & pacing sweet spot, emerging skills, and recent teaching takeaways. Keep it free of individual Student names and treat signals as lightweight soft hints.
        3. \(themeNote)
        4. Show me the proposed update first, then call update_class_teaching_pulse once I approve.
        """
    }

    /// Selects an existing thread only after resolving any active request or paused confirmation.
    @discardableResult
    public func requestSelectThread(_ threadId: String) async -> Bool {
        if hasActiveRequest && activeThreadId != threadId {
            activeRequestConflict = makeConflict(for: .selectThread(threadId: threadId))
            return false
        }
        await persistCurrentDraftIfNeeded()
        await selectThread(threadId)
        return true
    }

    private func makeConflict(for destination: GeminiSessionRequest) -> ActiveRequestConflict {
        let activeTitle: String
        if let activeThreadId,
            let thread = threads.first(where: { $0.id == activeThreadId })
        {
            activeTitle = thread.title
        } else if let ctx = planningContext {
            activeTitle = ctx.lessonTitle
        } else {
            activeTitle = GeminiDefaults.defaultThreadTitle
        }
        return ActiveRequestConflict(
            activeThreadId: activeThreadId,
            activeThreadTitle: activeTitle,
            isAwaitingConfirmation: isAwaitingConfirmation,
            pendingDestination: destination
        )
    }

    /// Teacher chose to return to the active request or paused confirmation.
    public func resolveConflictReturnToActive() {
        activeRequestConflict = nil
    }

    /// Teacher chose to explicitly cancel the active request/confirmation and proceed to the
    /// requested destination.
    public func resolveConflictCancelAndContinue() async {
        guard let conflict = activeRequestConflict else { return }
        activeRequestConflict = nil
        if isAwaitingConfirmation {
            await cancelPendingToolCall()
        } else {
            cancelCurrentTurn()
        }
        switch conflict.pendingDestination {
        case .generalNewChat:
            await transitionToDraftScope(.general)
        case .classroomTriage(let prompt):
            await transitionToDraftScope(.general)
            draftText = prompt
        case .classPulseRefresh(let prompt):
            await transitionToDraftScope(.general)
            includeClassPulse = true
            draftText = prompt
        case .contextualNewChat(let lessonId, let slot):
            await transitionToDraftScope(.lesson(lessonId: lessonId, slot: slot))
        case .selectThread(let threadId):
            await selectThread(threadId)
        }
    }

    /// Dismissing the conflict prompt changes nothing.
    public func dismissConflict() {
        activeRequestConflict = nil
    }

    private func transitionToDraftScope(_ targetScope: PlanningDraftScope) async {
        await persistCurrentDraftIfNeeded()
        await ensureVaultIdLoaded()
        try? await chatDatabase.initialize()

        threadSelectionGeneration &+= 1
        activeThreadId = nil
        messages = []
        previewsByMaterialId = [:]
        turnState = .idle
        lastRetryablePrompt = nil
        retryableLoopContext = nil
        currentScope = targetScope
        contextUpdateNotice = nil
        unavailableSourceNotice = nil

        let savedDraft = try? await chatDatabase.loadDraft(
            vaultId: resolvedVaultId,
            scopeKey: targetScope.storageKey
        )

        isRestoringScopedDraft = true
        if let savedDraft {
            draftText = savedDraft.text
            draftAudience = GeminiAudience(rawValue: savedDraft.audienceRawValue) ?? .auto
            selectedContextAssetIds = savedDraft.selectedAssetIds
            isContextRemoved = savedDraft.isContextRemoved
            includeClassPulse = savedDraft.includeClassPulse
            activeShortcut = savedDraft.activeShortcut
            lastDraftFingerprint = savedDraft.lastSnapshotFingerprint
        } else {
            draftText = ""
            draftAudience = .auto
            selectedContextAssetIds = []
            isContextRemoved = false
            includeClassPulse = true
            activeShortcut = nil
            lastDraftFingerprint = nil
        }
        pendingAttachments = []
        isRestoringScopedDraft = false

        await refreshAvailableClassPulse()

        switch targetScope {
        case .general:
            planningContext = nil
        case .lesson:
            if isContextRemoved {
                planningContext = nil
            } else {
                await refreshPlanningContext()
            }
        }
    }

    // MARK: - Class Pulse Pill Controls (`ADR-0021`)

    public func refreshAvailableClassPulse() async {
        guard let view = try? await client.classNotes(classId: nil, todayOverride: nil) else {
            availableClassPulse = nil
            return
        }
        availableClassPulse = PlanningClassPulseSnapshot.from(
            pulse: view.classPulse,
            className: view.selectedClass?.name
        )
    }

    public func toggleIncludeClassPulse() {
        includeClassPulse.toggle()
        scheduleScopedDraftSave()
    }

    public func setIncludeClassPulse(_ enabled: Bool) {
        includeClassPulse = enabled
        scheduleScopedDraftSave()
    }

    // MARK: - Planning Context Card Controls (Local Only, Zero Network Traffic)

    public func toggleContextAssetSelection(_ assetId: String) {
        guard !isContextRemoved else { return }
        if selectedContextAssetIds.contains(assetId) {
            selectedContextAssetIds.remove(assetId)
        } else {
            selectedContextAssetIds.insert(assetId)
        }
        if let current = planningContext {
            planningContext = current.withSelectedAssetIds(selectedContextAssetIds)
        }
        scheduleScopedDraftSave()
    }

    public func removePlanningContext() {
        isContextRemoved = true
        planningContext = nil
        selectedContextAssetIds = []
        contextUpdateNotice = nil
        unavailableSourceNotice = nil
        scheduleScopedDraftSave()
    }

    /// Re-attaches the originating Lesson's Planning Context when the teacher taps Undo.
    public func restorePlanningContext() async {
        guard case .lesson = currentScope, isContextRemoved else { return }
        isContextRemoved = false
        await refreshPlanningContext()
    }

    /// Refreshes attached Planning Context from the local Vault with zero network traffic.
    /// Preserves typed instructions, never reattaches removed context, and never substitutes
    /// missing Slots or files.
    public func refreshPlanningContext() async {
        guard activeThreadId == nil,
            case .lesson(let lessonId, let slotOrigin) = currentScope,
            !isContextRemoved
        else {
            return
        }
        await ensureVaultIdLoaded()
        await refreshAvailableClassPulse()

        let result = await PlanningContextAssembler.assemble(
            client: client,
            vaultId: resolvedVaultId,
            lessonId: lessonId,
            slotOrigin: slotOrigin,
            selectedAssetIds: selectedContextAssetIds,
            previousFingerprint: lastDraftFingerprint,
            activeClassId: availableClassPulse?.classId
        )

        selectedContextAssetIds = result.validSelectedAssetIds
        unavailableSourceNotice = result.unavailableNotice
        if result.didUpdateSinceDraft {
            contextUpdateNotice = PlanningContextAssembler.updatedDraftNotice
        }

        if let snapshot = result.snapshot?.withSelectedAssetIds(result.validSelectedAssetIds) {
            planningContext = snapshot
            if lastDraftFingerprint == nil || result.didUpdateSinceDraft {
                lastDraftFingerprint = snapshot.contentFingerprint
            }
        } else {
            planningContext = nil
        }
        scheduleScopedDraftSave()
    }

    // MARK: - Editable Shortcuts & Create PDF from Formatted Reply

    /// Populates the editable composer with the shortcut's starter prompt without auto-sending.
    public func applyShortcut(_ shortcut: PlanningShortcut) {
        activeShortcut = shortcut
        draftText = shortcut.defaultPrompt
        scheduleScopedDraftSave()
    }

    /// Requests a printable A4 PDF from an existing formatted assistant reply.
    public func createPDFFromMessage(messageId: String) async {
        guard !isOffline, !isBusy, !isAwaitingConfirmation else { return }
        guard let message = messages.first(where: { $0.id == messageId && $0.role == .model }) else {
            return
        }
        let excerpt = message.text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !excerpt.isEmpty else { return }
        await sendPrompt(
            "Create a printable A4 PDF based on your previous response above. Keep it clean, classroom-ready, and well formatted for A4 printing."
        )
    }

    // MARK: - Global Banners (Vault + Conversation + Request Guarded)

    func emitCompletionBannerIfHidden(threadId: String, requestId: String) {
        guard presentationMode == .hidden,
            !cancelledRequestIds.contains(requestId),
            !resolvedVaultId.isEmpty
        else {
            return
        }
        let title: String
        if let previewTitle = activeTurnCreatedPreviewTitle, !previewTitle.isEmpty {
            title = previewTitle
        } else if let thread = threads.first(where: { $0.id == threadId }) {
            title = thread.title
        } else {
            title = "Reply"
        }
        activeBanner = GeminiGlobalBanner(
            identity: GeminiBannerIdentity(
                vaultId: resolvedVaultId,
                threadId: threadId,
                requestId: requestId
            ),
            kind: .resultReady(
                title: title,
                previewMaterialId: activeTurnCreatedPreviewMaterialId
            )
        )
    }

    func emitConfirmationBannerIfHidden(
        threadId: String,
        requestId: String,
        pending: PendingToolCall
    ) {
        guard presentationMode == .hidden,
            !cancelledRequestIds.contains(requestId),
            !resolvedVaultId.isEmpty
        else {
            return
        }
        activeBanner = GeminiGlobalBanner(
            identity: GeminiBannerIdentity(
                vaultId: resolvedVaultId,
                threadId: threadId,
                requestId: requestId
            ),
            kind: .confirmationNeeded(
                toolName: pending.toolName,
                actionTitle: pending.actionTitle
            )
        )
    }

    /// Routes the teacher to the banner's originating conversation after verifying Vault,
    /// conversation, and request identity. Never cancels a paused confirmation or active turn.
    @discardableResult
    public func openBanner(_ banner: GeminiGlobalBanner) async -> Bool {
        await ensureVaultIdLoaded()
        guard banner.identity.vaultId == resolvedVaultId,
            !cancelledRequestIds.contains(banner.identity.requestId),
            threads.contains(where: { $0.id == banner.identity.threadId })
        else {
            if activeBanner?.id == banner.id {
                activeBanner = nil
            }
            return false
        }

        if case .confirmationNeeded = banner.kind {
            guard isAwaitingConfirmation,
                let paused = pausedContext,
                paused.threadId == banner.identity.threadId,
                paused.requestId == banner.identity.requestId
            else {
                if activeBanner?.id == banner.id {
                    activeBanner = nil
                }
                return false
            }
        }

        if activeBanner?.id == banner.id {
            activeBanner = nil
        }

        // Focus the originating thread WITHOUT cancelling any active/paused turn!
        if activeThreadId != banner.identity.threadId {
            threadSelectionGeneration &+= 1
            let selectionGen = threadSelectionGeneration
            activeThreadId = banner.identity.threadId
            do {
                let loadedMessages = try await chatDatabase.loadMessages(threadId: banner.identity.threadId)
                let loadedPreviews = try await chatDatabase.loadPreviewMaterials(threadId: banner.identity.threadId)
                guard selectionGen == threadSelectionGeneration,
                    activeThreadId == banner.identity.threadId
                else {
                    return false
                }
                messages = loadedMessages
                installLoadedPreviews(loadedPreviews)
            } catch {
                return false
            }
        }
        return true
    }

    /// Dismisses the visible banner. For a paused confirmation banner, this leaves the action
    /// paused and NEVER treats dismissal as consent.
    public func dismissBanner() {
        activeBanner = nil
    }
}
