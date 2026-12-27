package import SwiftUI

/// A run of one line of code that a highlighter colors.
package struct CodeColorRun: Hashable, Sendable {
    /// The UTF-16 offsets of the run in its line.
    package var range: Range<Int>

    package var color: Color
}

/// The colors that a highlighter gave the lines of one code block.
///
/// Line `n` of the block is line `n` of the text that the highlighter received, and its offsets
/// count the UTF-16 code units of that line as the block's layout shows it.
package struct CodeColors: Equatable, Sendable {
    /// The runs of each line that the highlighter saw, from the first line on.
    package private(set) var lines: [[CodeColorRun]] = []

    /// No colors.
    package init() {}

    /// Splits the runs of a highlighter into the lines of the code.
    ///
    /// Where runs overlap, only the later run keeps the overlapping part, so the number of runs
    /// grows with the number of highlights and lines, not with how far the highlights overlap.
    ///
    /// - Parameters:
    ///   - highlights: The runs, in the highlighter's order. A run that reaches outside the text
    ///     is cut to it, and a run that spans lines becomes one run on each.
    ///   - lines: The lines of the code. The highlighter received them joined by line feeds.
    ///   - text: The text that the highlighter received.
    package init(_ highlights: [MarkdownCodeHighlight], lines: [String], text: String) {
        var starts: [Int] = []
        starts.reserveCapacity(lines.count)
        var offset = 0
        for line in lines {
            starts.append(offset)
            offset += line.utf16.count + 1
        }
        var runs = Array(repeating: [CodeColorRun](), count: lines.count)
        for part in Self.visibleParts(of: highlights, in: text) {
            var line = max(0, starts.partitioningIndex { $0 > part.range.lowerBound } - 1)
            while line < lines.count, starts[line] < part.range.upperBound {
                let lineLength = lines[line].utf16.count
                let start = max(part.range.lowerBound - starts[line], 0)
                let end = min(part.range.upperBound - starts[line], lineLength)
                if start < end {
                    runs[line].append(CodeColorRun(range: start..<end, color: part.color))
                }
                line += 1
            }
        }
        self.lines = runs
    }

    /// Returns the parts of the text that each highlight colors once later highlights cover
    /// earlier ones.
    ///
    /// - Parameters:
    ///   - highlights: The runs, in the highlighter's order.
    ///   - text: The text that the highlighter received.
    /// - Returns: The parts as UTF-16 offsets in the text, from its start on. No two parts
    ///   overlap, and there are at most twice as many parts as highlights.
    private static func visibleParts(
        of highlights: [MarkdownCodeHighlight],
        in text: String
    ) -> [(range: Range<Int>, color: Color)] {
        var boundaries: [(offset: Int, highlight: Int)] = []
        boundaries.reserveCapacity(highlights.count * 2)
        var ranges: [Range<Int>] = []
        ranges.reserveCapacity(highlights.count)
        for highlight in highlights {
            let lower = utf16Offset(of: highlight.range.lowerBound, in: text)
            let upper = utf16Offset(of: highlight.range.upperBound, in: text)
            ranges.append(lower..<max(lower, upper))
            if lower < upper {
                boundaries.append((lower, ranges.count - 1))
                boundaries.append((upper, ranges.count - 1))
            }
        }
        boundaries.sort { $0.offset < $1.offset }
        var parts: [(range: Range<Int>, color: Color)] = []
        var active = MaximumHeap()
        var shown: Int?
        var shownSince = 0
        var index = 0
        while index < boundaries.count {
            let offset = boundaries[index].offset
            while index < boundaries.count, boundaries[index].offset == offset {
                let highlight = boundaries[index].highlight
                if ranges[highlight].lowerBound == offset {
                    active.insert(highlight)
                }
                index += 1
            }
            while let top = active.maximum, ranges[top].upperBound <= offset {
                active.removeMaximum()
            }
            let next = active.maximum
            guard next != shown else {
                continue
            }
            if let shown, shownSince < offset {
                parts.append((shownSince..<offset, highlights[shown].color))
            }
            shown = next
            shownSince = offset
        }
        return parts
    }

    /// Whether a line has a run.
    package var hasRuns: Bool {
        lines.contains { !$0.isEmpty }
    }

    /// The memory in bytes that the runs take, without what their color values refer to.
    package var byteCount: Int {
        let arrayHeader = 32
        return lines.reduce(arrayHeader + lines.capacity * MemoryLayout<[CodeColorRun]>.stride) {
            $1.isEmpty
                ? $0 : $0 + arrayHeader + $1.capacity * MemoryLayout<CodeColorRun>.stride
        }
    }

    /// Returns the index of the first line whose runs differ from those of other colors, or
    /// `nil` if every line has the same runs.
    ///
    /// A line that only one of the two has differs unless it has no runs.
    package func firstDifference(from other: CodeColors) -> Int? {
        let count = max(lines.count, other.lines.count)
        for line in 0..<count where (lines[safe: line] ?? []) != (other.lines[safe: line] ?? []) {
            return line
        }
        return nil
    }

    private static func utf16Offset(of index: String.Index, in text: String) -> Int {
        let utf16 = text.utf16
        guard index >= utf16.startIndex else {
            return 0
        }
        guard index <= utf16.endIndex else {
            return utf16.count
        }
        return utf16.distance(from: utf16.startIndex, to: index)
    }
}

