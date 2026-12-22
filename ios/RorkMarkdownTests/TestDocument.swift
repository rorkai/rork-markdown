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

/// Markdown source with the blocks that patch format 1.0 gives for it, written by hand for tests.
///
/// The builder writes the Markdown syntax of each element into the source and records the ranges
/// of its segments. Only segments show text, so delimiters and markers stay out of the result as
/// they would with the core parser.
struct TestDocument {
    private(set) var source: [UInt16] = []
    private(set) var blocks: [PatchBlock] = []
    private var records: [PatchRecord] = []
    private var depth: UInt16 = 0

    init(_ blocks: [TestBlock]) {
        for (index, block) in blocks.enumerated() {
            if index > 0 {
                write("\n\n")
            }
            records = []
            depth = 0
            add(block)
            self.blocks.append(PatchBlock(id: UInt64(index + 1), records: records))
        }
    }

    /// Returns a document with one paragraph of plain text.
    static func paragraph(_ text: String) -> TestDocument {
        TestDocument([.paragraph([.text(text)])])
    }

    private mutating func write(_ text: String) {
        source.append(contentsOf: text.utf16)
    }

    private mutating func open(
        _ kind: RecordKind,
        flags: UInt16 = 0,
        values: RecordValues = [0, 0, 0, 0],
        strings: [String] = []
    ) -> Int {
        records.append(
            PatchRecord(
                kind: kind,
                flags: flags,
                depth: depth,
                size: 1,
                start: UInt32(source.count),
                end: UInt32(source.count),
                values: values,
                strings: strings
            )
        )
        depth += 1
        return records.count - 1
    }

    private mutating func close(_ index: Int) {
        depth -= 1
        records[index].size = UInt32(records.count - index)
        records[index].end = UInt32(source.count)
    }

    private mutating func segment(_ text: String) {
        let halfEms = UInt32(TextCounts(of: text).halfEms)
        let index = open(.text, values: [0, 0, halfEms, Self.lineEndings(in: text)])
        write(text)
        close(index)
    }

    /// Returns the number of line endings in text, with a CRLF as one, as value 3 of a text
    /// segment counts them.
    static func lineEndings(in text: String) -> UInt32 {
        UInt32(text.count { $0 == "\n" || $0 == "\r" || $0 == "\r\n" })
    }

    private mutating func add(_ block: TestBlock) {
        switch block {
        case let .paragraph(inlines):
            let index = open(.paragraph)
            add(inlines)
            close(index)
        case let .heading(level, inlines):
            let index = open(.heading, values: [UInt32(level), 0, 0, 0])
            write(String(repeating: "#", count: level) + " ")
            add(inlines)
            close(index)
        case let .quote(children):
            let index = open(.quote)
            for (position, child) in children.enumerated() {
                write(position == 0 ? "> " : "\n>\n> ")
                add(child)
            }
            close(index)
        case let .list(list):
            add(list)
        case let .code(info, lines):
            let index = open(.code, flags: 1, strings: info.isEmpty ? [] : [info])
            write("```\(info)\n")
            for line in lines {
                segment(line + "\n")
            }
            write("```")
            close(index)
        case let .html(lines):
            let index = open(.html)
            for line in lines {
                segment(line + "\n")
            }
            close(index)
        case let .table(rows):
            let index = open(.table)
            for (position, cells) in rows.enumerated() {
                if position == 1 {
                    write("\n|" + String(repeating: "---|", count: cells.count))
                }
                if position > 0 {
                    write("\n")
                }
                let row = open(.row, flags: position == 0 ? 1 : 0)
                write("|")
                for cell in cells {
                    write(" ")
                    let cellIndex = open(.cell)
                    add(cell)
                    close(cellIndex)
                    write(" |")
                }
                close(row)
            }
            close(index)
        case .thematicBreak:
            let index = open(.thematicBreak)
            write("___")
            close(index)
        }
    }

    private mutating func add(_ list: TestList) {
        let delimiter = UInt32(list.isOrdered ? Character(".").asciiValue ?? 0 : 0)
        let flags: UInt16 = (list.isOrdered ? 1 : 0) | (list.isLoose ? 2 : 0)
        let index = open(.list, flags: flags, values: [UInt32(list.start), delimiter, 0, 0])
        for (position, item) in list.items.enumerated() {
            if position > 0 {
                write(list.isLoose ? "\n\n" : "\n")
            }
            let marker = list.isOrdered ? "\(list.start + position). " : "- "
            write(marker)
            var itemFlags: UInt16 = 0
            if let task = item.task {
                itemFlags = 1 | (task ? 2 : 0)
            }
            let itemIndex = open(.item, flags: itemFlags)
            if let task = item.task {
                write(task ? "[x] " : "[ ] ")
            }
            for (child, block) in item.blocks.enumerated() {
                if child > 0 {
                    write("\n\n" + String(repeating: " ", count: marker.count))
                }
                add(block)
            }
            close(itemIndex)
        }
        close(index)
    }

    private mutating func add(_ inlines: [TestInline]) {
        for inline in inlines {
            switch inline {
            case let .text(text):
                segment(text)
            case let .emphasis(children):
                wrap(.emphasis, "_", children)
            case let .strong(children):
                wrap(.strong, "**", children)
            case let .strikethrough(children):
                wrap(.strikethrough, "~~", children)
            case let .code(text):
                let index = open(.codeSpan)
                write("`")
                segment(text)
                write("`")
                close(index)
            case let .link(destination, children):
                let index = open(.link, strings: [destination])
                write("[")
                add(children)
                write("](\(destination))")
                close(index)
            case let .image(address, alternativeText):
                let index = open(.image, strings: [address])
                write("![")
                segment(alternativeText)
                write("](\(address))")
                close(index)
            case .lineBreak:
                let index = open(.replaced, values: [0, 0, 1, 0], strings: ["\n"])
                write("\\\n")
                close(index)
            case .lineSeparator:
                let index = open(.replaced, values: [0, 0, 1, 0], strings: ["\u{2028}"])
                write("&#x2028;")
                close(index)
            }
        }
    }

    private mutating func wrap(_ kind: RecordKind, _ delimiter: String, _ children: [TestInline]) {
        let index = open(kind)
        write(delimiter)
        add(children)
        write(delimiter)
        close(index)
    }
}
