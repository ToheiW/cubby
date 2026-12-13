import SwiftUI

/// Foundation keeps inline formatting on the text, but SwiftUI needs separate
/// views for block layout. Components run from the leaf out to its containers.
struct GeminiMarkdownBlock {
    enum Kind: Equatable {
        case paragraph, heading(Int), code, divider, table
    }

    var kind: Kind = .paragraph
    var text = AttributedString()
    var marker: String?
    var depth = 0
    var quoted = false
    var rows: [[AttributedString]] = []

    static func parse(_ source: String) -> [Self] {
        guard let document = try? AttributedString(markdown: source), !document.characters.isEmpty else {
            return [Self(text: AttributedString(source))]
        }

        var blocks: [Self] = []
        var seenItems = Set<Int>()
        var tableID: Int?
        var rowID: Int?
        for (intent, range) in document.runs[\.presentationIntent] {
            var block = Self(text: AttributedString(document[range]))
            block.text.presentationIntent = nil
            // Keep the line breaks Gemini uses between short instructions.
            for run in block.text.runs.reversed() where run.inlinePresentationIntent?.contains(.softBreak) == true {
                block.text.replaceSubrange(run.range, with: AttributedString("\n"))
            }

            var ordinal: Int?
            var column = 0
            var row = 0
            for component in intent?.components ?? [] {
                switch component.kind {
                case .header(let level): block.kind = .heading(level)
                case .codeBlock: block.kind = .code
                case .thematicBreak: block.kind = .divider
                case .blockQuote: block.quoted = true
                case .listItem(let number):
                    if seenItems.insert(component.identity).inserted && block.depth == 0 {
                        ordinal = number
                    }
                    block.depth += 1
                case .orderedList, .unorderedList:
                    if let ordinal, block.depth == 1 {
                        block.marker = component.kind == .orderedList ? "\(ordinal)." : "•"
                    }
                case .tableCell(let index): column = index
                case .tableRow, .tableHeaderRow: row = component.identity
                case .table(let columns):
                    block.kind = .table
                    // Empty cells have no text run. Fill by column index.
                    if tableID != component.identity {
                        tableID = component.identity
                        rowID = nil
                        blocks.append(Self(kind: .table))
                    }
                    let index = blocks.count - 1
                    if rowID != row {
                        rowID = row
                        blocks[index].rows.append(Array(repeating: AttributedString(), count: columns.count))
                    }
                    let last = blocks[index].rows.count - 1
                    blocks[index].rows[last][column] = block.text
                default: break
                }
            }
            if block.kind != .table { blocks.append(block) }
        }
        return blocks
    }
}

package struct GeminiMarkdownView: View, Equatable {
    let source: String

    package init(source: String) {
        self.source = source
    }

    package var body: some View {
        let blocks = GeminiMarkdownBlock.parse(source)
        VStack(alignment: .leading, spacing: 8) {
            ForEach(blocks.indices, id: \.self) { index in
                let block = blocks[index]
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    if block.depth > 0 {
                        Text(block.marker ?? "")
                            .frame(minWidth: 20, alignment: .trailing)
                    }
                    content(block)
                }
                .padding(.leading, CGFloat(max(0, block.depth - 1)) * 18)
                .padding(.leading, block.quoted ? 12 : 0)
                .overlay(alignment: .leading) {
                    if block.quoted { Capsule().fill(.secondary).frame(width: 3) }
                }
            }
        }
    }

    @ViewBuilder
    private func content(_ block: GeminiMarkdownBlock) -> some View {
        switch block.kind {
        case .paragraph:
            Text(block.text)
        case .heading(let level):
            Text(block.text)
                .font(level == 1 ? .title2 : level == 2 ? .title3 : .headline)
                .bold()
                .accessibilityAddTraits(.isHeader)
        case .divider:
            Divider()
        case .code:
            ScrollView(.horizontal) {
                Text(block.text).font(.system(.callout, design: .monospaced)).padding(10)
            }
            .background(.quaternary, in: RoundedRectangle(cornerRadius: 8))
        case .table:
            ScrollView(.horizontal) {
                Grid(alignment: .topLeading, horizontalSpacing: 16, verticalSpacing: 8) {
                    ForEach(block.rows.indices, id: \.self) { row in
                        GridRow {
                            ForEach(block.rows[row].indices, id: \.self) { column in
                                Text(block.rows[row][column])
                                    .fontWeight(row == 0 ? .semibold : .regular)
                                    .frame(maxWidth: 220, alignment: .leading)
                            }
                        }
                        if row == 0 { Divider().gridCellUnsizedAxes(.horizontal) }
                    }
                }
                .font(.callout)
                .padding(10)
            }
            .background(.quaternary, in: RoundedRectangle(cornerRadius: 8))
        }
    }
}
