import UIKit

/// The marker of a list item that draws as a shape, which is a task's box or a bullet.
struct ListMarker: Sendable {
    /// The frame of the marker in the block's coordinates.
    var frame: CGRect

    /// The index of the marker's line.
    var line: Int

    /// The rectangles that draw the marker, which are a bullet, or a box and the check mark of a
    /// done task.
    var rectangles: [TextRectangle]
}

/// What a block draws beside its text, which are the rules of quotes and thematic breaks, the boxes
/// of tasks and the bullets of lists.
struct BlockShapes: Sendable {
    /// The rules beside quotes and those that draw thematic breaks.
    private(set) var rules: [TextRectangle] = []

    /// The indices in ``rules`` of the rules on each line, or no entries without any rule.
    private(set) var rulesByLine: [[Int]] = []

    /// The task boxes and bullets in the order of their lines.
    var listMarkers: [ListMarker] = []

    /// The colors of the rules, the task boxes and the bullets.
    var colors: [UIColor] {
        rules.map(\.color) + listMarkers.flatMap { $0.rectangles.map(\.color) }
    }

    /// Adds a rule, unless it is empty.
    ///
    /// - Parameters:
    ///   - rule: The rule, in the block's coordinates.
    ///   - lines: The indices of the lines that the rule lies beside or on.
    ///   - lineCount: The number of lines in the block.
    mutating func add(_ rule: TextRectangle, onLines lines: ClosedRange<Int>, of lineCount: Int) {
        guard !rule.frame.isEmpty else {
            return
        }
        if rulesByLine.isEmpty {
            rulesByLine = Array(repeating: [], count: lineCount)
        }
        for line in lines {
            rulesByLine[line].append(rules.count)
        }
        rules.append(rule)
    }

    /// Returns the indices in ``rules`` of the rules on some of the block's lines, in rising
    /// order.
    func ruleIndices(lines range: Range<Int>) -> [Int] {
        var indices: Set<Int> = []
        for line in range.clamped(to: rulesByLine.indices) {
            indices.formUnion(rulesByLine[line])
        }
        return indices.sorted()
    }

    /// Returns the indices in ``listMarkers`` of the markers on some of the block's lines.
    func listMarkerIndices(lines range: Range<Int>) -> Range<Int> {
        let start = listMarkers.partitioningIndex { $0.line >= range.lowerBound }
        let end = listMarkers.partitioningIndex { $0.line >= range.upperBound }
        return start..<end
    }

    /// Returns the rectangles that draw the task boxes and bullets on some of the block's lines,
    /// with the check mark of a checked box after it.
    func listMarkerRectangles(lines range: Range<Int>) -> [TextRectangle] {
        listMarkers[listMarkerIndices(lines: range)].flatMap(\.rectangles)
    }

    /// Returns the rules on some of the block's lines, then the task boxes and bullets on them.
    func rectangles(lines range: Range<Int>) -> [TextRectangle] {
        ruleIndices(lines: range).map { rules[$0] } + listMarkerRectangles(lines: range)
    }
}
