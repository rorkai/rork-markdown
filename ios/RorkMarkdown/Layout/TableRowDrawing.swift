package import UIKit

/// Where a table row puts the lines of a cell.
struct TableCellPlacement: Sendable {
    /// The index in the row of the cell's first line.
    let firstLine: Int

    /// The place in the row where the text of the column starts and the cell's layout has its
    /// top.
    let origin: CGPoint

    /// The width of the column's text.
    let width: CGFloat

    /// How far the row moves each line to the right, or to the left when the distance is
    /// negative.
    let shifts: [CGFloat]

    /// Returns the lines of the cell among some lines of the row, in the cell's indices.
    func local(lines range: Range<Int>) -> Range<Int> {
        let range = range.clamped(to: firstLine..<firstLine + shifts.count)
        return (range.lowerBound - firstLine)..<(range.upperBound - firstLine)
    }

    func local(heights: Range<CGFloat>) -> Range<CGFloat> {
        (heights.lowerBound - origin.y)..<(heights.upperBound - origin.y)
    }

    /// Returns a horizontal place in the row, moved to the nearer edge of the column's text when
    /// it lies outside.
    ///
    /// White space at the end of a line can reach past the edges, because a column aligns only
    /// the text before it.
    func movedIntoColumn(_ x: CGFloat) -> CGFloat {
        min(max(origin.x, x), origin.x + width)
    }

    /// Returns a rectangle of the row, cut off at the edges of the column's text.
    func cutOffAtColumn(_ rect: CGRect) -> CGRect {
        let left = movedIntoColumn(rect.minX)
        let right = max(left, movedIntoColumn(rect.maxX))
        return CGRect(x: left, y: rect.minY, width: right - left, height: rect.height)
    }

    /// Calls a closure with some of the cell's lines, split where lines beside each other move by
    /// different distances.
    ///
    /// The closure gets the indices of the lines and the place in the row of the layout's
    /// top-left corner for those lines.
    func forEachPart(
        lines: Range<Int>,
        _ body: (_ lines: Range<Int>, _ origin: CGPoint) -> Void
    ) {
        var start = lines.lowerBound
        while start < lines.upperBound {
            let shift = shifts[start]
            let end = lines[start...].first { shifts[$0] != shift } ?? lines.upperBound
            body(start..<end, CGPoint(x: origin.x + shift, y: origin.y))
            start = end
        }
    }

    /// Returns the glyphs of some of the cell's lines in the coordinates of the row.
    ///
    /// - Parameters:
    ///   - lines: The indices of the lines in the cell.
    ///   - collect: Returns the glyphs of some lines in the coordinates of the cell's layout.
    /// - Returns: The runs in the order of the lines.
    func glyphRuns(
        lines: Range<Int>,
        from collect: (_ lines: Range<Int>) -> [GlyphRun]
    ) -> [GlyphRun] {
        var runs: [GlyphRun] = []
        forEachPart(lines: lines) { lines, origin in
            runs += collect(lines).map { $0.offsetBy(dx: origin.x, dy: origin.y) }
        }
        return runs
    }

    /// Returns the rectangles of some of the cell's lines in the coordinates of the row, where
    /// the background of text ends at the edges of the column's text.
    ///
    /// - Parameters:
    ///   - lines: The indices of the lines in the cell.
    ///   - collect: Returns the rectangles of some lines in the coordinates of the cell's layout.
    /// - Returns: The rectangles in the order of the lines.
    func rectangles(
        lines: Range<Int>,
        from collect: (_ lines: Range<Int>) -> [TextRectangle]
    ) -> [TextRectangle] {
        var rectangles: [TextRectangle] = []
        forEachPart(lines: lines) { lines, origin in
            rectangles += collect(lines).map { rectangle in
                var rectangle = rectangle
                rectangle.frame = rectangle.frame.offsetBy(dx: origin.x, dy: origin.y)
                if rectangle.kind == .background {
                    rectangle.frame = cutOffAtColumn(rectangle.frame)
                }
                return rectangle
            }
        }
        return rectangles
    }
}

/// A cell of a table row, which knows where the row puts its lines.
protocol PlacedTableCell {
    var placement: TableCellPlacement { get }
}

extension Array where Element: PlacedTableCell {
    /// Calls a closure with each cell that has some of the row's lines, and with a run of these
    /// lines in the indices of the cell.
    ///
    /// The array holds the row's cells in the order of their columns.
    func forEachCell(
        lines: RangeSet<Int>,
        _ body: (_ cell: Element, _ lines: Range<Int>) -> Void
    ) {
        for range in lines.ranges {
            let next = partitioningIndex { $0.placement.firstLine > range.lowerBound }
            for cell in self[Swift.max(0, next - 1)...] {
                guard cell.placement.firstLine < range.upperBound else {
                    break
                }
                let lines = cell.placement.local(lines: range)
                if !lines.isEmpty {
                    body(cell, lines)
                }
            }
        }
    }
}