/// A binary heap of highlight indexes that returns the largest first.
private struct MaximumHeap {
    private var indexes: [Int] = []

    /// The largest index, or `nil` if the heap is empty.
    var maximum: Int? {
        indexes.first
    }

    /// Adds an index.
    mutating func insert(_ index: Int) {
        indexes.append(index)
        var child = indexes.count - 1
        while child > 0 {
            let parent = (child - 1) / 2
            guard indexes[parent] < indexes[child] else {
                break
            }
            indexes.swapAt(parent, child)
            child = parent
        }
    }

    /// Removes the largest index.
    mutating func removeMaximum() {
        guard !indexes.isEmpty else {
            return
        }
        indexes.swapAt(0, indexes.count - 1)
        indexes.removeLast()
        var parent = 0
        while true {
            let left = 2 * parent + 1
            let right = left + 1
            var largest = parent
            if left < indexes.count, indexes[left] > indexes[largest] {
                largest = left
            }
            if right < indexes.count, indexes[right] > indexes[largest] {
                largest = right
            }
            guard largest != parent else {
                return
            }
            indexes.swapAt(parent, largest)
            parent = largest
        }
    }
}

/// The size of a code block, which tells most blocks apart without reading their text.
package struct CodeSize: Hashable, Sendable {
    /// The number of lines, including a last line without a line break.
    package let lineCount: Int

    /// The number of UTF-16 code units in the lines, with their line breaks.
    package let length: Int

    package init(lineCount: Int, length: Int) {
        self.lineCount = lineCount
        self.length = length
    }
}

extension TextElements {
    /// The language that the info string of a code block names, or `nil` for another block or a
    /// code block without one.
    ///
    /// It is the first word of the info string.
    package var codeLanguage: String? {
        guard rootKind == .code, let info = codeInfoString else {
            return nil
        }
        let word = info.prefix { !$0.isWhitespace }
        return word.isEmpty ? nil : String(word)
    }

    /// The number of lines of a code block, and the number of them that end with a line break.
    ///
    /// The time this takes grows with the last element, not with the block, because every other
    /// element holds ``linesPerElement`` lines.
    package var codeLineCounts: (all: Int, ended: Int) {
        let last = self[count - 1]
        var ended = 0
        var isLastLineOpen = false
        for record in last.records.dropFirst() {
            guard let lastCodeUnit = last.lastCodeUnit(of: record) else {
                continue
            }
            if lastCodeUnit == 0x0A || lastCodeUnit == 0x0D {
                ended += 1
                isLastLineOpen = false
            } else {
                isLastLineOpen = true
            }
        }
        let before = (count - 1) * Self.linesPerElement
        return (before + ended + (isLastLineOpen ? 1 : 0), before + ended)
    }

    /// The size of a code block, which is the same for every block with the same source.
    ///
    /// It reads no text, so the time it takes grows with the lines of the block and not with their
    /// lengths.
    package var codeSize: CodeSize {
        var length = 0
        for index in 0..<count {
            for record in self[index].records.dropFirst() {
                length += self[index].codeLength(of: record)
            }
        }
        return CodeSize(lineCount: codeLineCounts.all, length: length)
    }

    /// Returns the index of the line of a code block that holds one of its records.
    ///
    /// A change from the record on leaves the lines before this one as they are. The time this
    /// takes grows with the records of one element, because every element before it holds
    /// ``linesPerElement`` lines.
    ///
    /// - Parameter record: The index of the record in the whole block.
    /// - Returns: The index of the line, or the number of lines that end with a line break if the
    ///   index is past the last record.
    package func codeLine(holding record: Int) -> Int {
        guard record > 0 else {
            return 0
        }
        let index = element(holding: record)
        let element = self[index]
        let firstChild = element.children == nil ? element.firstRecord + 1 : element.firstRecord
        var line = index * Self.linesPerElement
        for (offset, child) in element.records.dropFirst().enumerated() {
            guard firstChild + offset < record else {
                break
            }
            if let lastCodeUnit = element.lastCodeUnit(of: child),
                lastCodeUnit == 0x0A || lastCodeUnit == 0x0D
            {
                line += 1
            }
        }
        return line
    }

    /// Returns a run of the lines of a code block as its layout shows them.
    ///
    /// It reads only the elements that hold the lines.
    ///
    /// - Parameter lines: The indexes of the lines.
    /// - Returns: The lines in order, without the indexes past the last line.
    package func codeLines(_ lines: Range<Int>) -> [String] {
        guard !lines.isEmpty else {
            return []
        }
        var result: [String] = []
        var index = lines.lowerBound / Self.linesPerElement
        while index < count, index * Self.linesPerElement < lines.upperBound {
            let first = index * Self.linesPerElement
            let elementLines = self[index].codeLines()
            let low = max(lines.lowerBound - first, 0)
            let high = min(lines.upperBound - first, elementLines.count)
            if low < high {
                result.append(contentsOf: elementLines[low..<high])
            }
            index += 1
        }
        return result
    }
}

