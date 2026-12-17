import SwiftUI

struct GeminiModelPicker: View {
    let store: GeminiStore
    @Environment(\.dismiss) private var dismiss
    @State private var editingID: String?
    @State private var nickname = ""

    var body: some View {
        NavigationStack {
            List {
                if let notice = store.modelNotice {
                    Text(notice).font(.callout).foregroundStyle(.secondary)
                }
                if store.modelUnavailable {
                    Label("\(store.modelTitle) is unavailable. Choose another model.",
                          systemImage: "exclamationmark.triangle")
                }
                ForEach(store.availableModels, id: \.self) { id in
                    HStack {
                        Button {
                            Task {
                                await store.selectModel(id)
                                if store.modelName == id { dismiss() }
                            }
                        } label: {
                            HStack {
                                VStack(alignment: .leading, spacing: 4) {
                                    Text(store.modelTitle(for: id)).font(.headline)
                                    Text(id).font(.caption).foregroundStyle(.secondary)
                                }
                                Spacer()
                                if store.modelName == id {
                                    Image(systemName: "checkmark").foregroundStyle(.tint)
                                }
                            }
                            .frame(minHeight: 44)
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                        .accessibilityAddTraits(store.modelName == id ? .isSelected : [])
                        Button {
                            nickname = store.nickname(for: id)
                            editingID = id
                        } label: {
                            Image(systemName: "pencil").frame(width: 44, height: 44)
                        }
                        .buttonStyle(.borderless)
                        .accessibilityLabel("Rename \(store.modelTitle(for: id))")
                    }
                }
                if store.availableModels.isEmpty && !store.refreshingModels {
                    Text("No compatible models found. Check your API key and refresh.")
                }
                Button {
                    Task { await store.refreshModels() }
                } label: {
                    HStack(spacing: 8) {
                        Label("Refresh models", systemImage: "arrow.clockwise")
                        Spacer()
                        if store.refreshingModels { ProgressView() }
                    }
                    .frame(minHeight: 44)
                }
                .disabled(store.refreshingModels)
            }
            .navigationTitle("Choose Model")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
            }
            .alert("Rename Model", isPresented: Binding(
                get: { editingID != nil },
                set: { if !$0 { editingID = nil } }
            ), presenting: editingID) { id in
                TextField("Nickname", text: $nickname)
                Button("Save") {
                    Task { await store.renameModel(id, nickname: nickname) }
                }
                Button("Cancel", role: .cancel) {}
            } message: { id in
                Text("Leave blank to restore the default name for \(id).")
            }
        }
    }
}
