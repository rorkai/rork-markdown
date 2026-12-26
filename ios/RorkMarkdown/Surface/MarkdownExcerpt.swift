/// The selected part of a reply, which can be written as Markdown again.
///
/// The Markdown shows the same text with the same formatting as the reply. It is written from the
/// records and not cut out of the source, because the source of a selection can start inside bold
/// text or below the header row of its table, and would then mean something else.
///
/// The excerpt keeps the units that were on the screen when it was made. It gives the same Markdown
/// after the reply changes, and any thread can write it.
struct MarkdownExcerpt: Sendable {
    /// A block that the part holds or cuts.
    struct Block: Sendable {
        /// The units of the block from the first selected one to the last one.
        ///
        /// The first unit of a table or a code block always comes with them, because only that unit
        /// holds the header row or the language.
        var units: [LayoutUnit]

        /// Whether the reply shows the source of the block as it is.
        let isPlainText: Bool
    }

    private let blocks: [Block]

    /// The UTF-16 offsets that the part covers in the source of the reply.
    ///
    /// The part holds the marker of a list item if the range holds the start of the item.
    private let range: Range<UInt32>

    /// Creates an excerpt.
    ///
    /// - Parameters:
    ///   - blocks: The blocks that hold the part, in document order.
    ///   - range: The UTF-16 offsets of the part in the source.
    init(_ blocks: [Block], in range: Range<UInt32>) {
        self.blocks = blocks
        self.range = range
    }

    /// Writes the part as Markdown without a line break at its end.
    ///
    /// Blocks have an empty line between them. A part inside a single block leaves out the lists,
    /// quotes and tables around it, except a list whose marker it holds. A part of a heading alone
    /// is only its text, and a part of code within one line is a code span, so that both paste into
    /// a line. Several cells keep the header row of their table, because Markdown has no table
    /// without one. A formula comes whole, and a link holds its destination itself.
    ///
    /// The cost grows with the length of the part and of the paragraphs that it cuts.
    func markdown() -> String {
        let writers = blocks.map { MarkdownWriter($0, range: range) }
            .filter { $0.holdsPart(of: 0) }
        guard writers.count == 1 else {
            return writers.map { $0.markdown(of: 0) }.joined(separator: "\n\n")
        }
        return writers[0].innermostMarkdown()
    }
}

/// Writes the selected part of one block.
///
/// An index names a record of the block.
private struct MarkdownWriter {
    /// Where the Markdown of some text goes, and where the reply shows the text.
    private enum Place {
        case paragraph

        /// A paragraph that gets the text of one table cell. A `<br>` tag shows a line break only in
        /// a table, so it becomes a line break of the paragraph. The first break is two spaces at the
        /// end of the line, because a backslash would become a part of an address before it.
        case paragraphFromCell

        /// A table, where a vertical bar needs a backslash even inside code.
        case table
    }

    private var joined = JoinedRecords()
    private var range: Range<UInt32>
    private let isPlainText: Bool

    private var records: [UnitRecord] { joined.records }

    init(_ block: MarkdownExcerpt.Block, range: Range<UInt32>) {
        for unit in block.units {
            joined.append(unit)
        }
        self.range = range
        isPlainText = block.isPlainText
    }

    /// Returns a writer for all of a record.
    private func whole(_ index: Int) -> MarkdownWriter {
        var writer = self
        writer.range = records[index].start..<records[index].end
        return writer
    }

    private func children(of index: Int) -> [Int] {
        joined.children(of: index)
    }

    /// Returns the children of a record that the part holds or cuts.
    private func heldChildren(of index: Int) -> [Int] {
        children(of: index).filter(holdsPart)
    }

    /// Returns the source of the whole block between two offsets of the reply.
    private func source(of index: Int, from start: UInt32, to end: UInt32) -> String {
        withLineFeeds(joined.unit(of: index).text(from: start, to: max(start, end)))
    }

    private func source(of index: Int) -> String {
        source(of: index, from: records[index].start, to: records[index].end)
    }

    /// Returns whether the part holds some of a record's text, all of a record without text, or the
    /// marker of an item.
    ///
    /// A formula and an image come whole when the part holds any of their source, but a display
    /// formula without any text yet does not count.
    func holdsPart(of index: Int) -> Bool {
        let record = records[index]
        guard record.start < range.upperBound, record.end > range.lowerBound else {
            return false
        }
        guard record.kind != .math else {
            return !whole(index).shownText(of: index).trimmingLines().isEmpty
        }
        return record.kind.isSegment || comesWhole(index) || holdsMarker(of: index)
            || (record.start >= range.lowerBound && record.end <= range.upperBound)
            || children(of: index).contains(where: holdsPart)
    }

