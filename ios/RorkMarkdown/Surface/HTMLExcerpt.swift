import CRorkMarkdown
import Foundation

/// Writes the selected part of a reply as HTML, for apps that paste text with its formatting.
///
/// The HTML holds the characters of the plain copy with tags around them for the structure, bold,
/// italic and struck text, code and links. It names no typeface and no color. An image is its
/// alternative text, because an app would load the picture of an `<img>`.
///
/// The excerpt covers one block of the reply. It joins the records of the block's units, so that a
/// list that a card splits stays one list.
struct HTMLExcerpt {
    /// The selected part of one laid-out unit.
    struct Unit {
        /// The records and the text of the unit.
        var shown: LayoutUnit

        /// The UTF-16 offsets of what each record shows, which never lie inside a grapheme cluster.
        ///
        /// Those of the lists, items and quotes around a card come before those of the unit's
        /// records.
        var ranges: [Range<Int>?]

        /// The layout that shows the unit.
        var layout: any UnitLayout

        /// The selected UTF-16 offsets, which hold at least one character.
        var selection: Range<Int>
    }

    /// A layout with the offset where its text starts in the text of all units.
    private struct Part {
        var start: Int
        var layout: any UnitLayout
    }

    /// The records of all units.
    private var joined = JoinedRecords()

    /// The offsets of what each of the ``joined`` records shows, in the text of all units with a line
    /// break between them.
    private var ranges: [Range<Int>?] = []

    private var parts: [Part] = []
    private var length = 0
    private var selection = 0..<0

    private var records: [UnitRecord] { joined.records }

    /// Creates an excerpt from the first selected unit of a block.
    init(_ unit: Unit) {
        append(unit)
    }

    /// Adds the next selected unit of the same block.
    mutating func append(_ unit: Unit) {
        let start = parts.isEmpty ? 0 : length + 1
        let selected = (start + unit.selection.lowerBound)..<(start + unit.selection.upperBound)
        selection = parts.isEmpty ? selected : selection.lowerBound..<selected.upperBound
        length = start + unit.layout.textLength
        parts.append(Part(start: start, layout: unit.layout))
        for (index, range) in zip(joined.append(unit.shown), unit.ranges) {
            let shown = range.map { (start + $0.lowerBound)..<(start + $0.upperBound) }
            if index == ranges.count {
                ranges.append(shown)
            } else if let shown {
                ranges[index] = (ranges[index]?.lowerBound ?? shown.lowerBound)..<shown.upperBound
            }
        }
    }

    /// Writes blocks as HTML.
    ///
    /// A selection inside one paragraph, heading or table cell gives only the text with its inline
    /// tags, so that it pastes into a line. Lists, quotes and tables around a selection are left out
    /// when it lies in a single block or cell inside them.
    ///
    /// - Parameter blocks: The selected part of each block, in document order.
    /// - Returns: The HTML, or `nil` when the text has no formatting.
    static func html(of blocks: [HTMLExcerpt]) -> String? {
        let html =
            blocks.count == 1 ? blocks[0].innermost(0) : blocks.map { $0.html(of: 0) }.joined()
        return html.contains("<") ? opening + html : nil
    }

    /// The start of every copy, which sets its encoding and asks for the system's body font.
    ///
    /// iOS 27.2 turns HTML into styled text before a text view or a web page inserts it
    /// (2026-12-23). Text without a font becomes Times New Roman there, and outside tables it also
    /// grows. The style prevents both, and the document type makes tables take the style on. An app
    /// that does not know the font's keyword ignores it and uses its own font.
    static let opening = """
        <!DOCTYPE html><meta charset="utf-8">\
        <body style="font: -apple-system-body; -webkit-text-size-adjust: none">
        """

    /// The start of code inside a line, whose spaces HTML would join without the style.
    private static let codeOpening = "<code style=\"white-space: pre-wrap\">"

    /// Returns the selected part of a record without the blocks around it that it does not need.
    private func innermost(_ index: Int) -> String {
        let selected = selectedChildren(of: index)
        switch records[index].kind {
        case .paragraph, .heading, .cell:
            return content(of: index)
        case .code where !text(of: index).contains("\n"):
            return Self.codeOpening + content(of: index) + "</code>"
        case .quote where selected.count == 1:
            return innermost(selected[0])
        case .list where selected.count == 1 && selectedChildren(of: selected[0]).isEmpty:
            return Self.escaped(text(of: index))
        case .list where selected.count == 1, .table where selected.count == 1:
            guard let block = selectedChildren(of: selected[0]).first,
                ranges[block]?.clamped(to: selection) == selection
            else {
                return html(of: index)
            }
            return innermost(block)
        default:
            return html(of: index)
        }
    }

    /// Returns the selected part of a record with its tags.
    ///
    /// An empty list item counts too, so that the items after it keep their numbers.
    private func html(of index: Int) -> String {
        let content = content(of: index)
        let tags = tags(of: index)
        return content.isEmpty && records[index].kind != .item
            ? "" : tags.opening + content + tags.closing
    }

