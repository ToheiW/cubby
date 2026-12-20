import CubbyClient
import SwiftUI

struct CurrentSlotCard: View {
    let period: TeachingDay.Period
    let minute: Int
    let environment: CubbyAppEnvironment
    let open: (MobileTimetablePlacedItem) -> Void
    var onReflect: ((MobileTimetablePlacedItem) -> Void)? = nil

    private let cardSurface = CubbyTheme.accentDeepCard
    private let highlight = CubbyTheme.accentSoftHighlight

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Label("NOW", systemImage: "circle.fill")
                    .labelStyle(.titleAndIcon)
                    .accessibilityAddTraits(.isHeader)
                Text(period.slot.displayTime)
                Spacer()
                if let end = period.end {
                    Text("\(end - minute) min left")
                }
            }
            .font(.subheadline.weight(.semibold))
            .monospacedDigit()
            .foregroundStyle(highlight)
            if let end = period.end {
                ProgressView(value: Double(minute - period.start), total: Double(end - period.start))
                    .tint(highlight)
                    .accessibilityLabel("Slot progress")
            }
            if period.slot.items.isEmpty, let label = period.slot.effectiveLabel {
                Text(label).font(.title2.bold())
            }
            if let note = period.slot.freeformNote, !note.isEmpty {
                Text(note)
            }
            ForEach(period.slot.items, id: \.id) { item in
                if item.id != period.slot.items.first?.id {
                    Divider().overlay(.white.opacity(0.26))
                }
                VStack(alignment: .leading, spacing: 10) {
                    Button { open(item) } label: {
                        HStack(alignment: .top, spacing: 12) {
                            TimetableCoverThumbnail(
                                environment: environment,
                                path: item.coverThumbnailPath,
                                symbol: item.fallbackSymbolName,
                                size: CGSize(width: 54, height: 68),
                                onDarkSurface: true
                            )

                            VStack(alignment: .leading, spacing: 4) {
                                if item.id == period.slot.items.first?.id,
                                   let label = period.slot.effectiveLabel,
                                   !label.isEmpty
                                {
                                    Text(label)
                                        .font(.caption.weight(.semibold))
                                        .foregroundStyle(highlight)
                                }

                                Text(item.title)
                                    .font(.title3.bold())
                                    .multilineTextAlignment(.leading)
                                    .frame(maxWidth: .infinity, alignment: .leading)

                                if let preview = item.contentPreviewMarkdown {
                                    Text(timetableMarkdownSnippet(preview))
                                        .font(.subheadline)
                                        .foregroundStyle(.white.opacity(0.9))
                                        .lineLimit(3)
                                        .lineSpacing(2)
                                        .tint(highlight)
                                        .multilineTextAlignment(.leading)
                                }
                            }
                        }
                        .contentShape(Rectangle())
                    }
                    .accessibilityAddTraits(.isHeader)
                    .contextMenu {
                        if item.itemKind == .asset, let asset = item.asset, AssetSharePreparation.isShareable(asset) {
                            Button {
                                environment.shareAsset(asset)
                            } label: {
                                Label("Share", systemImage: "square.and.arrow.up")
                            }
                        } else if item.itemKind == .assetGroup,
                                  let group = item.assetGroup,
                                  group.assets.contains(where: AssetSharePreparation.isShareable)
                        {
                            Button {
                                environment.shareAssets(group.assets)
                            } label: {
                                Label("Share All (\(group.assets.count))", systemImage: "square.and.arrow.up")
                            }
                        }
                    }

                    TimetablePropsLine(labels: item.propLabels, onDarkSurface: true)

                    if item.isMissing || item.remainingPrepCount > 0 {
                        HStack(spacing: 10) {
                            if item.isMissing {
                                Label("File missing locally", systemImage: "exclamationmark.triangle.fill")
                                    .font(.caption.weight(.semibold))
                                    .foregroundStyle(.orange)
                            }
                            if item.remainingPrepCount > 0 {
                                Text("\(item.remainingPrepCount) prep left")
                                    .font(.caption.weight(.semibold))
                                    .padding(.horizontal, 8)
                                    .padding(.vertical, 3)
                                    .background(Color.orange.opacity(0.24), in: Capsule())
                                    .foregroundStyle(.white)
                            }
                        }
                    }

                    TimetableAssetRail(
                        item: item,
                        environment: environment,
                        onDarkSurface: true,
                        showsNotesButton: item.itemKind == .lesson,
                        openNotes: { open(item) }
                    )

                    if item.itemKind == .lesson, let onReflect {
                        Button {
                            CubbyTheme.triggerLightImpactHaptic()
                            onReflect(item)
                        } label: {
                            Label("Reflect", systemImage: "square.and.pencil")
                                .font(.caption.weight(.medium))
                                .foregroundStyle(highlight)
                                .padding(.horizontal, 10)
                                .frame(minHeight: 32)
                                .background(Color.white.opacity(0.14), in: Capsule())
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Reflect on \(item.title)")
                        .accessibilityIdentifier("cubby.timetable.reflect.\(item.targetId)")
                    }
                }
            }
        }
        .buttonStyle(.plain)
        .foregroundStyle(.white)
        .padding(16)
        .background(cardSurface, in: RoundedRectangle(cornerRadius: 21, style: .continuous))
    }
}