    /// Returns whether a record is an image or a formula, which a part never cuts.
    private func comesWhole(_ index: Int) -> Bool {
        let record = records[index]
        return record.kind == .image || (record.kind == .inlineMath && !record.isWaitingFormula)
    }

    /// Returns whether a record is an item whose marker the part holds.
    ///
    /// A marker at the end of a longer part does not count, because a marker without text below a
    /// line of text would be a part of that line or make it a heading.
    private func holdsMarker(of index: Int) -> Bool {
        let start = records[index].start
        return records[index].kind == .item && joined.hasMarker(index)
            && range.contains(start)
            && (start == range.lowerBound || start + 1 < range.upperBound)
    }

    /// Returns whether the part holds all text of a record and the marker of each list item in it.
    private func holdsWhole(_ index: Int) -> Bool {
        var first = index
        while !comesWhole(first), let child = children(of: first).first {
            guard records[first].kind != .item || holdsMarker(of: first) else {
                return false
            }
            first = child
        }
        var last = index
        while !comesWhole(last), let child = children(of: last).last {
            last = child
        }
        let showsSource = records[last].kind != .replaced && !comesWhole(last)
        var end = showsSource ? records[last].end : records[last].start + 1
        while end > records[last].start, endsLine(before: end, in: last) {
            end -= 1
        }
        return records[first].start >= range.lowerBound && end <= range.upperBound
    }

    private func endsLine(before offset: UInt32, in index: Int) -> Bool {
        [0x0A, 0x0D].contains(joined.unit(of: index).codeUnit(before: offset))
    }
}

/// Writes blocks.
extension MarkdownWriter {
    /// Writes the part without the blocks around it that it does not need.
    func innermostMarkdown() -> String {
        guard !isPlainText else {
            return markdown(of: 0)
        }
        let index = innermost(0)
        switch records[index].kind {
        case .cell:
            return paragraph(index)
        case .heading where !holdsWhole(index):
            return paragraph(index)
        case .code where !holdsWhole(index):
            let code = shownText(of: index)
            return code.contains("\n") ? fenced(code, info: info(of: index)) : codeSpan(code)
        default:
            return markdown(of: index)
        }
    }

    /// Returns the innermost block or table cell that holds the part.
    private func innermost(_ index: Int) -> Int {
        let held = heldChildren(of: index)
        switch records[index].kind {
        case .quote where held.count == 1:
            return innermost(held[0])
        case .list where held.count == 1 && !holdsMarker(of: held[0]):
            let blocks = heldChildren(of: held[0])
            return blocks.count == 1 ? innermost(blocks[0]) : index
        case .table:
            let cells = held.flatMap(heldChildren)
            return cells.count == 1 ? cells[0] : index
        default:
            return index
        }
    }

    func markdown(of index: Int) -> String {
        let record = records[index]
        switch record.kind {
        case .paragraph where isPlainText:
            return partOfSource(of: index)
        case .paragraph:
            return paragraph(index)
        case .heading:
            return heading(index)
        case .quote:
            return heldChildren(of: index).map(markdown).joined(separator: "\n\n")
                .split(separator: "\n", omittingEmptySubsequences: false)
                .map { $0.isEmpty ? ">" : "> \($0)" }
                .joined(separator: "\n")
        case .list:
            return list(index)
        case .code:
            return fenced(shownText(of: index), info: info(of: index))
        case .math:
            return math(index)
        case .table:
            return table(index)
        case .html:
            let text = shownText(of: index)
            return holdsWhole(index) ? text : escapedLines(text)
        default:
            return source(of: index).trimmingLines()
        }
    }

    /// Returns the text of a paragraph, or of the part of a heading or a table cell that stands on
    /// its own.
    private func paragraph(_ index: Int) -> String {
        inline(index, in: records[index].kind == .cell ? .paragraphFromCell : .paragraph)
            .trimmingLines()
            .split(separator: "\n", omittingEmptySubsequences: false)
            .enumerated()
            .map { offset, line in
                let line = line.drop { $0 == " " || $0 == "\t" }
                return escapingBlockStart(line, isContinuation: offset > 0)
            }
            .joined(separator: "\n")
    }