extension TextElements {
    /// Returns the code of a code block after a place in it, with its line endings as the source
    /// writes them.
    ///
    /// The time this takes grows with the code after the place, not with the block.
    ///
    /// - Parameter location: The end of the code that the caller already has, or
    ///   ``CodeLocation/start``.
    /// - Returns: The code after the place and the place where it ends, or `nil` if the segment
    ///   that holds the place is gone or no longer starts where it did.
    package func code(after location: CodeLocation) -> (text: String, end: CodeLocation)? {
        guard location.element < count else {
            return nil
        }
        var text = ""
        var end = location
        var firstRecord = location.record
        var offset = location.offset
        if let start = location.recordStart {
            let records = self[location.element].records
            guard location.record < records.count, records[location.record].start == start,
                self[location.element].codeLength(of: records[location.record]) >= location.offset
            else {
                return nil
            }
        }
        for index in location.element..<count {
            let element = self[index]
            let records = element.records
            for position in firstRecord..<max(firstRecord, records.count) {
                let record = records[position]
                switch record.kind {
                case .text:
                    text += element.text(from: record.start + UInt32(offset), to: record.end)
                case .replaced:
                    let units = records.string(of: record).utf16.dropFirst(offset)
                    text += String(decoding: units, as: UTF16.self)
                default:
                    continue
                }
                end = CodeLocation(
                    element: index,
                    record: position,
                    recordStart: record.start,
                    offset: element.codeLength(of: record)
                )
                offset = 0
            }
            firstRecord = 1
            offset = 0
        }
        return (text, end)
    }
}

/// A place in the code of a code block, after some UTF-16 code units of one of its segments.
package struct CodeLocation: Equatable, Sendable {
    /// The place before the first segment of a block.
    package static let start = CodeLocation(element: 0, record: 1, recordStart: nil, offset: 0)

    /// The index of the element that holds the segment.
    let element: Int

    /// The index of the segment among the records of the element, where the element's root is 0.
    let record: Int

    /// The offset in the document where the segment starts, or `nil` before the first segment.
    let recordStart: UInt32?

    /// The number of the segment's UTF-16 code units before the place.
    let offset: Int
}

extension TextElement {
    /// Returns the number of UTF-16 code units of code that a segment of a code block shows.
    fileprivate func codeLength(of record: ElementRecord) -> Int {
        switch record.kind {
        case .text:
            Int(record.end - min(record.start, record.end))
        case .replaced:
            string(at: record.values[0]).utf16.count
        default:
            0
        }
    }

    /// Returns the lines of a code unit as its layout shows them.
    package func codeLines() -> [String] {
        records.text(in: 1..<max(1, records.count)).lines
    }

    /// Returns the last UTF-16 code unit of a record of a code unit, or `nil` if the record shows
    /// no text.
    fileprivate func lastCodeUnit(of record: ElementRecord) -> UInt16? {
        switch record.kind {
        case .text:
            record.end > record.start ? codeUnit(before: record.end) : nil
        case .replaced:
            string(at: record.values[0]).utf16.last
        default:
            nil
        }
    }
}

/// The language and a run of lines of a code block, kept to tell whether a change to the block
/// altered them.
package struct CodeExcerpt: Sendable {
    private let language: String?
    private let lines: Range<Int>
    private let text: [String]

    /// Copies the language and a run of lines of a code block.
    ///
    /// - Parameters:
    ///   - block: The code block.
    ///   - lines: The indexes of the lines to copy.
    package init(of block: TextElements, lines: Range<Int>) {
        language = block.codeLanguage
        self.lines = lines
        text = block.codeLines(lines)
    }

    /// Copies the language and all lines of a code block.
    init(of block: TextElements) {
        self.init(of: block, lines: 0..<block.codeLineCounts.all)
    }

    /// Returns whether a block is code with the same language and the same lines, and no lines
    /// after them.
    func isAll(of block: TextElements) -> Bool {
        matches(block) && block.codeLineCounts.all == lines.upperBound
    }

    /// Returns whether a block is code with the same language and the same lines.
    ///
    /// The comparison reads Unicode scalars, so text that only looks the same, such as "é" and
    /// "e" followed by a combining accent, counts as changed.
    package func matches(_ block: TextElements) -> Bool {
        guard block.rootKind == .code, Self.sameScalars(language, block.codeLanguage) else {
            return false
        }
        let other = block.codeLines(lines)
        return other.count == text.count
            && zip(other, text).allSatisfy { Self.sameScalars($0, $1) }
    }

    private static func sameScalars(_ lhs: String?, _ rhs: String?) -> Bool {
        guard let lhs, let rhs else {
            return lhs == nil && rhs == nil
        }
        return lhs.unicodeScalars.elementsEqual(rhs.unicodeScalars)
    }
}
