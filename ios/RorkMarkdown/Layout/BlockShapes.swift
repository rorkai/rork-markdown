import UIKit

/// The box of a task list item.
struct TaskBox: Sendable {
    var frame: CGRect
    var isChecked: Bool

    /// The index of the box's line.
    var line: Int

    var style: TaskBoxStyle

    /// The rectangles that draw the box and, if its task is done, its check mark.
    var rectangles: [TextRectangle] { style.rectangles(in: frame, isChecked: isChecked) }
}

/// What a block draws beside its text, which are the rules of quotes and thematic breaks and the
/// boxes of tasks.
struct BlockShapes: Sendable {
    /// The rules beside quotes and those that draw thematic breaks.
    private(set) var rules: [TextRectangle] = []

    /// The indices in ``rules`` of the rules on each line, or no entries without any rule.
    private(set) var rulesByLine: [[Int]] = []

    /// The task boxes in the order of their lines.
    var taskBoxes: [TaskBox] = []

    /// The colors of the rules and the task boxes.
    var colors: [UIColor] { rules.map(\.color) + taskBoxes.flatMap(\.style.colors) }

    /// Adds a rule.
    ///
    /// - Parameters:
    ///   - rule: The rule, in the block's coordinates.
    ///   - lines: The indices of the lines that the rule lies beside or on.
    ///   - lineCount: The number of lines in the block.
    mutating func add(_ rule: TextRectangle, onLines lines: ClosedRange<Int>, of lineCount: Int) {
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

    /// Returns the indices in ``taskBoxes`` of the boxes on some of the block's lines.
    func taskBoxIndices(lines range: Range<Int>) -> Range<Int> {
        let start = taskBoxes.partitioningIndex { $0.line >= range.lowerBound }
        let end = taskBoxes.partitioningIndex { $0.line >= range.upperBound }
        return start..<end
    }

    /// Returns the rectangles that draw the task boxes on some of the block's lines, with the
    /// check mark of a checked box after it.
    func taskBoxRectangles(lines range: Range<Int>) -> [TextRectangle] {
        taskBoxes[taskBoxIndices(lines: range)].flatMap(\.rectangles)
    }

    /// Returns the rules on some of the block's lines, then the task boxes on them.
    func rectangles(lines range: Range<Int>) -> [TextRectangle] {
        ruleIndices(lines: range).map { rules[$0] } + taskBoxRectangles(lines: range)
    }
}