    private func heading(_ index: Int) -> String {
        let text = inline(index, in: .paragraph).trimmingLines()
        let level = Int(records[index].values[0])
        guard !text.contains("\n") else {
            return paragraph(index) + (level == 1 ? "\n===" : "\n---")
        }
        let words = text.trimmingSuffix { $0 == "#" }
        let endsWithMarks = words.count < text.count && words.last?.isWhitespace != false
        let shown = endsWithMarks ? "\(words)\\\(text.dropFirst(words.count))" : text
        return String(repeating: "#", count: level) + (text.isEmpty ? "" : " \(shown)")
    }

    private func list(_ index: Int) -> String {
        let list = records[index]
        let separator = list.flags & 2 != 0 ? "\n\n" : "\n"
        let items = children(of: index)
        let bullet = items.first(where: joined.hasMarker).map { item in
            source(of: item, from: records[item].start, to: records[item].start + 1)
        }
        return items.enumerated().filter { holdsPart(of: $0.element) }.map { position, item in
            let number = joined.number(ofItemAt: position, in: index)
            let marker =
                list.isOrderedList ? "\(number)\(list.markerDelimiter)" : bullet ?? "-"
            return self.item(item, marker: marker, separator: separator)
        }
        .joined(separator: separator)
    }

    private func item(_ index: Int, marker: String, separator: String) -> String {
        let blocks = heldChildren(of: index)
        var text = blocks.map(markdown).joined(separator: separator)
        let flags = records[index].flags
        if flags & 1 != 0, blocks.first.map({ records[$0].kind == .paragraph }) != false {
            let box = flags & 2 != 0 ? "[x]" : "[ ]"
            text = text.isEmpty ? box : "\(box) \(text)"
        }
        let indent = String(repeating: " ", count: marker.count + 1)
        return text.split(separator: "\n", omittingEmptySubsequences: false).enumerated()
            .map { position, line in
                let start = position == 0 ? marker : ""
                return line.isEmpty ? start : (position == 0 ? "\(marker) " : indent) + line
            }
            .joined(separator: "\n")
    }

    private func table(_ index: Int) -> String {
        guard let header = children(of: index).first else {
            return source(of: index)
        }
        let delimiters = children(of: header).map { cell in
            switch records[cell].values[0] {
            case 1: ":---"
            case 2: ":---:"
            case 3: "---:"
            default: "---"
            }
        }
        let rows = heldChildren(of: index).filter { $0 != header }.map(row)
        return
            ([whole(header).row(header), "| \(delimiters.joined(separator: " | ")) |"] + rows)
            .joined(separator: "\n")
    }

    private func row(_ index: Int) -> String {
        let cells = children(of: index).map { cell in
            holdsPart(of: cell) ? inline(cell, in: .table).trimmingLines() : ""
        }
        return "| \(cells.joined(separator: " | ")) |"
    }

    private func math(_ index: Int) -> String {
        let text = whole(index).shownText(of: index).trimmingLines()
        switch records[index].values[0] {
        case 4: return "\\[\n\(text)\n\\]"
        case 5: return fenced(text, info: "math")
        default: return "$$\n\(text)\n$$"
        }
    }

    /// Returns the part of the text that a block of code, math or HTML shows, without the line break
    /// at its end.
    private func shownText(of index: Int) -> String {
        let text = heldChildren(of: index)
            .map { segment in
                records[segment].kind == .replaced
                    ? replacement(of: segment) : partOfSource(of: segment)
            }
            .joined()
        return text.hasSuffix("\n") ? String(text.dropLast()) : text
    }

    private func info(of code: Int) -> String {
        joined.unit(of: code).string(at: records[code].values[0])
    }

    /// Returns what a segment shows instead of its source.
    private func replacement(of segment: Int) -> String {
        joined.unit(of: segment).string(at: records[segment].values[0])
    }

    /// Returns the source of the part of a record that shows it as it is.
    private func partOfSource(of index: Int) -> String {
        source(
            of: index,
            from: max(records[index].start, range.lowerBound),
            to: min(records[index].end, range.upperBound)
        )
    }
}

