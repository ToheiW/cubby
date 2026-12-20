import CubbyClient
import SwiftUI

// MARK: - Placed Item Presentation Helpers

extension MobileTimetablePlacedItem {
    /// Best on-device file path for a visual cover thumbnail on Timetable cards.
    /// Prefers an explicit cover path, then falls back to the first previewable Asset.
    var coverThumbnailPath: String? {
        switch itemKind {
        case .lesson:
            if let cover = lesson?.coverLocalFilePath, !cover.isEmpty {
                return cover
            }
            return lessonPreviewAssets.compactMap(\.thumbnailPath).first
        case .assetGroup:
            if let cover = assetGroup?.coverLocalFilePath, !cover.isEmpty {
                return cover
            }
            return assetGroup?.assets.compactMap(\.thumbnailPath).first
        case .asset:
            if let path = asset?.thumbnailPath {
                return path
            }
            guard !isMissing, assetKind != .audio, let localFilePath, !localFilePath.isEmpty else {
                return nil
            }
            return localFilePath
        }
    }

    /// Trimmed Lesson aims or Asset/Asset Group notes shown as a card content snippet.
    var contentPreviewMarkdown: String? {
        let raw: String?
        switch itemKind {
        case .lesson:
            raw = lesson?.aimsMarkdown
        case .assetGroup:
            raw = assetGroup?.notesMarkdown
        case .asset:
            raw = asset?.notesMarkdown
        }
        let trimmed = raw?.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed?.isEmpty == false ? trimmed : nil
    }

    /// Playable audio Assets surfaced as 1-tap Play/Pause pills.
    var railAudioAssets: [MobileAssetSummary] {
        switch itemKind {
        case .lesson:
            return lessonAudioAssets
        case .assetGroup:
            return assetGroup?.assets.filter { $0.kind == .audio } ?? []
        case .asset:
            if let asset, asset.kind == .audio {
                return [asset]
            }
            return []
        }
    }

    /// Non-audio Assets surfaced as 1-tap visual thumbnail tiles on Lesson & Asset Group cards.
    var railVisualAssets: [MobileAssetSummary] {
        switch itemKind {
        case .lesson:
            return lessonPreviewAssets
        case .assetGroup:
            return assetGroup?.assets.filter { $0.kind != .audio } ?? []
        case .asset:
            return []
        }
    }

    var fallbackSymbolName: String {
        switch itemKind {
        case .lesson:
            "book.closed.fill"
        case .asset:
            CubbyTheme.symbolName(for: assetKind ?? .other)
        case .assetGroup:
            "square.stack.3d.up.fill"
        }
    }
}

// MARK: - Cover Thumbnail

struct TimetableCoverThumbnail: View {
    let environment: CubbyAppEnvironment
    let path: String?
    let symbol: String
    let size: CGSize
    var accent: Color = CubbyTheme.accent
    var onDarkSurface: Bool = false
    var dimmed: Bool = false

    private var cornerRadius: CGFloat {
        size.width >= 48 ? 10 : 7
    }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: cornerRadius, style: .continuous)
        Group {
            if let path {
                FileThumbnail(
                    environment: environment,
                    path: path,
                    symbol: symbol,
                    size: size
                )
                .clipShape(shape)
                .overlay(
                    shape.strokeBorder(
                        onDarkSurface ? Color.white.opacity(0.42) : CubbyTheme.separator.opacity(0.65),
                        lineWidth: onDarkSurface ? 1 : 0.75
                    )
                )
            } else {
                ZStack {
                    shape.fill(onDarkSurface ? Color.white.opacity(0.14) : accent.opacity(0.12))
                    Image(systemName: symbol)
                        .font(size.width >= 48 ? .title3.weight(.semibold) : .subheadline.weight(.semibold))
                        .foregroundStyle(onDarkSurface ? CubbyTheme.accentSoftHighlight : accent)
                }
                .frame(width: size.width, height: size.height)
                .overlay(
                    shape.strokeBorder(
                        onDarkSurface ? Color.white.opacity(0.22) : accent.opacity(0.18),
                        lineWidth: 0.75
                    )
                )
            }
        }
        .opacity(dimmed ? 0.55 : 1)
        .accessibilityHidden(true)
    }
}

