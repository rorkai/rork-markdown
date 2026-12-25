import RorkMarkdown

/// An inline element of a test document.
enum TestInline {
    case text(String)
    case emphasis([TestInline])
    case strong([TestInline])
    case strikethrough([TestInline])
    case code(String)
    case link(String, [TestInline])

    /// An image with its address and its alternative text.
    case image(String, String)

    /// A hard line break, which the source writes as a backslash before the line ending.
    case lineBreak

    /// A line separator, which the source writes as the character reference `&#x2028;`.
    ///
    /// It breaks the line as a hard line break does, but a height estimate does not count it as
    /// the start of a line. Tests use it for units that lay out taller than their estimates.
    case lineSeparator
}

/// A block of a test document.
indirect enum TestBlock {
    case paragraph([TestInline])
    case heading(Int, [TestInline])
    case quote([TestBlock])
    case list(TestList)
    case code(info: String, lines: [String])
    case html(lines: [String])

    /// A table whose first row is its header.
    case table([[[TestInline]]])
    case thematicBreak
}

/// A list of a test document.
///
/// Each item holds blocks, and a task item holds its state.
struct TestList {
    var isOrdered = false
    var isLoose = false
    var start = 1
    var items: [(task: Bool?, blocks: [TestBlock])]
}

/// Markdown source with the blocks that the core parser reads in it.
///
/// Tests write a document as a tree of blocks. The document writes that tree as Markdown and hands
/// the text to the parser, so a test lays out only what a reply can hold.
struct TestDocument: Sendable {
    let source: [UInt16]
    let blocks: [PatchBlock]

    /// Creates a document from a tree of blocks.
    ///
    /// - Precondition: The parser reads the text of the tree back as it is, apart from spaces at the
    ///   end of a paragraph. Text that Markdown takes for syntax, such as `*a*`, does not come back.
    init(_ blocks: [TestBlock]) {
        var writer = MarkdownWriter()
        writer.write(blocks, isTight: false)
        self.init(markdown: writer.markdown)
        let shown = self.blocks.map { shownText(of: $0) }
        let expected = blocks.map(\.shownText)
        precondition(
            shown.elementsEqual(expected) { $0.unicodeScalars.elementsEqual($1.unicodeScalars) },
            "The parser reads \(shown) in \(writer.markdown.debugDescription)."
        )
    }

    /// Creates a document from Markdown source.
    ///
    /// - Parameters:
    ///   - markdown: The source.
    ///   - mathDelimiters: The TeX delimiters that the parser reads as math.
    ///   - isComplete: Whether the reply ends after the source.
    init(
        markdown: String,
        mathDelimiters: MarkdownMathDelimiters = [],
        isComplete: Bool = true
    ) {
        let stream = StreamedDocument(
            markdown,
            mathDelimiters: mathDelimiters,
            endsReply: isComplete
        )
        _ = stream.reveal(upTo: .max)
        source = stream.source
        blocks = stream.blocks
    }

    /// Returns a document with one paragraph of plain text.
    static func paragraph(_ text: String) -> TestDocument {
        TestDocument([.paragraph([.text(text)])])
    }

    /// Returns what an update of a reply from an earlier document to this one changes.
    func changes(since earlier: TestDocument) -> PatchChanges {
        var changes = PatchChanges()
        for (index, block) in blocks.enumerated() {
            guard index < earlier.blocks.count, earlier.blocks[index].id == block.id else {
                changes.changedBlocks[block.id] = 0
                continue
            }
            let old = earlier.blocks[index].records
            let new = block.records
            let firstChange = zip(old, new).enumerated().first { _, records in
                !Self.isSame(records.0, in: earlier.source, as: records.1, in: source)
            }
            if let firstChange {
                changes.changedBlocks[block.id] = firstChange.offset
            } else if old.count != new.count {
                changes.changedBlocks[block.id] = min(old.count, new.count)
            }
        }
        changes.removedBlocks = Set(earlier.blocks.map(\.id)).subtracting(blocks.map(\.id))
        return changes
    }

    /// Returns whether two records say the same, although they can lie at different offsets.
    private static func isSame(
        _ first: PatchRecord,
        in firstSource: [UInt16],
        as second: PatchRecord,
        in secondSource: [UInt16]
    ) -> Bool {
        first.kind == second.kind && first.flags == second.flags && first.depth == second.depth
            && first.values == second.values && first.strings == second.strings
            && (first.kind != .text
                || firstSource[Int(first.start)..<Int(first.end)]
                    == secondSource[Int(second.start)..<Int(second.end)])
    }

    /// Returns the text of a block without its line endings, which change with the source around
    /// them.
    private func shownText(of block: PatchBlock) -> String {
        var text = ""
        for record in block.records {
            switch record.kind {
            case .text:
                let range = Int(record.start)..<Int(record.end)
                text += String(decoding: source[range], as: UTF16.self)
            case .replaced:
                text += record.strings.first ?? ""
            default:
                break
            }
        }
        return text.withoutLineEndings
    }
}