/// Writes text with its inline formatting.
extension MarkdownWriter {
    /// Returns the part of the records inside a record, without the indentation and the quote marks
    /// that start the lines of the source.
    ///
    /// - Parameters:
    ///   - index: A paragraph, a heading, a cell or an inline element.
    ///   - place: Where the Markdown goes.
    /// - Returns: The Markdown, which can start or end with white space. The backslash before an
    ///   escaped character stays, because no record holds it.
    private func inline(_ index: Int, in place: Place) -> String {
        let isInCode = records[index].kind == .codeSpan
        let isInCutLink = records[index].kind == .link && !holdsWhole(index)
        var text = ""
        var lineBreak = ""
        var end = records[index].start
        for child in children(of: index) {
            let record = records[child]
            defer {
                end = record.end
            }
            guard holdsPart(of: child) else {
                continue
            }
            if record.kind == .replaced, source(of: child) == "\n" {
                let mark = source(of: child, from: max(end, range.lowerBound), to: record.start)
                lineBreak = text.isEmpty ? "" : "\(mark)\n"
                continue
            }
            if place == .paragraphFromCell, isLineBreakTag(child) {
                lineBreak += text.isEmpty ? "" : lineBreak.isEmpty ? "  \n" : "\\\n"
                continue
            }
            text += lineBreak
            lineBreak = ""
            let isEscaped =
                record.start > end && record.start >= range.lowerBound
                && joined.unit(of: child).codeUnit(before: record.start) == 0x5C
            if isEscaped, place == .table || !isInCode {
                text += "\\"
            }
            text +=
                record.kind == .text && !isInCode
                ? partOfText(child, isInCutLink: isInCutLink, isEscaped: isEscaped)
                : element(child, isInCode: isInCode, in: place)
        }
        return text
    }

    /// Returns whether inline HTML is a `<br>` tag, in any letter case and with or without a slash
    /// at its end.
    private static func isLineBreak(_ html: UnitRecord, in unit: LayoutUnit) -> Bool {
        let tag = unit.text(from: html.start, to: html.end).lowercased()
        guard tag.hasPrefix("<br"), tag.hasSuffix(">") else {
            return false
        }
        return ["", "/"].contains(tag.dropFirst(3).dropLast().filter { !$0.isWhitespace })
    }

    private func isLineBreakTag(_ index: Int) -> Bool {
        records[index].kind == .inlineHTML
            && Self.isLineBreak(records[index], in: joined.unit(of: index))
    }

    private func element(_ index: Int, isInCode: Bool, in place: Place) -> String {
        let isInTable = place == .table
        switch records[index].kind {
        case .text:
            return partOfSource(of: index)
        case .replaced:
            return replaced(index, isInCode: isInCode, isInTable: isInTable)
        case .emphasis, .strong, .strikethrough, .codeSpan:
            return delimited(index, in: place)
        case .link:
            let text = inline(index, in: place)
            return link(index, text: text, isInTable: isInTable)
        case .image:
            let text = whole(index).inline(index, in: place)
            return "!" + link(index, text: text, isInTable: isInTable)
        case .inlineMath where records[index].isWaitingFormula:
            return inline(index, in: place)
        case .inlineMath:
            return formula(index, isInTable: isInTable)
        case .inlineHTML where !holdsWhole(index) && !(isInTable && isLineBreakTag(index)):
            return escaped(partOfSource(of: index))
        default:
            return source(of: index)
        }
    }

    /// Returns the part of a text segment, with a backslash before each character that would change
    /// its meaning because the part cuts the text around it.
    ///
    /// The underscores of `snake_case_name` mean nothing in the source. In a part such as `_case_`,
    /// they would make the text italic. A bracket inside the text of a link would end that text if
    /// the part leaves out the bracket that belongs to it.
    ///
    /// - Parameters:
    ///   - index: The index of the segment.
    ///   - isInCutLink: Whether the segment lies in a link that the part cuts.
    ///   - isEscaped: Whether the first character of the segment has a backslash already.
    /// - Returns: The Markdown of the part.
    private func partOfText(_ index: Int, isInCutLink: Bool, isEscaped: Bool) -> String {
        let record = records[index]
        let text = partOfSource(of: index)
        let isCutAtStart = record.start < range.lowerBound
        let isCutAtEnd = record.end > range.upperBound
        guard isCutAtStart || isCutAtEnd || isInCutLink else {
            return text
        }
        let isDelimiter = Set<Character>("\\*_~$`").contains
        let start = isCutAtStart ? text.prefix(while: isDelimiter).count : 0
        let end = isCutAtEnd ? text.reversed().prefix(while: isDelimiter).count : 0
        let last = text.count - end
        return text.enumerated().map { offset, character in
            let isAtCut = offset < start || offset >= last
            let isBracket = isInCutLink && (character == "[" || character == "]")
            let needsBackslash = (isAtCut || isBracket) && !(isEscaped && offset == 0)
            return needsBackslash ? "\\\(character)" : String(character)
        }
        .joined()
    }

