/// The text of a laid-out unit with the places in the reply's source that it comes from.
///
/// The text leaves out marks such as `**` and the addresses of links, and it adds the markers of
/// list items and the breaks between paragraphs. The unit's records tell which part of the source
/// each part of the text shows.
struct SourcedText {
    /// What one record of the unit shows.
    private struct Part {
        /// The UTF-16 offset in the text where the part starts, with a marker or a break before it.
        let start: Int

        /// The UTF-16 offsets in the text of what the record shows.
        let content: Range<Int>

        /// The UTF-16 offsets in the source of the record, or of the whole formula that holds it.
        let source: Range<Int>

        /// Whether the text is the source, one code unit for one.
        ///
        /// A formula, an image or a character reference shows only as a whole.
        let isVerbatim: Bool
    }

    /// The length of the text in UTF-16 code units.
    let length: Int

    private let text: [UInt16]
    private var parts: [Part] = []

    /// The longest marker or break between the texts of two records, in UTF-16 code units.
    private static let longestGap = 64

    /// Finds what the records of a unit show in its text.
    ///
    /// A record whose text the unit does not show, such as text after a single `$` that waits,
    /// gives no part.
    ///
    /// - Parameters:
    ///   - unit: The records and the source that the layout shows.
    ///   - text: The text of the layout.
    init(of unit: LayoutUnit, text: String) {
        self.text = Array(text.utf16)
        length = self.text.count
        let records = unit.block.records
        var formula: (end: Int, source: Range<Int>)?
        var end = 0
        var reach = Self.longestGap
        for (index, record) in records.enumerated() {
            let source = Int(record.start)..<Int(max(record.start, record.end))
            if let current = formula, index >= current.end {
                formula = nil
            }
            let shown: [UInt16]
            switch record.kind {
            case .text:
                shown = unit.source.units(from: record.start, to: record.end)
            case .replaced:
                shown = Array((record.strings.first ?? "").utf16)
            case .image:
                shown = [0xFFFC]
            case .thematicBreak:
                shown = [0x200B]
            case .math, .inlineMath:
                formula = (index + max(1, Int(record.size)), source)
                continue
            default:
                continue
            }
            guard !shown.isEmpty else {
                continue
            }
            guard let start = Self.offset(of: shown, in: self.text, from: end, reach: reach)
            else {
                reach += shown.count
                continue
            }
            let content = start..<min(length, start + shown.count)
            parts.append(
                Part(
                    start: end,
                    content: content,
                    source: formula?.source ?? source,
                    isVerbatim: formula == nil && record.kind == .text
                )
            )
            end = content.upperBound
            reach = Self.longestGap
        }
    }

    /// The offset in the source where the text ends, or `nil` when no record shows text.
    var sourceEnd: Int? {
        parts.last?.source.upperBound
    }

    /// Returns where the text starts that comes from an offset in the source or after it.
    ///
    /// - Parameter offset: The offset in the source.
    /// - Returns: A UTF-16 offset in the text, or `nil` when all of the text comes from before the
    ///   offset.
    func textOffset(from offset: Int) -> Int? {
        for part in parts where part.source.upperBound > offset {
            if part.source.lowerBound >= offset {
                return part.start
            }
            if part.isVerbatim {
                return min(
                    part.content.lowerBound + offset - part.source.lowerBound,
                    part.content.upperBound
                )
            }
        }
        return nil
    }

    /// Returns where the words start that come from an offset in the source or after it.
    ///
    /// A word ends at whitespace. A formula, an image and a list marker belong to one word. If the
    /// offset lies inside a word, the rest of that word counts as the first one.
    ///
    /// - Parameter offset: The offset in the source.
    /// - Returns: Offsets in the source, in order.
    func wordStarts(from offset: Int) -> [Int] {
        var starts: [Int] = []
        for part in parts where part.source.upperBound > offset {
            guard part.isVerbatim || part.source.lowerBound >= offset else {
                continue
            }
            let source = part.source.lowerBound
            let first = max(source, offset)
            let followsBreak =
                part.start < part.content.lowerBound || part.start == 0
                || Self.isWhitespace(text[part.start - 1])
            if starts.isEmpty || (followsBreak && first == source) {
                starts.append(first)
            }
            guard part.isVerbatim else {
                continue
            }
            let lower = part.content.lowerBound + first - source + 1
            for index in lower..<max(lower, part.content.upperBound)
            where Self.isWhitespace(text[index - 1]) && !Self.isWhitespace(text[index]) {
                starts.append(source + index - part.content.lowerBound)
            }
        }
        return starts
    }

    /// Finds a record's text in the unit's text, where any whitespace matches any other.
    ///
    /// The layout shows a line break of the source as a space, and leaves out the last one.
    private static func offset(
        of shown: [UInt16],
        in text: [UInt16],
        from start: Int,
        reach: Int
    ) -> Int? {
        (start..<min(text.count, start + reach)).first { offset in
            shown.indices.allSatisfy { index in
                let other = offset + index
                guard other < text.count else {
                    return isWhitespace(shown[index])
                }
                return shown[index] == text[other]
                    || (isWhitespace(shown[index]) && isWhitespace(text[other]))
            }
        }
    }

    private static func isWhitespace(_ unit: UInt16) -> Bool {
        switch unit {
        case 0x09, 0x0A, 0x0D, 0x20, 0x2028, 0x2029: true
        default: false
        }
    }
}
