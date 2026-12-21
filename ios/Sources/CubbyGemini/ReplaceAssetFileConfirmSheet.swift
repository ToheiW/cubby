import CubbyClient
import SwiftUI

/// Compact confirmation body for replacing an existing file-backed **Asset**'s file in place.
///
/// Reused both inside `ReplaceAssetFileConfirmSheet` (direct confirmation from a one-tap chip or
/// `AssetDetailView`) and as the pushed destination of `ReplaceTargetAssetPickerSheet`.
public struct ReplaceAssetFileConfirmContent: View {
    let preflight: AssetReplacementPreflight
    let contextLessonId: String?
    let onConfirm: (_ resetPrepProgress: Bool) async throws -> ReplaceAssetFileResult
    let onCompleted: (ReplaceAssetFileResult) -> Void

    @State private var resetPrepProgress = true
    @State private var isReplacing = false
    @State private var errorMessage: String?

    public init(
        preflight: AssetReplacementPreflight,
        contextLessonId: String? = nil,
        onConfirm: @escaping (_ resetPrepProgress: Bool) async throws -> ReplaceAssetFileResult,
        onCompleted: @escaping (ReplaceAssetFileResult) -> Void
    ) {
        self.preflight = preflight
        self.contextLessonId = contextLessonId
        self.onConfirm = onConfirm
        self.onCompleted = onCompleted
    }

    public var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                fileComparisonCard

                if preflight.isIdenticalToCurrent {
                    identicalFileCallout
                }

                if preflight.affectsOtherLessons(contextLessonId: contextLessonId) {
                    multiLessonWarningCallout
                }

                if preflight.groupTitle != nil || !preflight.activeTimetableWeekStarts.isEmpty {
                    quietMetadataSection
                }

                if !preflight.matchingOtherAssets.isEmpty {
                    duplicateOtherAssetsNotice
                }

                if preflight.hasPrepProgressToReset && !preflight.isIdenticalToCurrent {
                    prepResetCard
                }

                if let errorMessage {
                    Label(errorMessage, systemImage: "exclamationmark.triangle.fill")
                        .font(.footnote)
                        .foregroundStyle(.red)
                        .padding(12)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(
                            Color.red.opacity(0.08),
                            in: RoundedRectangle(cornerRadius: 12, style: .continuous)
                        )
                        .accessibilityIdentifier("cubby.replaceAsset.error")
                }