    /// Returns the source of a segment that shows something else, such as `&amp;` for `&`.
    ///
    /// In code, a line ending becomes the space that it shows, and outside a table a vertical bar
    /// loses the backslash that code there would show.
    private func replaced(_ index: Int, isInCode: Bool, isInTable: Bool) -> String {
        let text = source(of: index)
        guard isInCode, text == "\n" || (text == "\\|" && !isInTable) else {
            return text
        }
        return replacement(of: index)
    }

    /// Returns a whole formula, with its closing delimiter also when that has not arrived yet.
    private func formula(_ index: Int, isInTable: Bool) -> String {
        let record = records[index]
        let text = children(of: index).map { segment in
            records[segment].kind == .replaced
                ? replaced(segment, isInCode: true, isInTable: isInTable) : source(of: segment)
        }
        .joined()
        guard record.isOpenFormula else {
            return text
        }
        return text + (record.values[0] == 1 ? "$" : "\\)")
    }

    /// Returns the part of an element between delimiters such as `**`.
    ///
    /// The closing delimiter mirrors the opening one, because it may not have arrived yet. White
    /// space at the ends of the text moves out of the element, because a delimiter such as `**`
    /// does not count beside it. Only an element that the part cuts or that still arrives has such
    /// white space. An element shows nothing as long as all of its text waits, such as the text of a
    /// link that is still open.
    private func delimited(_ index: Int, in place: Place) -> String {
        let text = inline(index, in: place)
        guard let first = children(of: index).first else {
            return ""
        }
        let start = source(of: index, from: records[index].start, to: records[first].start)
        let opening = start.prefix { $0 != "\\" }
        let closing = String(opening.reversed())
        let isCode = records[index].kind == .codeSpan
        guard !isCode || !holdsWhole(index) else {
            return opening + text + closing
        }
        let content = text.trimmingLines()
        guard !content.isEmpty else {
            return text
        }
        let before = text.prefix(while: \.isWhitespace)
        let after = text.dropFirst(before.count + content.count)
        return before + (isCode ? codeSpan(content) : opening + content + closing) + after
    }

    /// Returns a link around text, or the part after the exclamation mark of an image.
    ///
    /// A link whose address has not arrived yet gets an empty one, so that it stays a link.
    private func link(_ index: Int, text: String, isInTable: Bool) -> String {
        let record = records[index]
        let isAutolink = record.kind == .link && record.flags & 1 != 0
        if isAutolink, holdsWhole(index) {
            return source(of: index)
        }
        let textEnd = children(of: index).last.map { records[$0].end } ?? record.end
        let end = source(of: index, from: textEnd, to: record.end)
        if end.hasPrefix("]("), end.hasSuffix(")"), !end.contains("\n") {
            return "[\(text)\(end)"
        }
        let text = isAutolink ? partOfAddress(index) : text
        let unit = joined.unit(of: index)
        let address = unit.string(at: record.values[0])
        var target = escaping(address.contains(";") ? "\\<>&" : "\\<>", in: address)
        if target.isEmpty || target.contains(where: { $0.isWhitespace || "()<>".contains($0) }) {
            target = "<\(target)>"
        }
        let title = unit.string(at: record.values[1])
        if !title.isEmpty {
            target += " \"\(escaping("\"\\", in: title))\""
        }
        return "[\(text)](\(isInTable ? escaping("|", in: target) : target))"
    }
}

extension MarkdownWriter {
    /// Returns the part of the address that a link without a text of its own shows.
    private func partOfAddress(_ link: Int) -> String {
        heldChildren(of: link).map { segment in
            records[segment].kind == .replaced
                ? source(of: segment) : escaping("\\`*_[]<~", in: partOfSource(of: segment))
        }
        .joined()
    }
}

extension StringProtocol {
    /// Returns the text without the characters at its end that match.
    fileprivate func trimmingSuffix(while isIncluded: (Character) -> Bool) -> SubSequence {
        dropLast(reversed().prefix(while: isIncluded).count)
    }

    /// Returns the text without the white space and the line breaks around it.
    fileprivate func trimmingLines() -> String {
        String(drop(while: \.isWhitespace).trimmingSuffix(while: \.isWhitespace))
    }
}