    /// Returns the selected text of a record with the tags inside it.
    ///
    /// Each cell of a selected row counts, so that the cells after an empty one stay in their
    /// columns.
    private func content(of index: Int) -> String {
        let record = records[index]
        switch record.kind {
        case .code:
            return Self.escaped(text(of: index), lineBreak: "\n")
        case .text, .replaced, .image, .inlineHTML, .inlineMath, .html, .math, .thematicBreak:
            return Self.escaped(text(of: index))
        case _ where record.depth >= RMD_MAXIMUM_TEXT_DEPTH:
            return Self.escaped(text(of: index))
        case .item:
            let blocks = selectedChildren(of: index)
            let isText = blocks.first.map { records[$0].kind == .paragraph } ?? false
            return box(ofItem: record) + (isText ? content(of: blocks[0]) : "")
                + blocks.dropFirst(isText ? 1 : 0).map { html(of: $0) }.joined()
        case .row:
            let tag = record.flags & 1 != 0 ? "th" : "td"
            return joined.children(of: index).map { "<\(tag)>\(content(of: $0))</\(tag)>" }.joined()
        default:
            return selectedChildren(of: index).map { html(of: $0) }.joined()
        }
    }

    /// Returns the box of a task before the item's text, or an empty string for another item.
    ///
    /// An item whose text is selected only in part has its box too, as every other item then has its
    /// bullet or number.
    ///
    /// The box is a character, because a text view on iOS 27.2 drops the `<input>` of a form when it
    /// pastes HTML (2026-12-23).
    private func box(ofItem item: UnitRecord) -> String {
        item.flags & 1 != 0
            ? TaskBoxSpan.character(isChecked: item.flags & 2 != 0) + " " : ""
    }

    private func tags(of index: Int) -> (opening: String, closing: String) {
        let record = records[index]
        let name: String
        switch record.kind {
        case .paragraph, .html, .math: name = "p"
        case .heading: name = "h\(record.values[0])"
        case .quote: name = "blockquote"
        case .code: return ("<pre><code>", "</code></pre>")
        case .list where record.flags & 1 != 0:
            let first = joined.children(of: index).firstIndex(where: isSelected) ?? 0
            let number = joined.number(ofItemAt: first, in: index)
            return (number == 1 ? "<ol>" : "<ol start=\"\(number)\">", "</ol>")
        case .list: name = "ul"
        case .item: name = "li"
        case .table: name = "table"
        case .row: name = "tr"
        case .emphasis: name = "em"
        case .strong: name = "strong"
        case .strikethrough: name = "s"
        case .codeSpan: return (Self.codeOpening, "</code>")
        case .link:
            let address = joined.unit(of: index).string(at: record.values[0])
            guard Self.opensElsewhere(address) else {
                return ("", "")
            }
            return ("<a href=\"\(Self.escaped(address, lineBreak: "&#10;"))\">", "</a>")
        default: return ("", "")
        }
        return ("<\(name)>", "</\(name)>")
    }

    /// Returns whether another app can open an address, which it cannot when the address is relative
    /// or runs a script.
    private static func opensElsewhere(_ address: String) -> Bool {
        guard let colon = address.firstIndex(of: ":") else {
            return false
        }
        return ["http", "https", "mailto", "tel"].contains(address[..<colon].lowercased())
    }

    /// Returns the selected text of a record as the plain copy gives it, with a line break between
    /// units.
    private func text(of index: Int) -> String {
        guard let range = ranges[index]?.clamped(to: selection), !range.isEmpty else {
            return ""
        }
        let first = parts.partitioningIndex { $0.start > range.lowerBound } - 1
        let texts = parts[first...].prefix { $0.start < range.upperBound }.map { part in
            let end = part.start + part.layout.textLength
            let shown = range.clamped(to: part.start..<end)
            return part.layout.copiedText(
                in: (shown.lowerBound - part.start)..<(shown.upperBound - part.start)
            ) ?? ""
        }
        return ReplyLayout.copyCharacters(of: texts.joined(separator: "\n"))
    }

    private func isSelected(_ index: Int) -> Bool {
        ranges[index]?.overlaps(selection) ?? false
    }

    private func selectedChildren(of index: Int) -> [Int] {
        joined.children(of: index).filter(isSelected)
    }

    /// Returns text that stands for itself between tags and in an attribute.
    ///
    /// The characters are replaced one Unicode scalar at a time, because a combining mark after a
    /// quotation mark makes both one `Character`, and an HTML parser still ends the attribute there.
    private static func escaped(_ text: String, lineBreak: String = "<br>") -> String {
        var escaped = String.UnicodeScalarView()
        for scalar in text.unicodeScalars {
            switch scalar {
            case "&": escaped.append(contentsOf: "&amp;".unicodeScalars)
            case "<": escaped.append(contentsOf: "&lt;".unicodeScalars)
            case ">": escaped.append(contentsOf: "&gt;".unicodeScalars)
            case "\"": escaped.append(contentsOf: "&quot;".unicodeScalars)
            case "\n": escaped.append(contentsOf: lineBreak.unicodeScalars)
            default: escaped.append(scalar)
            }
        }
        return String(escaped)
    }
}