                Button {
                    performReplace()
                } label: {
                    HStack(spacing: 8) {
                        if isReplacing {
                            ProgressView()
                                .controlSize(.small)
                                .tint(CubbyGeminiTheme.bubbleForeground)
                        } else {
                            Image(systemName: "arrow.triangle.2.circlepath")
                        }
                        Text(isReplacing ? "Replacing File…" : "Replace File")
                    }
                    .font(.headline)
                    .foregroundStyle(CubbyGeminiTheme.bubbleForeground)
                    .frame(maxWidth: .infinity, minHeight: 48)
                    .background(
                        (preflight.isIdenticalToCurrent || isReplacing)
                            ? Color.secondary.opacity(0.35)
                            : CubbyGeminiTheme.bubbleBackground,
                        in: RoundedRectangle(cornerRadius: 14, style: .continuous)
                    )
                }
                .buttonStyle(.plain)
                .disabled(preflight.isIdenticalToCurrent || isReplacing)
                .accessibilityIdentifier("cubby.replaceAsset.confirm")
            }
            .padding(16)
        }
        .background(CubbyGeminiTheme.primaryBackground)
        .navigationTitle("Replace File")
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
        .interactiveDismissDisabled(isReplacing)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("cubby.replaceAsset.confirmContent")
    }

    // MARK: - Sections

    private var fileComparisonCard: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(preflight.title)
                .font(.headline)
                .foregroundStyle(.primary)
                .accessibilityIdentifier("cubby.replaceAsset.assetTitle")

            VStack(alignment: .leading, spacing: 8) {
                fileRow(
                    label: "Current",
                    filename: preflight.currentFilename ?? (preflight.currentIsMissing ? "Missing file" : "Current file"),
                    sizeBytes: preflight.currentIsMissing ? nil : preflight.currentSizeBytes,
                    kind: preflight.currentKind,
                    isEmphasized: false
                )
                .accessibilityIdentifier("cubby.replaceAsset.currentFile")

                HStack(spacing: 6) {
                    Image(systemName: "arrow.down")
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.secondary)
                    if preflight.changesFileKind {
                        Text("\(Self.kindLabel(preflight.currentKind)) → \(Self.kindLabel(preflight.proposed.kind))")
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(CubbyGeminiTheme.accent)
                            .padding(.horizontal, 8)
                            .padding(.vertical, 3)
                            .background(CubbyGeminiTheme.accent.opacity(0.12), in: Capsule())
                            .accessibilityIdentifier("cubby.replaceAsset.formatChangePill")
                    }
                }
                .padding(.leading, 4)

                fileRow(
                    label: "New",
                    filename: preflight.proposed.filename,
                    sizeBytes: preflight.proposed.sizeBytes,
                    kind: preflight.proposed.kind,
                    isEmphasized: true
                )
                .accessibilityIdentifier("cubby.replaceAsset.proposedFile")
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            CubbyGeminiTheme.secondaryBackground,
            in: RoundedRectangle(cornerRadius: 14, style: .continuous)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .stroke(Color.secondary.opacity(0.16), lineWidth: 1)
        )
    }

    private func fileRow(
        label: String,
        filename: String,
        sizeBytes: Int64?,
        kind: MobileAssetKind,
        isEmphasized: Bool
    ) -> some View {
        HStack(alignment: .center, spacing: 10) {
            Text(label)
                .font(.caption.weight(.semibold))
                .foregroundStyle(isEmphasized ? CubbyGeminiTheme.accent : .secondary)
                .frame(width: 52, alignment: .leading)

            VStack(alignment: .leading, spacing: 2) {
                Text(filename)
                    .font(.subheadline.weight(isEmphasized ? .semibold : .regular))
                    .foregroundStyle(isEmphasized ? .primary : .secondary)
                    .lineLimit(2)

                let detailText = Self.fileMetaSummary(kind: kind, sizeBytes: sizeBytes)
                if !detailText.isEmpty {
                    Text(detailText)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
            Spacer(minLength: 0)
        }
    }

    private var identicalFileCallout: some View {
        HStack(alignment: .top, spacing: 10) {
            Image(systemName: "checkmark.circle.fill")
                .font(.body)
                .foregroundStyle(CubbyGeminiTheme.accent)
            VStack(alignment: .leading, spacing: 2) {
                Text("Already up to date")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.primary)
                Text("This file is identical to the Asset's current file, so no replacement is needed.")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            CubbyGeminiTheme.accent.opacity(0.10),
            in: RoundedRectangle(cornerRadius: 12, style: .continuous)
        )
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("cubby.replaceAsset.identicalNotice")
    }

    private var multiLessonWarningCallout: some View {
        let count = preflight.affectedLessons.count
        let heading = count > 1
            ? "Shared across \(count) Lessons"
            : "Also used in another Lesson"

        return VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                Image(systemName: "exclamationmark.triangle.fill")
                    .foregroundStyle(.orange)
                Text(heading)
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.primary)
            }

            Text("Replacing this file updates it everywhere this Asset is linked:")
                .font(.footnote)
                .foregroundStyle(.secondary)

            VStack(alignment: .leading, spacing: 4) {
                ForEach(preflight.affectedLessons) { lesson in
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        Text("•")
                            .foregroundStyle(.orange)
                        Text(lesson.title)
                            .font(.footnote.weight(.medium))
                            .foregroundStyle(.primary)
                        if lesson.linkedViaGroup && !lesson.linkedDirectly {
                            Text("(via Asset Group)")
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                        }
                    }
                }
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            Color.orange.opacity(0.12),
            in: RoundedRectangle(cornerRadius: 12, style: .continuous)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 12, style: .continuous)
                .stroke(Color.orange.opacity(0.35), lineWidth: 1)
        )
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("cubby.replaceAsset.multiLessonWarning")
    }

    private var quietMetadataSection: some View {
        VStack(alignment: .leading, spacing: 6) {
            if let groupTitle = preflight.groupTitle, !groupTitle.isEmpty {
                Label("In Asset Group: \(groupTitle)", systemImage: "square.stack")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
            if !preflight.activeTimetableWeekStarts.isEmpty {
                let weekCount = preflight.activeTimetableWeekStarts.count
                Label(
                    "Scheduled in \(weekCount) current/upcoming Timetable \(weekCount == 1 ? "Week" : "Weeks")",
                    systemImage: "calendar"
                )
                .font(.footnote)
                .foregroundStyle(.secondary)
            }
        }
        .padding(.horizontal, 4)
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("cubby.replaceAsset.metadataRow")
    }

    private var duplicateOtherAssetsNotice: some View {
        let titles = preflight.matchingOtherAssets.map(\.title).joined(separator: ", ")
        return HStack(alignment: .top, spacing: 10) {
            Image(systemName: "doc.on.doc")
                .font(.subheadline)
                .foregroundStyle(.secondary)
                .padding(.top, 1)
            VStack(alignment: .leading, spacing: 2) {
                Text("Matching file already in Vault")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(.primary)
                Text("This exact file is also used by \(titles). You can still replace this Asset.")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            CubbyGeminiTheme.secondaryBackground,
            in: RoundedRectangle(cornerRadius: 12, style: .continuous)
        )
        .accessibilityElement(children: .combine)
        .accessibilityIdentifier("cubby.replaceAsset.duplicateNotice")
    }

    private var prepResetCard: some View {
        VStack(alignment: .leading, spacing: 6) {
            Toggle(isOn: $resetPrepProgress) {
                Text("Clear Already Made & reset current/upcoming Prep Steps")
                    .font(.subheadline.weight(.medium))
            }
            .tint(CubbyGeminiTheme.accent)
            .accessibilityIdentifier("cubby.replaceAsset.resetPrepToggle")

            Text(prepResetFootnote)
                .font(.caption)
                .foregroundStyle(.secondary)
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            CubbyGeminiTheme.secondaryBackground,
            in: RoundedRectangle(cornerRadius: 12, style: .continuous)
        )
    }

    private var prepResetFootnote: String {
        var parts: [String] = []
        if preflight.alreadyMade {
            parts.append("clears Already Made")
        }
        if !preflight.completedPrepWeekStarts.isEmpty {
            let count = preflight.completedPrepWeekStarts.count
            parts.append("resets completed Prep Steps in \(count) active/upcoming \(count == 1 ? "week" : "weeks")")
        }
        let joined = parts.joined(separator: " and ")
        return "Recommended when replacing a file: \(joined). Past Timetable Weeks are never changed."
    }

    // MARK: - Actions & Formatting

    private func performReplace() {
        guard !isReplacing, !preflight.isIdenticalToCurrent else { return }
        isReplacing = true
        errorMessage = nil
        let shouldReset = preflight.hasPrepProgressToReset ? resetPrepProgress : false
        Task {
            defer { isReplacing = false }
            do {
                let result = try await onConfirm(shouldReset)
                CubbyGeminiTheme.triggerSuccessHaptic()
                onCompleted(result)
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }

    private static func fileMetaSummary(kind: MobileAssetKind, sizeBytes: Int64?) -> String {
        var parts = [kindLabel(kind)]
        if let sizeBytes, sizeBytes >= 0 {
            parts.append(ByteCountFormatter.string(fromByteCount: sizeBytes, countStyle: .file))
        }
        return parts.joined(separator: " · ")
    }

    static func kindLabel(_ kind: MobileAssetKind) -> String {
        switch kind {
        case .pdf: return "PDF"
        case .office: return "Office"
        case .image: return "Image"
        case .audio: return "Audio"
        case .text: return "Note"
        case .other: return "File"
        }
    }
}

/// Standalone modal sheet wrapping `ReplaceAssetFileConfirmContent` in a `NavigationStack`.
public struct ReplaceAssetFileConfirmSheet: View {
    @Environment(\.dismiss) private var dismiss
    let preflight: AssetReplacementPreflight
    let contextLessonId: String?
    let onConfirm: (_ resetPrepProgress: Bool) async throws -> ReplaceAssetFileResult
    let onCompleted: ((ReplaceAssetFileResult) -> Void)?

    public init(
        preflight: AssetReplacementPreflight,
        contextLessonId: String? = nil,
        onConfirm: @escaping (_ resetPrepProgress: Bool) async throws -> ReplaceAssetFileResult,
        onCompleted: ((ReplaceAssetFileResult) -> Void)? = nil
    ) {
        self.preflight = preflight
        self.contextLessonId = contextLessonId
        self.onConfirm = onConfirm
        self.onCompleted = onCompleted
    }

    public var body: some View {
        NavigationStack {
            ReplaceAssetFileConfirmContent(
                preflight: preflight,
                contextLessonId: contextLessonId,
                onConfirm: onConfirm,
                onCompleted: { result in
                    onCompleted?(result)
                    dismiss()
                }
            )
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") {
                        dismiss()
                    }
                    .accessibilityIdentifier("cubby.replaceAsset.cancel")
                }
            }
        }
        .tint(CubbyGeminiTheme.accent)
        .presentationDetents([.medium, .large])
        .accessibilityIdentifier("cubby.replaceAsset.confirmSheet")
    }
}

