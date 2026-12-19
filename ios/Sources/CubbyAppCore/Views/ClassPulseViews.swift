import CubbyClient
import Foundation
import SwiftUI

/// Compact **Class Pulse** summary row shown at the top of `Class → Roster` (`ADR-0021`).
struct ClassPulseSummaryRow: View {
    let pulse: MobileClassPulse?
    let onTap: () -> Void

    private var ageLabel: String? {
        guard let pulse else { return nil }
        if pulse.ageDays <= 0 { return "Updated today" }
        if pulse.ageDays == 1 { return "Updated 1 day ago" }
        return "Updated \(pulse.ageDays) days ago"
    }

    private var hasContent: Bool {
        guard let pulse else { return false }
        return !pulse.bodyMarkdown.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            || pulse.activeTheme != nil
            || (pulse.themeFocusNote?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty == false)
    }

    var body: some View {
        Button(action: onTap) {
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 8) {
                    Label("Class Pulse", systemImage: "waveform.path.ecg")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(.primary)

                    Spacer(minLength: 4)

                    if let pulse, pulse.isStale {
                        Text("Stale")
                            .font(.caption2.weight(.semibold))
                            .padding(.horizontal, 7)
                            .padding(.vertical, 2)
                            .background(Capsule().fill(Color.orange.opacity(0.16)))
                            .foregroundStyle(.orange)
                    } else if let ageLabel, hasContent {
                        Text(ageLabel)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }

                    Image(systemName: "chevron.right")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.tertiary)
                }

                if let theme = pulse?.activeTheme {
                    HStack(spacing: 6) {
                        Text("Theme: \(theme.name)")
                            .font(.caption.weight(.medium))
                            .foregroundStyle(CubbyTheme.accentEmphasis)
                        if let focus = pulse?.themeFocusNote?.trimmingCharacters(in: .whitespacesAndNewlines),
                           !focus.isEmpty
                        {
                            Text("· \(focus)")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }
                    }
                }

                if let body = pulse?.bodyMarkdown.trimmingCharacters(in: .whitespacesAndNewlines),
                   !body.isEmpty
                {
                    Text(body)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .lineLimit(2)
                        .multilineTextAlignment(.leading)
                } else {
                    Text("Capture your active Theme, pacing sweet spot, and emerging skills to softly guide AI lesson planning.")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.leading)
                }
            }
            .padding(.vertical, 4)
            .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("cubby.class.pulseRow")
    }
}

/// Editor sheet for the active **Class**'s **Class Pulse** (`ADR-0021`):
/// - Pinned **Active Theme** picker (Vault Themes + none)
/// - Optional 1-line **Theme Focus Note**
/// - Concise Markdown **Class Pulse** editor (~150 words / 5–8 bullet guidance)
/// - *"Updated X days ago"* + 21-day stale indicator
/// - **"Refresh with Gemini"** button launching a prefilled Planning Chat
public struct ClassPulseEditorSheet: View {
    @Environment(\.dismiss) private var dismiss
    @Bindable var store: ClassStore
    let environment: CubbyAppEnvironment

    @State private var selectedThemeId: String
    @State private var themeFocusNote: String
    @State private var bodyMarkdown: String
    @State private var isSaving = false
    @State private var confirmDiscard = false
    @State private var errorMessage: String?

    private let initialThemeId: String
    private let initialFocusNote: String
    private let initialBody: String

    public init(store: ClassStore, environment: CubbyAppEnvironment) {
        self.store = store
        self.environment = environment
        let existing = store.classPulse
        let themeId = existing?.currentThemeId ?? ""
        let focus = existing?.themeFocusNote ?? ""
        let body = existing?.bodyMarkdown ?? ""
        self.initialThemeId = themeId
        self.initialFocusNote = focus
        self.initialBody = body
        _selectedThemeId = State(initialValue: themeId)
        _themeFocusNote = State(initialValue: focus)
        _bodyMarkdown = State(initialValue: body)
    }

    private var hasUnsavedChanges: Bool {
        selectedThemeId != initialThemeId
            || themeFocusNote != initialFocusNote
            || bodyMarkdown != initialBody
    }

    private var wordCount: Int {
        bodyMarkdown
            .split { $0.isWhitespace || $0.isNewline }
            .count
    }

    private var ageSummary: String? {
        guard let pulse = store.classPulse else { return nil }
        if pulse.ageDays <= 0 { return "Updated today" }
        if pulse.ageDays == 1 { return "Updated 1 day ago" }
        return "Updated \(pulse.ageDays) days ago"
    }