/// What a table row draws besides its cells, which are the background of the header row, the line
/// above any other row and the lines between the columns.
struct TableRowShapes: Sendable {
    let columns: TableColumns

    /// The height of the row in points.
    let height: CGFloat

    /// The color behind the cells, or `nil` for none.
    let background: UIColor?

    let borderColor: UIColor
    let borderWidth: CGFloat

    /// Whether the row draws a line above itself.
    let hasLineAbove: Bool

    /// The rectangle that the columns cover in the row.
    var box: CGRect {
        CGRect(
            x: columns.extent.lowerBound,
            y: 0,
            width: columns.extent.upperBound - columns.extent.lowerBound,
            height: height
        )
    }

    /// The colors of the shapes.
    var colors: [UIColor] { [background, borderColor].compactMap(\.self) }

    /// Returns the shapes in a part of the row's width, in the width and the color of the table's
    /// border.
    ///
    /// A line lies at the top of its row and at the left of its column, so the last row to arrive
    /// has no line below it. Two lines never overlap, and neither do a line and the border at the
    /// top or the sides of the table, because a translucent color would be darker there. The row
    /// makes the lines whenever it draws, because a row can have far more columns than cells, and
    /// lines that every row kept would take more memory than the text.
    func rectangles(from left: CGFloat, to right: CGFloat) -> [TextRectangle] {
        let box = box
        var shapes: [TextRectangle] = []
        if let background {
            shapes.append(TextRectangle(kind: .background, frame: box, color: background))
        }
        guard borderWidth > 0 else {
            return shapes
        }
        if hasLineAbove {
            shapes.append(
                TextRectangle(
                    kind: .rule,
                    frame: CGRect(
                        x: box.minX + borderWidth,
                        y: 0,
                        width: max(0, box.width - 2 * borderWidth),
                        height: borderWidth
                    ),
                    color: borderColor
                )
            )
        }
        let start = columns.isRightToLeft ? columns.widths.count - 1 : 0
        for column in columns.columns(startingBetween: left - borderWidth, and: right)
        where column != start {
            let x = columns.textEdge(ofColumn: column) - columns.padding.left
            shapes.append(
                TextRectangle(
                    kind: .rule,
                    frame: CGRect(
                        x: x,
                        y: borderWidth,
                        width: borderWidth,
                        height: max(0, height - borderWidth)
                    ),
                    color: borderColor
                )
            )
        }
        return shapes
    }
}

/// What a ``TableRowLayout`` draws, which any thread can read.
struct TableRowDrawing: UnitDrawing {
    struct Cell: PlacedTableCell {
        let placement: TableCellPlacement
        let drawing: any UnitDrawing
    }

    /// The cells in the order of their columns.
    let cells: [Cell]

    let shapes: TableRowShapes

    /// The number of lines in all cells.
    let lineCount: Int

    var colors: [UIColor] {
        var found = ColorObjects()
        found.insert(contentsOf: shapes.colors)
        for cell in cells {
            found.insert(contentsOf: cell.drawing.colors)
        }
        return found.colors
    }

    func glyphRuns(lines: RangeSet<Int>, drawingIn heights: Range<CGFloat>) -> [GlyphRun] {
        var runs: [GlyphRun] = []
        cells.forEachCell(lines: lines) { cell, lines in
            let heights = cell.placement.local(heights: heights)
            runs += cell.placement.glyphRuns(lines: lines) {
                cell.drawing.glyphRuns(lines: RangeSet($0), drawingIn: heights)
            }
        }
        return runs
    }

    func rectangles(
        lines: RangeSet<Int>,
        drawingIn heights: Range<CGFloat>,
        scale: CGFloat
    ) -> [TextRectangle] {
        guard !lines.intersection(RangeSet(0..<lineCount)).isEmpty else {
            return []
        }
        var rectangles = shapes.rectangles(from: -.infinity, to: .infinity)
        cells.forEachCell(lines: lines) { cell, lines in
            let heights = cell.placement.local(heights: heights)
            rectangles += cell.placement.rectangles(lines: lines) {
                cell.drawing.rectangles(
                    lines: RangeSet($0),
                    drawingIn: heights,
                    scale: scale
                )
            }
        }
        return rectangles
    }
}