/// Shared sheet payload for presenting `ReplaceAssetFileConfirmSheet` directly from a
/// Temporary Preview card or Recent Materials row.
struct DirectReplaceSheetTarget: Identifiable {
    let id = UUID()
    let materialId: String
    let contextLessonId: String?
    let preflight: AssetReplacementPreflight
}

/// Subtle one-tap chip surfaced on Temporary Preview cards and Recent Materials rows when a
/// suggested existing file-backed Asset can be replaced directly.
struct SuggestedAssetReplaceChip: View {
    let assetTitle: String
    let isLoading: Bool
    let isDisabled: Bool
    let accessibilityIdentifier: String
    let action: () -> Void

    var body: some View {
        Button {
            CubbyGeminiTheme.triggerLightImpactHaptic()
            action()
        } label: {
            HStack(spacing: 8) {
                if isLoading {
                    ProgressView()
                        .controlSize(.mini)
                } else {
                    Image(systemName: "arrow.triangle.2.circlepath")
                        .font(.caption.weight(.semibold))
                }
                Text("Replace \"\(assetTitle)\"…")
                    .font(.caption.weight(.semibold))
                    .lineLimit(1)
                Spacer(minLength: 4)
                Image(systemName: "chevron.right")
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(.tertiary)
            }
            .foregroundStyle(CubbyGeminiTheme.accent)
            .padding(.horizontal, 12)
            .frame(maxWidth: .infinity, minHeight: 40, alignment: .leading)
            .background(
                CubbyGeminiTheme.accent.opacity(0.10),
                in: RoundedRectangle(cornerRadius: 10, style: .continuous)
            )
        }
        .buttonStyle(.plain)
        .disabled(isDisabled)
        .accessibilityIdentifier(accessibilityIdentifier)
    }
}