    public var body: some View {
        NavigationStack {
            Form {
                if let pulse = store.classPulse, let ageSummary {
                    Section {
                        HStack(spacing: 8) {
                            Image(systemName: pulse.isStale ? "clock.badge.exclamationmark" : "clock")
                                .foregroundStyle(pulse.isStale ? .orange : CubbyTheme.emerald)
                            Text(ageSummary)
                                .font(.subheadline)
                            Spacer()
                            if pulse.isStale {
                                Text("21+ days · Refresh suggested")
                                    .font(.caption2.weight(.semibold))
                                    .padding(.horizontal, 8)
                                    .padding(.vertical, 3)
                                    .background(Capsule().fill(Color.orange.opacity(0.16)))
                                    .foregroundStyle(.orange)
                            } else if pulse.teacherEdited {
                                Text("Teacher edited")
                                    .font(.caption2.weight(.semibold))
                                    .padding(.horizontal, 8)
                                    .padding(.vertical, 3)
                                    .background(Capsule().fill(CubbyTheme.accent.opacity(0.14)))
                                    .foregroundStyle(CubbyTheme.accentEmphasis)
                            }
                        }
                    }
                }

                Section {
                    Picker("Active Theme", selection: $selectedThemeId) {
                        Text("None").tag("")
                        ForEach(store.availableThemes, id: \.id) { theme in
                            Text(theme.name).tag(theme.id)
                        }
                        if !selectedThemeId.isEmpty,
                           !store.availableThemes.contains(where: { $0.id == selectedThemeId }),
                           let currentTheme = store.classPulse?.activeTheme
                        {
                            Text(currentTheme.name).tag(currentTheme.id)
                        }
                    }
                    .accessibilityIdentifier("cubby.classPulse.themePicker")

                    TextField(
                        "Optional 1-line focus (e.g. Week 3 of 8 — insects)",
                        text: $themeFocusNote
                    )
                    .accessibilityIdentifier("cubby.classPulse.focusNoteField")
                } header: {
                    Text("Pinned Active Theme")
                } footer: {
                    Text("Survives routine Class Pulse refreshes across 7–8 week theme blocks.")
                }

                Section {
                    TextEditor(text: $bodyMarkdown)
                        .font(.body)
                        .frame(minHeight: 180)
                        .accessibilityLabel("Class Pulse Markdown")
                        .accessibilityIdentifier("cubby.classPulse.bodyEditor")
                } header: {
                    HStack {
                        Text("Class Pulse")
                        Spacer()
                        Text("\(wordCount) words")
                            .font(.caption)
                            .textCase(nil)
                            .foregroundStyle(wordCount > 200 ? .orange : .secondary)
                    }
                } footer: {
                    Text("Aim for ~150 words / 5–8 class-level bullets: interests & hooks, pacing sweet spot, emerging skills, and recent teaching takeaways. Avoid individual student names.")
                }

                if environment.geminiStore?.hasConfiguredAPIKey == true {
                    Section {
                        Button {
                            CubbyTheme.triggerLightImpactHaptic()
                            dismiss()
                            store.requestRefreshClassPulseWithGemini()
                        } label: {
                            Label("Refresh with Gemini", systemImage: "sparkles")
                                .font(.subheadline.weight(.semibold))
                                .frame(maxWidth: .infinity, alignment: .center)
                                .frame(minHeight: 36)
                        }
                        .accessibilityIdentifier("cubby.classPulse.refreshWithGemini")
                    } footer: {
                        Text("Opens a Planning Chat prefilled to review recent planning-eligible Observations and Lesson Reflections via get_planning_insights.")
                    }
                }

                if let errorMessage {
                    Section {
                        Text(errorMessage)
                            .font(.footnote)
                            .foregroundStyle(.red)
                    }
                }
            }
            .disabled(isSaving)
            .navigationTitle("Class Pulse")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") {
                        if hasUnsavedChanges { confirmDiscard = true }
                        else { dismiss() }
                    }
                    .disabled(isSaving)
                    .confirmationDialog("Discard changes?", isPresented: $confirmDiscard) {
                        Button("Discard Changes", role: .destructive) { dismiss() }
                    }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save") {
                        Task { await save() }
                    }
                    .disabled(isSaving || !hasUnsavedChanges)
                    .accessibilityIdentifier("cubby.classPulse.saveButton")
                }
            }
            .task {
                await store.loadThemesForPulseEditor()
            }
        }
        .interactiveDismissDisabled(hasUnsavedChanges || isSaving)
        .presentationDetents([.large])
        .presentationDragIndicator(.visible)
        .tint(CubbyTheme.emerald)
    }

    private func save() async {
        isSaving = true
        errorMessage = nil
        defer { isSaving = false }
        do {
            try await store.saveClassPulse(
                bodyMarkdown: bodyMarkdown,
                currentThemeId: selectedThemeId.isEmpty ? nil : selectedThemeId,
                themeFocusNote: themeFocusNote
            )
            CubbyTheme.triggerSuccessHaptic()
            dismiss()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}
