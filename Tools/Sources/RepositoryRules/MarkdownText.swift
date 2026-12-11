package import Markdown

/// One source line of a prose block with the text a reader sees on it.
package struct ProseLine: Equatable, Sendable {
    /// The line number in the source, counted from 1.
    package var number: Int

    /// The visible text on the line.
    ///
    /// Code spans read as the word "code", and link destinations, images and inline HTML are left
    /// out.
    package var text: String
}

/// A piece of text that a reader sees as one unit, such as a paragraph, a heading or a table cell.
package struct ProseBlock: Sendable {
    /// What the block is in the document, which decides the rules that apply to it.
    package enum Role: Sendable {
        /// A paragraph, on its own or inside a list item.
        case paragraph

        /// A heading of any level.
        case heading

        /// One cell of a table.
        case tableCell
    }

    package var role: Role

    /// The visible text, one entry for each source line the block spans.
    package var lines: [ProseLine]

    /// Whether the block opens with bold text that ends in a colon or a full stop, as a label does.
    package var opensWithBoldLabel = false

    /// Whether the block opens with bold text, whatever follows it.
    package var opensWithBold = false

    /// Whether the block is the first paragraph of a list item.
    package var opensListItem = false

    /// The first line of the list item that holds this block's list, when the list is nested.
    ///
    /// A DocC parameter entry is a nested item under `- Parameters:`, which this identifies.
    package var outerListItemText: String?

    /// Whether the block is the last block of the document, where Git looks for trailers.
    package var endsDocument = false
}

/// Reads Markdown into the prose a reader sees, using the same parser for every check.
package enum MarkdownText {
    /// Parses Markdown without smart punctuation, so the checks see the characters the author typed.
    ///
    /// - Parameters:
    ///   - text: The Markdown source, with any line endings.
    ///   - allowsFrontMatter: Whether a YAML block between two `---` lines at the start is front
    ///     matter. Its lines stay in place as blank lines so that line numbers still match.
    /// - Returns: The parsed document.
    package static func document(parsing text: String, allowsFrontMatter: Bool = false) -> Document
    {
        var lines = text.lines
        if allowsFrontMatter, lines.first == "---",
            let end = lines.indices.dropFirst().first(where: { lines[$0] == "---" })
        {
            for index in 0...end {
                lines[index] = ""
            }
        }
        return Document(parsing: lines.joined(separator: "\n"), options: [.disableSmartOpts])
    }

    /// Returns the paragraphs, headings and table cells of a document in reading order.
    ///
    /// Code blocks, HTML blocks and block quotes are left out. A block quote holds someone else's
    /// words, so the prose rules do not apply to it.
    package static func proseBlocks(in document: Document) -> [ProseBlock] {
        var walker = Walker()
        let children = Array(document.children)
        for (index, child) in children.enumerated() {
            walker.visit(child, context: Walker.Context(endsDocument: index == children.count - 1))
        }
        return walker.blocks
    }

    /// Returns the words a reader sees in a document's prose, code spans included, not counting code
    /// blocks, pictures, table markup, link destinations and HTML.
    package static func wordCount(of markup: any Markup) -> Int {
        switch markup {
        case is CodeBlock, is HTMLBlock, is Image, is InlineHTML:
            return 0
        case let text as Text:
            return words(in: text.string)
        case let code as InlineCode:
            return words(in: code.code)
        default:
            return markup.children.reduce(0) { $0 + wordCount(of: $1) }
        }
    }

    /// Returns the visible text of an inline container, one entry for each source line.
    package static func visibleLines(of markup: any Markup) -> [ProseLine] {
        var collector = LineCollector(fallbackLine: markup.range?.lowerBound.line ?? 1)
        collector.collect(markup)
        return collector.lines
    }

    private static func words(in text: String) -> Int {
        text.split(whereSeparator: \.isWhitespace)
            .filter { word in word.contains { $0.isLetter || $0.isNumber } }
            .count
    }
}

private struct Walker {
    struct Context {
        var endsDocument = false
        var opensListItem = false
        var outerListItemText: String?
    }

    var blocks: [ProseBlock] = []

    mutating func visit(_ markup: any Markup, context: Context) {
        switch markup {
        case is BlockQuote, is CodeBlock, is HTMLBlock, is ThematicBreak:
            return
        case let paragraph as Paragraph:
            var block = ProseBlock(
                role: .paragraph,
                lines: MarkdownText.visibleLines(of: paragraph)
            )
            block.opensWithBoldLabel = opensWithBoldLabel(paragraph)
            block.opensWithBold = paragraph.child(at: 0) is Strong
            block.opensListItem = context.opensListItem
            block.outerListItemText = context.outerListItemText
            block.endsDocument = context.endsDocument
            append(block)
        case let heading as Heading:
            append(ProseBlock(role: .heading, lines: MarkdownText.visibleLines(of: heading)))
        case let cell as Table.Cell:
            append(ProseBlock(role: .tableCell, lines: MarkdownText.visibleLines(of: cell)))
        case let item as ListItem:
            let opening = (item.child(at: 0) as? Paragraph)
                .flatMap { MarkdownText.visibleLines(of: $0).first?.text }
            for (index, child) in item.children.enumerated() {
                var inner = Context(outerListItemText: opening)
                if index == 0, child is Paragraph {
                    inner = Context(
                        opensListItem: true,
                        outerListItemText: context.outerListItemText
                    )
                }
                visit(child, context: inner)
            }
        default:
            for child in markup.children {
                visit(child, context: Context(outerListItemText: context.outerListItemText))
            }
        }
    }

    private mutating func append(_ block: ProseBlock) {
        if !block.lines.isEmpty {
            blocks.append(block)
        }
    }

    private func opensWithBoldLabel(_ paragraph: Paragraph) -> Bool {
        guard let strong = paragraph.child(at: 0) as? Strong else {
            return false
        }
        let label = strong.plainText.trimmingTrailingSpaces()
        if label.hasSuffix(":") || label.hasSuffix(".") {
            return true
        }
        guard let next = paragraph.child(at: 1) as? Text else {
            return false
        }
        return next.string.hasPrefix(":") || next.string.hasPrefix(".")
    }
}

private struct LineCollector {
    var lines: [ProseLine] = []
    let fallbackLine: Int

    mutating func collect(_ markup: any Markup) {
        switch markup {
        case let text as Text:
            append(text.string, at: text.range?.lowerBound.line)
        case is InlineCode, is SymbolLink:
            append("code", at: markup.range?.lowerBound.line)
        case is Image, is InlineHTML, is SoftBreak, is LineBreak:
            return
        default:
            for child in markup.children {
                collect(child)
            }
        }
    }

    private mutating func append(_ text: String, at line: Int?) {
        let number = line ?? lines.last?.number ?? fallbackLine
        if let last = lines.indices.last, lines[last].number >= number {
            lines[last].text += text
        } else {
            lines.append(ProseLine(number: number, text: text))
        }
    }
}

extension String {
    func trimmingTrailingSpaces() -> String {
        var text = self
        while text.last?.isWhitespace == true {
            text.removeLast()
        }
        return text
    }
}
