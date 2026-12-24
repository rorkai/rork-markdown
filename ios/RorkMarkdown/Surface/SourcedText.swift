/// The text of a laid-out unit with the places in the reply's source that it comes from.
///
/// The text leaves out marks such as `**` and the addresses of links, and it adds the markers of
/// list items and the breaks between paragraphs. The unit's records tell which part of the source
/// each part of the text shows.
struct SourcedText {
    private let text: [UInt16]

    /// The UTF-16 offset in the source that each code unit of the text comes from.
    ///
    /// The offsets never decrease. A formula, an image, a character reference and the marker of a
    /// list item show their source only as a whole, so all of their text comes from its start. The
    /// break before a paragraph comes from where the text after it does.
    private var sources: [Int] = []

    /// The offset in the source where the text ends, or `nil` when the unit shows no text.
    private(set) var sourceEnd: Int?

    /// The grapheme clusters of the text, or `nil` when every code unit is one.
    private let clusters: GraphemeClusterBoundaries?

    /// The length of the text in UTF-16 code units.
    var length: Int {
        text.count
    }

    /// Finds where the text of a unit comes from.
    ///
    /// - Parameters:
    ///   - text: The text of the layout.
    ///   - unit: The records and the source that the layout shows.
    ///   - ranges: The UTF-16 offsets in the text of what each record shows, or `nil` for a record
    ///     that shows nothing.
    init(_ text: String, of unit: LayoutUnit, ranges: [Range<Int>?]) {
        self.text = Array(text.utf16)
        clusters =
            text.utf8.count > self.text.count
            ? GraphemeClusterBoundaries(of: text) : nil
        let records = unit.block.records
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
            let end = min(records.count, index + max(1, Int(record.size)))
            guard let content = ranges[index], !content.isEmpty else {
                index += 1
                continue
            }
            let showsWhole = self.showsWhole(record, in: content)
            if !showsWhole, nextShown[index] < end {
                if record.kind == .item, let child = ranges[nextShown[index]] {
                    fill(upTo: child.lowerBound, from: Int(record.start))
                }
                index += 1
                continue
            }
            let segments = showsWhole ? [] : records[index..<end].filter { $0.kind == .text }
            if !append(segments, of: unit.source, shownAt: content) {
                fill(upTo: content.upperBound, from: Int(record.start))
            }
            sourceEnd = Int(max(record.start, record.end))
            index = end
        }
        fill(upTo: length, from: sources.last ?? 0)
    }

    /// Returns whether a record shows a typeset formula or the box of an image.
    private func showsWhole(_ record: PatchRecord, in content: Range<Int>) -> Bool {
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

    /// Notes where the text of some segments comes from, or returns `false` when it is not the text
    /// of the segments.
    ///
    /// The text has one code unit for a CRLF. Code shows a zero-width space for an empty line and
    /// leaves out the last line break.
    private mutating func append(
        _ segments: [PatchRecord],
        of source: SourceSpan,
        shownAt content: Range<Int>
    ) -> Bool {
        guard let first = segments.first else {
            return false
        }
        var shown: [Int] = []
        for segment in segments {
            let units = source.units(from: segment.start, to: segment.end)
            var index = 0
            while index < units.count, shown.count < content.count {
                shown.append(Int(segment.start) + index)
                let unit = text[content.lowerBound + shown.count - 1]
                if unit == 0x200B, units[index] != unit {
                    continue
                }
                index += units[index...].starts(with: [0x0D, 0x0A]) ? 2 : 1
            }
            guard units[index...].allSatisfy(Self.isWhitespace) else {
                return false
            }
        }
        fill(upTo: content.lowerBound, from: Int(first.start))
        sources += shown
        return true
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
    /// A word ends at whitespace. A formula or an image belongs to one word. If the offset lies
    /// inside a word, the rest of that word counts as the first one.
    ///
    /// - Parameter offset: The offset in the source.
    /// - Returns: Offsets in the source, in order.
    func wordStarts(from offset: Int) -> [Int] {
        guard let first = textOffset(from: offset) else {
            return []
        }
        var starts: [Int] = []
        for index in first..<length where starts.last != sources[index] {
            let startsParagraph = index == 0 || text[index - 1] == 0x0A
            let followsSpace = startsParagraph || Self.isWhitespace(text[index - 1])
            let startsWord = !Self.isWhitespace(text[index]) && (followsSpace || starts.isEmpty)
            if startsParagraph || startsWord {
                starts.append(sources[index])
            }
        }
        return starts
    }

    private static func isWhitespace(_ unit: UInt16) -> Bool {
        switch unit {
        case 0x09, 0x0A, 0x0D, 0x20, 0x2028, 0x2029: true
        default: false
        }
    }
}