extension TestBlock {
    /// The text of the block without its line endings.
    fileprivate var shownText: String {
        let text =
            switch self {
            case let .paragraph(inlines), let .heading(_, inlines):
                inlines.map(\.shownText).joined().replacing(/\ +$/, with: "")
            case let .quote(blocks):
                blocks.map(\.shownText).joined()
            case let .list(list):
                list.items.flatMap(\.blocks).map(\.shownText).joined()
            case let .code(_, lines), let .html(lines):
                lines.joined()
            case let .table(rows):
                rows.joined().joined().map(\.shownText).joined()
            case .thematicBreak:
                ""
            }
        return text.withoutLineEndings
    }
}

extension TestInline {
    /// The text of the element, which for an image is its alternative text.
    fileprivate var shownText: String {
        switch self {
        case let .text(text), let .code(text), let .image(_, text):
            text
        case let .emphasis(children), let .strong(children), let .strikethrough(children),
            let .link(_, children):
            children.map(\.shownText).joined()
        case .lineBreak:
            "\n"
        case .lineSeparator:
            "\u{2028}"
        }
    }
}

extension String {
    /// The text without the characters that end a line of Markdown.
    fileprivate var withoutLineEndings: String {
        filter { !["\n", "\r", "\r\n"].contains($0) }
    }
}

/// Writes a tree of test blocks as Markdown.
private struct MarkdownWriter {
    private(set) var markdown = ""

    /// What each line starts with inside the lists and quotes around the current block.
    private var linePrefix = ""

    /// Starts a new line.
    private mutating func startLine() {
        markdown += "\n" + linePrefix
    }

    /// Writes text, and continues each of its lines inside the lists and quotes around it.
    private mutating func write(_ text: String) {
        markdown += linePrefix.isEmpty ? text : text.replacing("\n", with: "\n" + linePrefix)
    }

    /// Writes blocks below each other.
    ///
    /// - Parameters:
    ///   - blocks: The blocks.
    ///   - isTight: Whether the blocks follow each other without a blank line, as in an item of a
    ///     tight list.
    mutating func write(_ blocks: [TestBlock], isTight: Bool) {
        for (index, block) in blocks.enumerated() {
            if index > 0 {
                startLine()
                if !isTight {
                    startLine()
                }
            }
            write(block)
        }
    }

    private mutating func write(_ block: TestBlock) {
        switch block {
        case let .paragraph(inlines):
            write(inlines)
        case let .heading(level, inlines):
            write(String(repeating: "#", count: level) + " ")
            write(inlines)
        case let .quote(blocks):
            nest(after: "> ", continuing: "> ") { $0.write(blocks, isTight: false) }
        case let .list(list):
            write(list)
        case let .code(info, lines):
            write((["```" + info] + lines + ["```"]).joined(separator: "\n"))
        case let .html(lines):
            write(lines.joined(separator: "\n"))
        case let .table(rows):
            for (index, cells) in rows.enumerated() {
                if index > 0 {
                    startLine()
                }
                write("|")
                for cell in cells {
                    write(" ")
                    write(cell)
                    write(" |")
                }
                if index == 0 {
                    startLine()
                    write("|" + String(repeating: "---|", count: cells.count))
                }
            }
        case .thematicBreak:
            write("___")
        }
    }

    private mutating func write(_ list: TestList) {
        for (index, item) in list.items.enumerated() {
            if index > 0 {
                startLine()
                if list.isLoose {
                    startLine()
                }
            }
            let marker = list.isOrdered ? "\(list.start + index). " : "- "
            nest(after: marker, continuing: String(repeating: " ", count: marker.count)) {
                if let isDone = item.task {
                    $0.write(isDone ? "[x] " : "[ ] ")
                }
                $0.write(item.blocks, isTight: !list.isLoose)
            }
        }
    }

    /// Writes a marker and the blocks that belong to it.
    ///
    /// - Parameters:
    ///   - marker: The marker, which starts the first line of the blocks.
    ///   - continuation: What the other lines of the blocks start with.
    ///   - content: Writes the blocks.
    private mutating func nest(
        after marker: String,
        continuing continuation: String,
        content: (inout MarkdownWriter) -> Void
    ) {
        write(marker)
        let outer = linePrefix
        linePrefix += continuation
        content(&self)
        linePrefix = outer
    }

    private mutating func write(_ inlines: [TestInline]) {
        for inline in inlines {
            switch inline {
            case let .text(text):
                write(text)
            case let .emphasis(children):
                wrap(children, in: "_")
            case let .strong(children):
                wrap(children, in: "**")
            case let .strikethrough(children):
                wrap(children, in: "~~")
            case let .code(text):
                write("`" + text + "`")
            case let .link(destination, children):
                write("[")
                write(children)
                write("](\(destination))")
            case let .image(address, alternativeText):
                write("![\(alternativeText)](\(address))")
            case .lineBreak:
                write("\\\n")
            case .lineSeparator:
                write("&#x2028;")
            }
        }
    }

    private mutating func wrap(_ inlines: [TestInline], in delimiter: String) {
        write(delimiter)
        write(inlines)
        write(delimiter)
    }
}
