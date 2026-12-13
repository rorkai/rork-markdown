package import SwiftUI

/// A run of one line of code that a highlighter colours.
package struct CodeColorRun: Hashable, Sendable {
    /// The UTF-16 offsets of the run in its line.
    package var range: Range<Int>

    package var color: Color
}

/// The colours that a highlighter gave the lines of one code block.
///
/// Line `n` of the block is line `n` of the text that the highlighter received, and its offsets
/// count the UTF-16 code units of that line as the block's layout shows it.
package struct CodeColors: Equatable, Sendable {
    /// The runs of each line that the highlighter saw, from the first line on.
    package private(set) var lines: [[CodeColorRun]] = []

    /// No colours.
    package init() {}

    /// Splits the runs of a highlighter into the lines of the code.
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
        for highlight in highlights {
            let lower = Self.utf16Offset(of: highlight.range.lowerBound, in: text)
            let upper = Self.utf16Offset(of: highlight.range.upperBound, in: text)
            guard lower < upper else {
                continue
            }
            var line = max(0, starts.partitioningIndex { $0 > lower } - 1)
            while line < lines.count, starts[line] < upper {
                let lineLength = lines[line].utf16.count
                let start = max(lower - starts[line], 0)
                let end = min(upper - starts[line], lineLength)
                if start < end {
                    runs[line].append(CodeColorRun(range: start..<end, color: highlight.color))
                }
                line += 1
            }
        }
        self.lines = runs
    }

    /// Returns the index of the first line whose runs differ from those of other colours, or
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

extension LayoutUnits {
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
    /// The time this takes grows with the last unit, not with the block, because every other unit
    /// holds ``linesPerUnit`` lines.
    package var codeLineCounts: (all: Int, ended: Int) {
        let last = self[count - 1]
        var ended = 0
        var isLastLineOpen = false
        for record in last.block.records.dropFirst() {
            let lastUnit: UInt16?
            switch record.kind {
            case .text:
                guard record.end > record.start else {
                    continue
                }
                lastUnit = last.source.unit(before: record.end)
            case .replaced:
                guard let text = record.strings.first, !text.isEmpty else {
                    continue
                }
                lastUnit = text.utf16.last
            default:
                continue
            }
            if lastUnit == 0x0A || lastUnit == 0x0D {
                ended += 1
                isLastLineOpen = false
            } else {
                isLastLineOpen = true
            }
        }
        let before = (count - 1) * Self.linesPerUnit
        return (before + ended + (isLastLineOpen ? 1 : 0), before + ended)
    }
}

extension LayoutUnit {
    /// Returns the lines of a code unit as its layout shows them.
    package func codeLines() -> [String] {
        var text = ""
        for record in block.records.dropFirst() {
            switch record.kind {
            case .text:
                text += source.text(from: record.start, to: record.end)
            case .replaced:
                text += record.strings.first ?? ""
            default:
                break
            }
        }
        return BlockText.lines(of: text)
    }
}
