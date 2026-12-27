import CRorkMarkdown
import CoreGraphics

/// Lines of a layout that lie one below the other, which are all lines of a block or those of one
/// cell in a table row.
struct LineStack: Sendable {
    /// The indices of the lines in the layout.
    let lines: Range<Int>

    /// The UTF-16 offsets of the text on the lines, which are equal for a cell without text.
    let text: Range<Int>

    /// Where the lines start and end down the layout, in points from its top.
    let heights: Range<CGFloat>

    /// Where the area that the lines fill starts and ends across the layout, in points.
    var columns: ClosedRange<CGFloat> = 0...0

    /// Finds lines by the heights that they hold.
    private var held = LineHeights(lineCount: 0) { _ in 0..<0 }

    /// Finds lines by the heights that they draw over.
    private var drawn = LineHeights(lineCount: 0) { _ in 0..<0 }

    /// Creates a stack that finds no line until ``readHeights(held:drawn:)``.
    ///
    /// - Parameters:
    ///   - lines: The indices of the lines in the layout.
    ///   - text: The UTF-16 offsets of the text on them.
    ///   - heights: Where the lines start and end down the layout, in points from its top.
    init(lines: Range<Int>, text: Range<Int>, heights: Range<CGFloat>) {
        self.lines = lines
        self.text = text
        self.heights = heights
    }

    /// Reads the heights of the lines.
    ///
    /// - Parameters:
    ///   - held: Returns the heights that the line at an index holds.
    ///   - drawn: Returns the heights that the line at an index draws over.
    mutating func readHeights(
        held: (Int) -> Range<CGFloat>,
        drawn: (Int) -> Range<CGFloat>
    ) {
        let first = lines.lowerBound
        self.held = LineHeights(lineCount: lines.count) { held(first + $0) }
        self.drawn = LineHeights(lineCount: lines.count) { drawn(first + $0) }
    }

    /// Finds the lines whose heights overlap a band.
    ///
    /// - Parameters:
    ///   - band: Distances in points from the top of the layout.
    ///   - held: The same as in ``readHeights(held:drawn:)``.
    /// - Returns: The run of indices from the first of these lines to the last.
    func lines(holding band: Range<CGFloat>, held: (Int) -> Range<CGFloat>) -> Range<Int> {
        let first = lines.lowerBound
        let found = self.held.lines(in: band) { held(first + $0) }
        return first + found.lowerBound..<first + found.upperBound
    }

    /// Finds the lines that draw into a band, with the layout's top at a height.
    ///
    /// - Parameters:
    ///   - band: Heights in the coordinates that `top` is in.
    ///   - top: The height of the layout's top.
    ///   - drawn: The same as in ``readHeights(held:drawn:)``.
    /// - Returns: The run of indices from the first of these lines to the last.
    func lines(
        drawingIn band: Range<CGFloat>,
        placedAt top: CGFloat,
        drawn: (Int) -> Range<CGFloat>
    ) -> Range<Int> {
        let first = lines.lowerBound
        let found = self.drawn.lines(in: band, placedAt: top) { drawn(first + $0) }
        return first + found.lowerBound..<first + found.upperBound
    }

    /// The bytes that the stack takes.
    var byteCount: Int {
        MemoryLayout<Self>.stride + held.byteCount + drawn.byteCount
    }
}