// MARK: - Inline Props Line

struct TimetablePropsLine: View {
    let labels: [String]
    var onDarkSurface: Bool = false

    var body: some View {
        if !labels.isEmpty {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Image(systemName: "shippingbox")
                    .font(.caption.weight(.semibold))
                    .accessibilityHidden(true)
                Text(labels.joined(separator: " · "))
                    .font(.caption)
                    .lineLimit(2)
            }
            .foregroundStyle(onDarkSurface ? CubbyTheme.accentSoftHighlight : .secondary)
            .accessibilityElement(children: .combine)
            .accessibilityLabel("Props: \(labels.joined(separator: ", "))")
        }
    }
}

// MARK: - Visual Asset Thumbnail Rail + Audio Pills

struct TimetableAssetRail: View {
    let item: MobileTimetablePlacedItem
    let environment: CubbyAppEnvironment
    var accent: Color = CubbyTheme.accent
    var accentEmphasis: Color = CubbyTheme.accentEmphasis
    var onDarkSurface: Bool = false
    var showsNotesButton: Bool = false
    var openNotes: (() -> Void)? = nil

    private var hasContent: Bool {
        showsNotesButton || !item.railAudioAssets.isEmpty || !item.railVisualAssets.isEmpty
    }

    var body: some View {
        if hasContent {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    if showsNotesButton, let openNotes {
                        Button(action: openNotes) {
                            Label("Notes", systemImage: "book.fill")
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(CubbyTheme.accentDeepCard)
                                .padding(.horizontal, 14)
                                .frame(minHeight: 54)
                                .background(
                                    Color.white,
                                    in: RoundedRectangle(cornerRadius: 12, style: .continuous)
                                )
                        }
                        .buttonStyle(.plain)
                    }

                    ForEach(item.railAudioAssets, id: \.id) { audioAsset in
                        audioTile(audioAsset)
                    }

                    ForEach(item.railVisualAssets, id: \.id) { asset in
                        visualAssetTile(asset)
                    }
                }
            }
        }
    }

    private func audioTile(_ audioAsset: MobileAssetSummary) -> some View {
        let isPlaying = environment.audioPlayerStore.isPlaying(assetId: audioAsset.id)
        let background: Color = if onDarkSurface {
            isPlaying ? Color.white : Color.white.opacity(0.16)
        } else {
            isPlaying ? accent : accent.opacity(0.13)
        }
        let foreground: Color = if onDarkSurface {
            isPlaying ? CubbyTheme.accentDeepCard : Color.white
        } else {
            isPlaying ? Color.white : accentEmphasis
        }
        let iconCircleFill: Color = if onDarkSurface {
            isPlaying ? CubbyTheme.accentDeepCard.opacity(0.12) : Color.white.opacity(0.18)
        } else {
            isPlaying ? Color.white.opacity(0.22) : accent.opacity(0.16)
        }

        return Button {
            CubbyTheme.triggerLightImpactHaptic()
            environment.openAssetQuickAction(audioAsset)
        } label: {
            HStack(spacing: 8) {
                Image(systemName: isPlaying ? "pause.fill" : "play.fill")
                    .font(.caption.weight(.bold))
                    .frame(width: 28, height: 28)
                    .background(iconCircleFill, in: Circle())
                    .accessibilityHidden(true)

                VStack(alignment: .leading, spacing: 1) {
                    Text(audioAsset.title)
                        .font(.caption.weight(.semibold))
                        .lineLimit(1)
                    Text(isPlaying ? "Playing" : "Audio")
                        .font(.caption2)
                        .opacity(0.82)
                        .lineLimit(1)
                }
                .frame(maxWidth: 124, alignment: .leading)
            }
            .foregroundStyle(foreground)
            .padding(.horizontal, 10)
            .frame(minHeight: 54)
            .background(background, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        }
        .buttonStyle(.plain)
        .accessibilityLabel(isPlaying ? "Pause \(audioAsset.title)" : "Play \(audioAsset.title)")
        .contextMenu {
            if AssetSharePreparation.isShareable(audioAsset) {
                Button {
                    environment.shareAsset(audioAsset)
                } label: {
                    Label("Share", systemImage: "square.and.arrow.up")
                }
            }
        }
    }

    private func visualAssetTile(_ asset: MobileAssetSummary) -> some View {
        let tileBackground = onDarkSurface
            ? Color.white.opacity(0.13)
            : CubbyTheme.tertiaryGroupedBackground
        let titleColor: Color = onDarkSurface ? .white : .primary
        let subtitleColor: Color = onDarkSurface ? Color.white.opacity(0.76) : .secondary

        return Button {
            CubbyTheme.triggerLightImpactHaptic()
            environment.openAssetQuickAction(asset)
        } label: {
            HStack(spacing: 8) {
                TimetableCoverThumbnail(
                    environment: environment,
                    path: asset.thumbnailPath,
                    symbol: CubbyTheme.symbolName(for: asset.kind),
                    size: CGSize(width: 34, height: 44),
                    accent: accent,
                    onDarkSurface: onDarkSurface
                )

                VStack(alignment: .leading, spacing: 1) {
                    Text(asset.title)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(titleColor)
                        .lineLimit(1)
                    Text(asset.isMissing ? "Missing" : CubbyTheme.kindLabel(for: asset.kind))
                        .font(.caption2)
                        .foregroundStyle(asset.isMissing ? Color.orange : subtitleColor)
                        .lineLimit(1)
                }
                .frame(maxWidth: 120, alignment: .leading)
            }
            .padding(.leading, 6)
            .padding(.trailing, 10)
            .frame(minHeight: 54)
            .background(tileBackground, in: RoundedRectangle(cornerRadius: 12, style: .continuous))
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Open \(asset.title), \(CubbyTheme.kindLabel(for: asset.kind))")
        .contextMenu {
            if AssetSharePreparation.isShareable(asset) {
                Button {
                    environment.shareAsset(asset)
                } label: {
                    Label("Share", systemImage: "square.and.arrow.up")
                }
            }
        }
    }
}

// MARK: - Markdown Snippet Helper

/// Parses full CommonMark (headings, bullets, numbered lists, bold, italic, code, links)
/// into a compact multi-line `AttributedString` suitable for `.lineLimit(...)` card previews.
func timetableMarkdownSnippet(_ markdown: String) -> AttributedString {
    guard let document = try? AttributedString(markdown: markdown), !document.characters.isEmpty else {
        return AttributedString(markdown)
    }

    var result = AttributedString()
    var seenListItems = Set<Int>()

    for (intent, range) in document.runs[\.presentationIntent] {
        var isDivider = false
        var isHeading = false
        var listOrdinal: Int?
        var listMarker: String?
        var listDepth = 0

        for component in intent?.components ?? [] {
            switch component.kind {
            case .thematicBreak:
                isDivider = true
            case .header:
                isHeading = true
            case .listItem(let ordinal):
                if seenListItems.insert(component.identity).inserted, listDepth == 0 {
                    listOrdinal = ordinal
                }
                listDepth += 1
            case .orderedList:
                if let listOrdinal, listDepth == 1 {
                    listMarker = "\(listOrdinal). "
                }
            case .unorderedList:
                if listOrdinal != nil, listDepth == 1 {
                    listMarker = "• "
                }
            default:
                break
            }
        }

        if isDivider { continue }

        var block = AttributedString(document[range])
        block.presentationIntent = nil
        for run in block.runs.reversed() where run.inlinePresentationIntent?.contains(.softBreak) == true {
            block.replaceSubrange(run.range, with: AttributedString("\n"))
        }

        if String(block.characters).trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            continue
        }

        if isHeading {
            for run in block.runs {
                var inline = run.inlinePresentationIntent ?? []
                inline.insert(.stronglyEmphasized)
                block[run.range].inlinePresentationIntent = inline
            }
        }

        if !result.characters.isEmpty {
            result.append(AttributedString("\n"))
        }
        if let listMarker {
            result.append(AttributedString(listMarker))
        }
        result.append(block)
    }

    return result.characters.isEmpty ? AttributedString(markdown) : result
}
