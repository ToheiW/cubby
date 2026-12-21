import CubbyClient
import SwiftUI

/// Searchable picker sheet for choosing an existing file-backed **Asset** to update with a
/// **Temporary Preview** PDF.
///
/// Pins **Suggested & Lesson Assets** at the top, followed by all file-backed **Assets** in the
/// **Vault**. Selecting an Asset runs preflight inspection and pushes
/// `ReplaceAssetFileConfirmContent` inside the same navigation stack.
public struct ReplaceTargetAssetPickerSheet: View {
    @Environment(\.dismiss) private var dismiss
    let store: GeminiStore
    let materialId: String
    let contextLessonId: String?
    let suggestedTargetAssetId: String?
    let onReplaced: ((ReplaceAssetFileResult) -> Void)?

    @State private var pickerData: ReplaceTargetAssetPickerData?
    @State private var searchText = ""
    @State private var isLoading = true
    @State private var loadError: String?
    @State private var inspectingAssetId: String?
    @State private var inspectError: String?
    @State private var selectedPreflight: AssetReplacementPreflight?

    public init(
        store: GeminiStore,
        materialId: String,
        contextLessonId: String? = nil,
        suggestedTargetAssetId: String? = nil,
        onReplaced: ((ReplaceAssetFileResult) -> Void)? = nil
    ) {
        self.store = store
        self.materialId = materialId
        self.contextLessonId = contextLessonId
        self.suggestedTargetAssetId = suggestedTargetAssetId
        self.onReplaced = onReplaced
    }

    private var trimmedQuery: String {
        searchText.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private var filteredSuggestedAndLesson: [MobileAssetSummary] {
        guard let pickerData else { return [] }
        return filterAssets(pickerData.suggestedAndLessonAssets)
    }

    private var filteredRemainingVaultAssets: [MobileAssetSummary] {
        guard let pickerData else { return [] }
        let pinnedIds = Set(pickerData.suggestedAndLessonAssets.map(\.id))
        let base = pickerData.allFileBackedAssets.filter { !pinnedIds.contains($0.id) }
        return filterAssets(base)
    }

    public var body: some View {
        NavigationStack {
            Group {
                if isLoading {
                    ProgressView("Loading Assets…")
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else if let loadError {
                    ContentUnavailableView(
                        "Assets Unavailable",
                        systemImage: "doc",
                        description: Text(loadError)
                    )
                } else if filteredSuggestedAndLesson.isEmpty && filteredRemainingVaultAssets.isEmpty {
                    ContentUnavailableView(
                        trimmedQuery.isEmpty ? "No File Assets Yet" : "No Matching Assets",
                        systemImage: "doc",
                        description: Text(
                            trimmedQuery.isEmpty
                                ? "Save or import a file-backed Asset first before updating one."
                                : "Try a different title or filename."
                        )
                    )
                } else {
                    List {
                        if let inspectError {
                            Section {
                                Label(inspectError, systemImage: "exclamationmark.triangle.fill")
                                    .font(.footnote)
                                    .foregroundStyle(.red)
                            }
                        }

                        if !filteredSuggestedAndLesson.isEmpty {
                            Section("Suggested & Lesson Assets") {
                                ForEach(filteredSuggestedAndLesson, id: \.id) { asset in
                                    assetRow(
                                        asset,
                                        isSuggested: asset.id == pickerData?.suggestedAsset?.id
                                    )
                                }
                            }
                        }

                        if !filteredRemainingVaultAssets.isEmpty {
                            Section(filteredSuggestedAndLesson.isEmpty ? "File Assets" : "All File Assets") {
                                ForEach(filteredRemainingVaultAssets, id: \.id) { asset in
                                    assetRow(asset, isSuggested: false)
                                }
                            }
                        }
                    }
                }
            }
            .navigationTitle("Update Existing Asset")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .searchable(text: $searchText, prompt: "Search file Assets")
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") {
                        dismiss()
                    }
                    .accessibilityIdentifier("cubby.replacePicker.cancel")
                }
            }
            .navigationDestination(item: $selectedPreflight) { preflight in
                ReplaceAssetFileConfirmContent(
                    preflight: preflight,
                    contextLessonId: contextLessonId,
                    onConfirm: { resetPrepProgress in
                        try await store.replaceExistingAssetWithPreview(
                            materialId: materialId,
                            targetAssetId: preflight.assetId,
                            resetPrepProgress: resetPrepProgress
                        )
                    },
                    onCompleted: { result in
                        onReplaced?(result)
                        dismiss()
                    }
                )
            }
        }
        .tint(CubbyGeminiTheme.accent)
        .accessibilityIdentifier("cubby.replacePicker")
        .task {
            await loadAssets()
        }
    }

    private func assetRow(_ asset: MobileAssetSummary, isSuggested: Bool) -> some View {
        Button {
            inspect(asset: asset)
        } label: {
            HStack(spacing: 10) {
                VStack(alignment: .leading, spacing: 3) {
                    HStack(spacing: 6) {
                        Text(asset.title)
                            .font(.body.weight(.medium))
                            .foregroundStyle(.primary)
                            .lineLimit(2)

                        if isSuggested {
                            Text("Suggested")
                                .font(.caption2.weight(.semibold))
                                .foregroundStyle(CubbyGeminiTheme.accent)
                                .padding(.horizontal, 6)
                                .padding(.vertical, 2)
                                .background(CubbyGeminiTheme.accent.opacity(0.12), in: Capsule())
                        }
                    }

                    HStack(spacing: 6) {
                        if let filename = asset.filename, !filename.isEmpty {
                            Text(filename)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }
                        Text("· \(ReplaceAssetFileConfirmContent.kindLabel(asset.kind))")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }

                Spacer(minLength: 8)

                if inspectingAssetId == asset.id {
                    ProgressView()
                        .controlSize(.small)
                } else {
                    Image(systemName: "chevron.right")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.tertiary)
                }
            }
            .frame(minHeight: 44, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(inspectingAssetId != nil)
        .accessibilityIdentifier("cubby.replacePicker.row.\(asset.id)")
    }

    private func filterAssets(_ assets: [MobileAssetSummary]) -> [MobileAssetSummary] {
        let query = trimmedQuery
        guard !query.isEmpty else { return assets }
        return assets.filter { asset in
            asset.title.localizedCaseInsensitiveContains(query)
                || (asset.filename?.localizedCaseInsensitiveContains(query) ?? false)
        }
    }

    private func loadAssets() async {
        isLoading = true
        loadError = nil
        do {
            pickerData = try await store.listFileBackedAssetsForReplacementPicker(
                lessonId: contextLessonId,
                suggestedTargetAssetId: suggestedTargetAssetId
            )
            isLoading = false
        } catch {
            loadError = error.localizedDescription
            isLoading = false
        }
    }

    private func inspect(asset: MobileAssetSummary) {
        guard inspectingAssetId == nil else { return }
        inspectingAssetId = asset.id
        inspectError = nil
        Task {
            defer { inspectingAssetId = nil }
            do {
                let preflight = try await store.inspectPreviewReplacement(
                    materialId: materialId,
                    targetAssetId: asset.id
                )
                selectedPreflight = preflight
            } catch {
                inspectError = error.localizedDescription
            }
        }
    }
}
