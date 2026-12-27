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
    /// the start of a line. Tests use it for elements that lay out taller than their estimates.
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
/// the text to the parser, so a test lays out only what the parser can give.
struct TestDocument: Sendable {
    let source: [UInt16]

    /// What shows the document in a layout without blocks.
    let change: DocumentContentChange

    private let mathDelimiters: MarkdownMathDelimiters
    private let isComplete: Bool

    /// Creates a document from a tree of blocks.
    ///
    /// - Precondition: The parser reads the text of the tree back as it is, apart from spaces at the
    ///   end of a paragraph. Text that Markdown takes for syntax, such as `*a*`, does not come back.
    init(_ blocks: [TestBlock]) {
        var writer = MarkdownWriter()
        writer.write(blocks, isTight: false)
        self.init(markdown: writer.markdown)
        let shown = shownTexts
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
    ///   - isComplete: Whether the document ends after the source.
    init(
        markdown: String,
        mathDelimiters: MarkdownMathDelimiters = [],
        isComplete: Bool = true
    ) {
        let stream = StreamedDocument(
            markdown,
            mathDelimiters: mathDelimiters,
            endsDocument: isComplete
        )
        source = Array(markdown.utf16)
        change = stream.reveal(upTo: .max)
        self.mathDelimiters = mathDelimiters
        self.isComplete = isComplete
    }

    /// Returns a document with one paragraph of plain text.
    static func paragraph(_ text: String) -> TestDocument {
        TestDocument([.paragraph([.text(text)])])
    }

    /// Returns what an update of a layout from an earlier document to this one changes.
    ///
    /// The change leaves out the parts that only moved in the source, because a change to a
    /// streamed document never moves the text after it.
    func change(since earlier: TestDocument) -> DocumentContentChange {
        let (before, now) = (earlier.elementsByPart, elementsByPart)
        let stream = earlier.stream()
        _ = stream.reveal(upTo: .max)
        var change = self.stream(after: stream).reveal(upTo: .max)
        change.parts.removeAll { part in
            guard let before = before[part.id], let now = now[part.id] else {
                return false
            }
            return before.elementsEqual(now, by: Self.isSame)
        }
        return change
    }

    /// The elements of each part, by the id of the part.
    private var elementsByPart: [UInt64: [TextElement]] {
        Dictionary(uniqueKeysWithValues: change.parts.map { ($0.id, $0.elements) })
    }

    /// Returns whether two elements say the same, although they can lie at different offsets.
    private static func isSame(_ first: TextElement, as second: TextElement) -> Bool {
        let (records, others) = (first.records, second.records)
        let strings = { (element: TextElement, record: ElementRecord) in
            [0, 1].map { Array(element.string(at: record.values[$0]).unicodeScalars) }
        }
        let text = records.text(in: records.indices).unicodeScalars
        return first.content == second.content
            && text.elementsEqual(others.text(in: others.indices).unicodeScalars)
            && records.elementsEqual(others) { record, other in
                record.kind == other.kind && record.flags == other.flags
                    && record.depth == other.depth && record.size == other.size
                    && record.values == other.values
                    && strings(first, record) == strings(second, other)
            }
    }

    private func stream(after earlier: StreamedDocument? = nil) -> StreamedDocument {
        StreamedDocument(
            String(decoding: source, as: UTF16.self),
            mathDelimiters: mathDelimiters,
            endsDocument: isComplete,
            after: earlier
        )
    }

    /// The text of each block without its line endings, which change with the source around them.
    private var shownTexts: [String] {
        var texts: [String] = []
        var block: UInt64?
        for element in change.parts.flatMap(\.elements) {
            if element.block != block {
                texts.append("")
                block = element.block
            }
            texts[texts.count - 1] += element.records.text(in: element.records.indices)
        }
        return texts.map(\.withoutLineEndings)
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
