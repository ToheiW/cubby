import SwiftUI

struct GeminiAudienceMenu: View {
    let store: GeminiStore

    var body: some View {
        Menu {
            Picker("Audience", selection: Binding(
                get: { store.audience },
                set: { selection in Task { await store.selectAudience(selection) } }
            )) {
                ForEach(GeminiAudience.allCases, id: \.self) { profile in
                    Text(profile.label).tag(profile)
                }
            }
        } label: {
            HStack(spacing: 5) {
                Image(systemName: "person.2")
                Text(store.audience.title).lineLimit(1)
                Image(systemName: "chevron.down").font(.caption.bold())
            }
            .frame(minHeight: 44)
        }
        .accessibilityLabel("Audience, \(store.audience.label)")
        .accessibilityIdentifier("cubby.gemini.audience")
        .disabled(!store.canChangeModel)
    }
}

struct GeminiAudienceSettings: View {
    let store: GeminiStore

    var body: some View {
        List {
            Section {
                NavigationLink("Shared guidance") {
                    GuidanceEditor(store: store, profile: nil)
                }
            } footer: {
                Text("Shared guidance applies to every audience. Changes affect future messages and PDFs across chats on this iPhone.")
            }
            Section("Audiences") {
                ForEach(GeminiAudience.allCases, id: \.self) { profile in
                    NavigationLink {
                        GuidanceEditor(store: store, profile: profile)
                    } label: {
                        VStack(alignment: .leading, spacing: 3) {
                            Text(profile.title)
                            Text(profile.detail).font(.subheadline).foregroundStyle(.secondary)
                        }
                    }
                }
            }
        }
        .navigationTitle("Audience Profiles")
    }
}

private struct GuidanceEditor: View {
    let store: GeminiStore
    let profile: GeminiAudience?
    @Environment(\.dismiss) private var dismiss
    @State private var text: String
    @State private var saving = false
    @State private var failed = false

    init(store: GeminiStore, profile: GeminiAudience?) {
        self.store = store
        self.profile = profile
        _text = State(initialValue: store.guidance(for: profile))
    }

    private var suggested: String { profile?.suggested ?? GeminiAudience.shared }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(profile?.detail ?? "All audiences")
                .font(.subheadline).foregroundStyle(.secondary)
            TextEditor(text: $text)
                .accessibilityLabel("Design guidance")
                .padding(8)
                .overlay(RoundedRectangle(cornerRadius: 12).stroke(.secondary.opacity(0.3)))
            Button("Restore suggested wording") { text = suggested }
                .disabled(text == suggested)
                .frame(minHeight: 44)
        }
        .padding()
        .navigationTitle(profile?.title ?? "Shared Guidance")
        .toolbar {
            ToolbarItem(placement: .confirmationAction) {
                Button("Save") {
                    saving = true
                    Task {
                        defer { saving = false }
                        do {
                            try await store.saveGuidance(text, for: profile)
                            dismiss()
                        } catch { failed = true }
                    }
                }
                .disabled(text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || text == store.guidance(for: profile))
            }
        }
        .disabled(saving)
        .alert("Couldn’t save guidance", isPresented: $failed) {
            Button("OK", role: .cancel) {}
        }
    }
}
