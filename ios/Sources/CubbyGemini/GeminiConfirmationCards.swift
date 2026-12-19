import CubbyClient
import SwiftUI

// MARK: - Native Print Confirmation Card (`submit_print_batch`)

struct GeminiPrintConfirmationCard: View {
    let pending: PendingToolCall
    let onCancel: () -> Void
    let onConfirm: () -> Void

    private var preview: GeminiPrintConfirmationPreview {
        pending.printPreview ?? GeminiPrintConfirmationPreview()
    }

    private var hasWarnings: Bool {
        !preview.warnings.isEmpty
    }

    private var primaryButtonTitle: String {
        if let totalSheets = preview.totalSheets, totalSheets > 0 {
            return "Print \(totalSheets) \(totalSheets == 1 ? "Sheet" : "Sheets")"
        }
        return "Print Now"
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                Image(systemName: hasWarnings ? "exclamationmark.triangle.fill" : "printer.fill")
                    .foregroundStyle(hasWarnings ? Color.orange : CubbyGeminiTheme.accent)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text(pending.actionTitle)
                        .font(.headline)
                        .foregroundStyle(.primary)
                    if let printerName = preview.printerName, !printerName.isEmpty {
                        Text(printerName)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                }
                Spacer()
                if let totalSheets = preview.totalSheets, totalSheets > 0 {
                    Text("\(totalSheets) sheets")
                        .font(.caption.weight(.semibold))
                        .monospacedDigit()
                        .foregroundStyle(.secondary)
                }
            }

            if !preview.items.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    ForEach(preview.items) { item in
                        VStack(alignment: .leading, spacing: 2) {
                            Text(item.title)
                                .font(.subheadline.weight(.medium))
                                .foregroundStyle(.primary)
                            if !item.recipe.isEmpty {
                                Text(item.recipe)
                                    .font(.caption)
                                    .monospacedDigit()
                                    .foregroundStyle(.secondary)
                            }
                        }
                    }
                }
            } else if !pending.affectedItems.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(pending.affectedItems, id: \.self) { item in
                        Label(item, systemImage: "doc.richtext")
                            .font(.subheadline)
                            .foregroundStyle(.primary)
                    }
                }
            }

            if !preview.warnings.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(preview.warnings, id: \.self) { warning in
                        Label(warning, systemImage: "exclamationmark.triangle.fill")
                            .font(.footnote)
                            .foregroundStyle(.orange)
                    }
                }
                .padding(10)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(Color.orange.opacity(0.12), in: RoundedRectangle(cornerRadius: 10, style: .continuous))
            }

            HStack(spacing: 10) {
                Button("Cancel", role: .cancel, action: onCancel)
                    .buttonStyle(.bordered)
                    .frame(maxWidth: .infinity, minHeight: 44)

                Button(action: onConfirm) {
                    Text(primaryButtonTitle)
                        .font(.subheadline.weight(.semibold))
                        .monospacedDigit()
                        .foregroundStyle(CubbyGeminiTheme.bubbleForeground)
                        .frame(maxWidth: .infinity, minHeight: 44)
                        .background(
                            CubbyGeminiTheme.bubbleBackground,
                            in: RoundedRectangle(cornerRadius: 12, style: .continuous)
                        )
                }
                .buttonStyle(.plain)
            }
        }
        .padding(16)
        .background(
            CubbyGeminiTheme.secondaryBackground,
            in: RoundedRectangle(cornerRadius: 16, style: .continuous)
        )
        .accessibilityIdentifier("cubby.gemini.printConfirmationCard")
    }
}

// MARK: - Native Destructive-Tool Confirmation Card

struct DestructiveConfirmationCard: View {
    let pending: PendingToolCall
    let onCancel: () -> Void
    let onConfirm: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                Image(systemName: "exclamationmark.triangle.fill")
                    .foregroundStyle(.orange)
                    .accessibilityHidden(true)
                Text(pending.actionTitle)
                    .font(.headline)
                    .foregroundStyle(.primary)
            }

            VStack(alignment: .leading, spacing: 4) {
                ForEach(pending.affectedItems, id: \.self) { item in
                    Label(item, systemImage: "doc")
                        .font(.subheadline)
                        .foregroundStyle(.primary)
                }
            }

            if let detail = pending.warningDetail {
                Text(detail)
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }

            HStack(spacing: 10) {
                Button("Cancel", role: .cancel, action: onCancel)
                    .buttonStyle(.bordered)
                    .frame(maxWidth: .infinity, minHeight: 44)

                Button("Confirm", role: .destructive, action: onConfirm)
                    .buttonStyle(.borderedProminent)
                    .tint(.red)
                    .frame(maxWidth: .infinity, minHeight: 44)
            }
        }
        .padding(16)
        .background(
            CubbyGeminiTheme.secondaryBackground,
            in: RoundedRectangle(cornerRadius: 16, style: .continuous)
        )
    }
}