/// Returns text with a line feed for each CRLF and each carriage return.
private func withLineFeeds(_ text: String) -> String {
    guard text.utf8.contains(0x0D) else {
        return text
    }
    return text.replacing("\r\n", with: "\n").replacing("\r", with: "\n")
}

/// Puts text between fences that none of its lines closes.
private func fenced(_ text: String, info: String) -> String {
    let mark: Character = info.contains("`") ? "~" : "`"
    let fence = String(repeating: mark, count: max(3, longestRun(of: mark, in: text) + 1))
    return "\(fence)\(info)\n\(text)\(text.isEmpty ? "" : "\n")\(fence)"
}

/// Puts a part of a line of code between delimiters that the code does not hold.
private func codeSpan(_ text: String) -> String {
    let mark = String(repeating: "`", count: longestRun(of: "`", in: text) + 1)
    let needsSpaces =
        text.hasPrefix("`") || text.hasSuffix("`") || (text.hasPrefix(" ") && text.hasSuffix(" "))
    let space = needsSpaces && !text.allSatisfy { $0 == " " } ? " " : ""
    return mark + space + text + space + mark
}

private func longestRun(of mark: Character, in text: String) -> Int {
    var longest = 0
    var count = 0
    for character in text {
        count = character == mark ? count + 1 : 0
        longest = max(longest, count)
    }
    return longest
}

/// Returns Markdown that shows text as it is inside a paragraph.
private func escaped(_ text: String) -> String {
    escaping("\\`*_[]<~&$", in: text)
}

/// Returns a paragraph that shows text as it is.
private func escapedLines(_ text: String) -> String {
    escaped(text)
        .split(separator: "\n", omittingEmptySubsequences: false)
        .map { escapingBlockStart(Substring($0.trimmingLines()), isContinuation: false) }
        .joined(separator: "\n")
}

/// Puts a backslash before each of some characters.
private func escaping(_ characters: String, in text: String) -> String {
    let characters = characters.unicodeScalars
    var escaped = String.UnicodeScalarView()
    for scalar in text.unicodeScalars {
        if characters.contains(scalar) {
            escaped.append("\\")
        }
        escaped.append(scalar)
    }
    return String(escaped)
}

/// Changes a line of a paragraph that would start another block, so that it only shows its text.
///
/// - Parameters:
///   - line: A line without white space at its start.
///   - isContinuation: Whether the line follows another line of the paragraph.
/// - Returns: The line, with a backslash if it needs one. The start of a display formula is an escaped
///   bracket already, so it becomes a character reference.
private func escapingBlockStart(_ line: Substring, isContinuation: Bool) -> String {
    guard let first = line.first else {
        return String(line)
    }
    guard !line.hasPrefix("\\[") else {
        return "&#91;\(line.dropFirst(2))"
    }
    func isMarker(_ length: Int) -> Bool {
        line.dropFirst(length).first?.isWhitespace ?? true
    }
    let run = line.prefix { $0 == first }.count
    let holdsOneMark = line.allSatisfy { $0 == first || $0.isWhitespace }
    let startsBlock =
        switch first {
        case "#": run <= 6 && isMarker(run)
        case ">": true
        case "~": run >= 3
        case "`": run >= 3 && !line.dropFirst(run).contains("`")
        case "+": isMarker(1)
        case "-", "*": isMarker(1) || holdsOneMark
        case "_": holdsOneMark
        case "=": isContinuation && holdsOneMark
        case "[": !isContinuation && line.prefixMatch(of: /\[(?:[^\[\]\\]|\\.)*\]:/) != nil
        default: false
        }
    if startsBlock {
        return "\\\(line)"
    }
    let digits = line.prefix { $0.isASCII && $0.isNumber }
    guard (1...9).contains(digits.count), !isContinuation || Int(digits) == 1,
        let delimiter = line.dropFirst(digits.count).first, delimiter == "." || delimiter == ")",
        isMarker(digits.count + 1)
    else {
        return String(line)
    }
    return "\(digits)\\\(line.dropFirst(digits.count))"
}

extension UnitRecord {
    /// Whether the items of the list have numbers.
    fileprivate var isOrderedList: Bool { flags & 1 != 0 }

    /// The text that follows each number of an ordered list.
    fileprivate var markerDelimiter: String { values[1] == 0x29 ? ")" : "." }

    /// Whether the closing delimiter of a formula has not arrived.
    fileprivate var isOpenFormula: Bool { flags & 1 != 0 }
}
