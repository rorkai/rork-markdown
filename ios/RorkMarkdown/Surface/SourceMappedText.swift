/// The text of a laid-out fragment with the places in the source text that it comes from.
///
/// The text leaves out marks such as `**` and the addresses of links, and it adds the markers of
/// list items and the breaks between paragraphs. The fragment's records tell which part of the
/// source each part of the text shows.
struct SourceMappedText {
    private let text: [UInt16]

    /// The UTF-16 offset in the source that each code unit of the text comes from.
    ///
    /// The offsets never decrease. The marker of a list item comes from the start of the item, as
    /// does what any other block draws before its text arrives. The break before a paragraph comes
    /// from the code unit before the paragraph. The same holds for what a paragraph or a formula
    /// shows before its first letter arrives, so that this letter is still new when it shows. The
    /// box of an image comes from the `[` after its `!`, because the `!` shows as text until the
    /// rest of the image arrives.
    private var sources: [Int] = []

    /// The offset in the text where the separators after the last cell with text start, or the length
    /// of the text.
    private var separatorsStart = 0

    /// The offset in the source after the last formula or image that shows.
    private var wholeEnd = 0

    /// The grapheme clusters of the text, or `nil` when every code unit is one.
    private let clusters: GraphemeClusterBoundaries?

    /// The length of the text in UTF-16 code units.
    var length: Int {
        text.count
    }

    /// The offset in the source after the last code unit that the text comes from, or `nil` when
    /// the fragment shows no text.
    ///
    /// The parser holds back the end of a text that can still change its meaning, such as the text
    /// of a link without an address. This offset lies before the text that waits. A formula or an
    /// image counts with all of its source once anything of it shows.
    var sourceEnd: Int? {
        sources.last.map { max($0 + 1, wholeEnd) }
    }

    /// Finds where the text of a fragment comes from.
    ///
    /// - Parameters:
    ///   - text: The text of the layout.
    ///   - element: The element that the layout shows.
    ///   - ranges: The UTF-16 offsets in the text of what each record shows, or `nil` for a record
    ///     that shows nothing.
    init(_ text: String, of element: TextElement, ranges: [Range<Int>?]) {
        self.text = Array(text.utf16)
        clusters =
            text.utf8.count > self.text.count
            ? GraphemeClusterBoundaries(of: text) : nil
        let records = element.records
        var nextShown = Array(repeating: records.count, count: records.count)
        var next = records.count
        for index in records.indices.reversed() {
            nextShown[index] = next
            if ranges[index]?.isEmpty == false {
                next = index
            }
        }
        var index = 0
        while index < records.count {
            let record = records[index]
            let start = Int(record.start)
            let end = min(records.count, index + record.step)
            guard let content = ranges[index], !content.isEmpty else {
                index += 1
                continue
            }
            fill(upTo: content.lowerBound, from: start - 1)
            let isWhole = showsWhole(record, in: content)
            guard isWhole || nextShown[index] >= end else {
                if record.kind == .item, let child = ranges[nextShown[index]] {
                    fill(upTo: child.lowerBound, from: start)
                }
                index += 1
                continue
            }
            if !Self.drawsWithoutText(record.kind),
                self.text[content].allSatisfy(Self.isInvisible)
            {
                fill(upTo: content.upperBound, from: start - 1)
            } else {
                if isWhole {
                    wholeEnd = Int(record.end)
                } else if record.kind != .item {
                    append(index..<end, of: records, shownAt: content)
                }
                fill(
                    upTo: content.upperBound,
                    from: record.kind == .image ? Self.imageStart(at: start) : start
                )
            }
            index = end
        }
        separatorsStart = sources.count
        fill(upTo: length, from: sources.last ?? 0)
    }

    /// Returns whether a block draws something before its text arrives, which is a marker, a line or
    /// a background.
    private static func drawsWithoutText(_ kind: RecordKind) -> Bool {
        switch kind {
        case .quote, .list, .item, .code, .table, .row, .thematicBreak: true
        default: false
        }
    }

    /// Returns the place in the source that the box of an image comes from.
    ///
    /// - Parameter offset: The offset of the image's `!` in the source.
    /// - Returns: The offset of the `[` after it.
    static func imageStart(at offset: Int) -> Int {
        offset + 1
    }

    /// Returns whether a record shows a typeset formula or the box of an image, which come from one
    /// place in their source as a whole.
    private func showsWhole(_ record: ElementRecord, in content: Range<Int>) -> Bool {
        switch record.kind {
        case .math, .inlineMath: !record.isWaitingFormula
        case .image: content.count == 1 && text[content.lowerBound] == 0xFFFC
        default: false
        }
    }

