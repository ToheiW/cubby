import CubbyClient
import SwiftUI

struct CurrentSlotCard: View {
    let period: TeachingDay.Period
    let minute: Int
    let environment: CubbyAppEnvironment
    let open: (MobileTimetablePlacedItem) -> Void

    private let evergreen = Color(red: 0.027, green: 0.34, blue: 0.26)
    private let mint = Color(red: 0.69, green: 0.97, blue: 0.85)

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
            .foregroundStyle(mint)
            if let end = period.end {
                ProgressView(value: Double(minute - period.start), total: Double(end - period.start))
                    .tint(mint)
                    .accessibilityLabel("Slot progress")
            }
            if period.slot.items.isEmpty, let label = period.slot.effectiveLabel {
                Text(label).font(.title2.bold())
            }
            if let note = period.slot.freeformNote, !note.isEmpty {
                Text(note)
            }
            ForEach(period.slot.items, id: \.id) { item in
                if item.id != period.slot.items.first?.id { Divider().overlay(.white.opacity(0.3)) }
                Button { open(item) } label: {
                    Text(item.title)
                        .font(.title2.bold())
                        .multilineTextAlignment(.leading)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .accessibilityAddTraits(.isHeader)
                if let aims = item.lesson?.aimsMarkdown, !aims.isEmpty {
                    Text((try? AttributedString(markdown: aims)) ?? AttributedString(aims))
                        .lineLimit(3)
                        .lineSpacing(2)
                        .tint(mint)
                }
                if item.isMissing { Text("File missing locally").font(.subheadline) }
                if item.remainingPrepCount > 0 {
                    Text("\(item.remainingPrepCount) prep left").font(.subheadline.bold())
                }
                shortcuts(item)
            }
        }
        .buttonStyle(.plain)
        .foregroundStyle(.white)
        .padding(18)
        .background(evergreen, in: RoundedRectangle(cornerRadius: 21))
    }

    private func shortcuts(_ item: MobileTimetablePlacedItem) -> some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                if item.itemKind == .lesson {
                    Button { open(item) } label: {
                        Label("Notes", systemImage: "book.fill")
                            .foregroundStyle(evergreen)
                            .padding(.horizontal, 14)
                            .frame(minHeight: 44)
                            .background(.white, in: Capsule())
                    }
                }
                ForEach(resources(item), id: \.id) { asset in
                    let playing = environment.audioPlayerStore.isPlaying(assetId: asset.id)
                    let symbol = asset.kind == .audio
                        ? (playing ? "pause.fill" : "play.fill") : CubbyTheme.symbolName(for: asset.kind)
                    Button { environment.openAssetQuickAction(asset) } label: {
                        Label(asset.title, systemImage: symbol)
                            .lineLimit(1)
                            .frame(maxWidth: 200)
                            .padding(.horizontal, 14)
                            .frame(minHeight: 44)
                            .background(.white.opacity(0.15), in: Capsule())
                    }
                }
            }
            .font(.subheadline.weight(.semibold))
        }
    }

    private func resources(_ item: MobileTimetablePlacedItem) -> [MobileAssetSummary] {
        switch item.itemKind {
        case .lesson: item.lessonAudioAssets + item.lessonPreviewAssets
        case .assetGroup: item.assetGroup?.assets ?? []
        case .asset: item.asset.map { [$0] } ?? []
        }
    }
}
