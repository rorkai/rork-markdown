import Foundation

/// Writes the selected part of a reply as HTML, for apps that paste text with its formatting.
///
/// The HTML holds the characters of the plain copy with tags around them for the structure, bold,
/// italic and struck text, code and links. It names no typeface and no color. An image is its
/// alternative text, because an app would load the picture of an `<img>`.
struct HTMLExcerpt {
    /// The records of the unit.
    let records: [PatchRecord]

    /// The UTF-16 offsets of what each record shows, as ``BlockText/recordRanges`` gives them.
    let ranges: [Range<Int>?]

    /// The layout that shows the unit.
    let layout: any UnitLayout

    /// The selected UTF-16 offsets, which hold at least one character.
    let selection: Range<Int>

    /// The position of the unit's first child among all children of its block.
    let firstPosition: Int

    /// Writes blocks as HTML.
    ///
    /// A selection inside one paragraph, heading or table cell gives only the text with its inline
    /// tags, so that it pastes into a line. Lists, quotes and tables around a selection are left out
    /// when it lies in a single block or cell inside them.
    ///
    /// - Parameter blocks: The selected units of each block, in document order.
    /// - Returns: The HTML, or `nil` when the text has no formatting.
    static func html(of blocks: [[HTMLExcerpt]]) -> String? {
        let html =
            blocks.count == 1 && blocks[0].count == 1
            ? blocks[0][0].innermost(0) : blocks.map { Self.html(of: $0) }.joined()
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

    /// Returns a block that can have several units, such as a list with an item in each of them.
    private static func html(of units: [HTMLExcerpt]) -> String {
        guard let first = units.first, let root = first.records.first else {
            return ""
        }
        let tags = first.tags(of: 0)
        let separator =
            switch root.kind {
            case .code: "\n"
            case .html, .math: "<br>"
            default: ""
            }
        return tags.opening + units.map { $0.content(of: 0) }.joined(separator: separator)
            + tags.closing
    }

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
        case _ where record.depth >= BlockText.maximumDepth:
            return Self.escaped(text(of: index))
        case .item:
            let blocks = selectedChildren(of: index)
            let isText = blocks.first.map { records[$0].kind == .paragraph } ?? false
            return box(ofItem: record) + (isText ? content(of: blocks[0]) : "")
                + blocks.dropFirst(isText ? 1 : 0).map { html(of: $0) }.joined()
        case .row:
            let tag = record.flags & 1 != 0 ? "th" : "td"
            return children(of: index).map { "<\(tag)>\(content(of: $0))</\(tag)>" }.joined()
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
    private func box(ofItem item: PatchRecord) -> String {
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
            let first = children(of: index).firstIndex(where: isSelected) ?? 0
            let number = Int(record.values[0]) + (index == 0 ? firstPosition : 0) + first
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
            guard let address = record.strings.first, Self.opensElsewhere(address) else {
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

    /// Returns the selected text of a record as the plain copy gives it.
    private func text(of index: Int) -> String {
        guard let range = ranges[index], range.overlaps(selection) else {
            return ""
        }
        return ReplyLayout.copyCharacters(
            of: layout.copiedText(in: range.clamped(to: selection)) ?? ""
        )
    }

    private func isSelected(_ index: Int) -> Bool {
        ranges[index]?.overlaps(selection) ?? false
    }

    private func selectedChildren(of index: Int) -> [Int] {
        children(of: index).filter(isSelected)
    }

    private func children(of index: Int) -> [Int] {
        let end = min(records.count, index + Int(records[index].size))
        var children: [Int] = []
        var child = index + 1
        while child < end {
            children.append(child)
            child += max(1, Int(records[child].size))
        }
        return children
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