    /// Notes that all of the text up to an offset that has no source yet comes from one place.
    private mutating func fill(upTo end: Int, from source: Int) {
        sources += repeatElement(source, count: max(0, end - sources.count))
    }

    /// Notes where the text of the segments among some records comes from, and nothing when it is
    /// not the text of the segments.
    ///
    /// The text has one code unit for a CRLF. Code shows a zero-width space for an empty line and
    /// leaves out the last line break. A segment with other text than its source comes from its
    /// start.
    private mutating func append(
        _ range: Range<Int>,
        of records: ElementRecords,
        shownAt content: Range<Int>
    ) {
        var shown: [Int] = []
        for record in records[range] where record.kind.isSegment {
            let isReplaced = record.kind == .replaced
            let units =
                isReplaced
                ? Array(records.string(of: record).utf16)
                : records.element.codeUnits(from: record.start, to: record.end)
            var index = 0
            while index < units.count, shown.count < content.count {
                shown.append(Int(record.start) + (isReplaced ? 0 : index))
                let unit = text[content.lowerBound + shown.count - 1]
                if unit == 0x200B, units[index] != unit {
                    continue
                }
                index += units[index...].starts(with: [0x0D, 0x0A]) ? 2 : 1
            }
            guard units[index...].allSatisfy(Self.isWhitespace) else {
                return
            }
        }
        sources += shown
    }

    /// Returns where the part of the source starts that the text from an offset on shows.
    ///
    /// - Parameter offset: A UTF-16 offset in the text.
    /// - Returns: The offset in the source, or `nil` at the end of the text.
    func sourceStart(at offset: Int) -> Int? {
        guard sources.indices.contains(offset) else {
            return nil
        }
        return offset < separatorsStart ? max(0, sources[offset]) : sourceEnd
    }

    /// Returns where the part of the source ends that the text up to an offset shows.
    ///
    /// - Parameter offset: A UTF-16 offset in the text.
    /// - Returns: The offset in the source, or `nil` at the start of the text. It can lie inside the
    ///   source of a formula, an image or a character reference that the text shows.
    func sourceEnd(at offset: Int) -> Int? {
        sources.indices.contains(offset - 1) ? sources[offset - 1] + 1 : nil
    }

    /// Returns whether a code unit of the text ends a paragraph.
    func isParagraphBreak(at offset: Int) -> Bool {
        text[offset] == 0x0A
    }

    /// Returns where the text starts that comes from an offset in the source or after it.
    ///
    /// - Parameter offset: The offset in the source.
    /// - Returns: A UTF-16 offset in the text, or `nil` when all of the text comes from before the
    ///   offset. If the text starts inside a grapheme cluster, the text after the cluster counts,
    ///   because a layout draws a cluster only as a whole.
    func textOffset(from offset: Int) -> Int? {
        var range = sources.startIndex..<sources.endIndex
        while !range.isEmpty {
            let middle = (range.lowerBound + range.upperBound) / 2
            range =
                sources[middle] < offset
                ? (middle + 1)..<range.upperBound : range.lowerBound..<middle
        }
        var start = range.lowerBound
        if start < length, let clusters, !clusters.contains(start) {
            start = clusters.cluster(containing: start).upperBound
        }
        return start < length ? start : nil
    }

    /// Returns where the words start that come from an offset in the source or after it.
    ///
    /// A word ends at whitespace. The first word of a paragraph starts with the break before it. A
    /// formula or an image belongs to one word. If the offset lies inside a word, the rest of that
    /// word counts as the first one.
    ///
    /// - Parameter offset: The offset in the source.
    /// - Returns: Offsets in the source, in order.
    func wordStarts(from offset: Int) -> [Int] {
        guard let first = textOffset(from: offset) else {
            return []
        }
        var starts: [Int] = []
        for index in first..<length where starts.last != sources[index] {
            let isFirst = index == first
            let followsSpace = isFirst || Self.isWhitespace(text[index - 1])
            let followsBreak = !isFirst && isParagraphBreak(at: index - 1)
            let startsWord = !Self.isWhitespace(text[index]) && followsSpace && !followsBreak
            if isParagraphBreak(at: index) || startsWord {
                starts.append(sources[index])
            }
        }
        return starts
    }

    private static func isWhitespace(_ unit: UInt16) -> Bool {
        Unicode.Scalar(unit)?.properties.isWhitespace ?? false
    }

    /// Returns whether a code unit is a zero-width space, which stands in a paragraph without text,
    /// or a mark for the direction of a formula.
    private static func isInvisible(_ unit: UInt16) -> Bool {
        unit == 0x200B || (0x2066...0x2069).contains(unit)
    }
}
