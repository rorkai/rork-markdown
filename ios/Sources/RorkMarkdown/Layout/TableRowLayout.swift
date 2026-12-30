package import UIKit

/// One row of a table, whose cells lie side by side in the table's columns.
///
/// The text of the row holds the text of its cells in the order of the source, with a tab between
/// two cells. The core lays out all cells at once and puts each line where the alignment of its
/// column wants it. The first lines of all cells share a baseline. The row passes a question about
/// a place or an offset on to the lines of the cell that holds it.
///
/// The row also draws the background of the header row, the line above any other row and the lines
/// between the columns. Whichever of its lines are drawn, it draws them over its whole height.
///
/// Lines count in the order of the text, so the lines of the second cell follow those of the first
/// one although they lie beside them. An empty cell has one line without text.
package final class TableRowLayout: LayoutFragment {
    /// The lines of all cells.
    let block: CoreBlockLayout

    /// The lines of each cell with its text and its column.
    private var cells: [LineStack] { block.stacks }

    private let shapes: TableRowShapes

    /// The columns of the table that the cells lie in.
    package let columns: TableColumns

    package let links: [LinkArea]
    package let drawingBounds: CGRect

    /// The height in points of the tallest cell with its padding, or the least height that the row
    /// was laid out with.
    ///
    /// It holds the ink of all cells, so the backgrounds and the lines of two rows meet.
    package let height: CGFloat

    /// Always 0, because the padding of the cells sets the rows apart.
    package let leadingSpacing: CGFloat = 0

    package let thematicBreakParagraphs: Set<Int> = []
    package let tasks: [TaskBoxSpan] = []
    package let taskBoxes: [TaskBox] = []
    package let headings: [HeadingSpan] = []
    package let listItemStarts: [ListItemStart] = []
    package let quotedText: [QuotedText] = []

    package var text: String { block.text }
    package var textLength: Int { block.textLength }
    package var lines: LineFragments { block.lines }
    package var formulas: [FormulaAttachment] { block.formulas }
    package var verticalInkExtent: ClosedRange<CGFloat>? { 0...height }
    package var advance: CGFloat { height }
    package var contentWidth: CGFloat { columns.extent.upperBound }
    package var widestGlyphInk: CGFloat { block.widestGlyphInk }
    package var retainedBytes: Int { block.retainedBytes }

    /// Creates a row from the lines of its cells.
    ///
    /// - Parameters:
    ///   - block: The lines that the core placed in the columns, or an empty layout for a row that
    ///     the core refuses.
    ///   - columns: The table's columns, at least one for each cell.
    ///   - style: The look of the table.
    ///   - isHeader: Whether the row is the header row.
    ///   - height: The height of the row in points.
    init(
        block: CoreBlockLayout,
        columns: TableColumns,
        style: TableStyle,
        isHeader: Bool,
        height: CGFloat
    ) {
        self.block = block
        self.columns = columns
        self.height = height
        links = block.links.filter { link in
            let next = block.stacks.partitioningIndex { $0.text.lowerBound > link.range.lowerBound }
            let cell = block.stacks[safe: next - 1]?.text ?? 0..<0
            return cell.count > 1
                || !Self.shownText(of: block.copiedText(in: cell) ?? "").isEmpty
        }
        shapes = TableRowShapes(
            columns: columns,
            height: height,
            background: isHeader ? style.headerBackground : nil,
            borderColor: style.card.borderColor,
            borderWidth: style.card.borderWidth,
            hasLineAbove: !isHeader
        )
        drawingBounds = shapes.box.union(block.drawingBounds)
    }

    /// Does what the first draw would do, so that the thread that draws the row does not have to.
    package func prepareForDrawing() {
        block.prepareForDrawing()
    }

    package var horizontalInkExtent: ClosedRange<CGFloat>? {
        let ink = block.horizontalInkExtent
        let left = min(columns.extent.lowerBound, ink?.lowerBound ?? .infinity)
        return left...max(columns.extent.upperBound, ink?.upperBound ?? -.infinity)
    }

    /// Returns the index of the cell that holds an offset, where the offset of a tab lies in the
    /// cell before it.
    private func column(at offset: Int) -> Int {
        max(0, cells.partitioningIndex { $0.text.lowerBound > offset } - 1)
    }

    /// Returns the cell that holds an offset, or `nil` for a row without cells.
    private func cell(at offset: Int) -> LineStack? {
        cells[safe: column(at: offset)]
    }

    /// Returns whether a range of ``text`` reaches from one cell into another.
    func spansCells(_ range: Range<Int>) -> Bool {
        column(at: range.lowerBound) != column(at: range.upperBound)
    }

    private func cell(ofLine line: Int) -> LineStack? {
        cells[safe: max(0, cells.partitioningIndex { $0.lines.lowerBound > line } - 1)]
    }

    private func cell(nearestTo x: CGFloat) -> LineStack? {
        cells[safe: columns.column(nearestTo: x, among: cells.count)]
    }

    /// The number of cells, which is at most the number of the table's columns.
    package var cellCount: Int { cells.count }

    /// Returns the text of a cell with each formula as its source, which is empty for a cell
    /// without text.
    private func text(ofColumn column: Int) -> String {
        Self.shownText(of: block.copiedText(in: cells[column].text) ?? "")
    }

    /// Returns the UTF-16 offsets of a cell in ``text``.
    ///
    /// The range of a cell without text is empty, or holds the zero-width space of the cell when it
    /// is the only one of the row.
    func textRange(ofColumn column: Int) -> Range<Int> {
        cells[column].text
    }

    /// Returns what a reader sees of a cell's text, which is a zero-width space in a cell without
    /// text.
    static func shownText(of text: String) -> String {
        text == "\u{200B}" ? "" : text
    }

    /// Returns the box of a cell with its padding, in the coordinates of the row.
    package func frame(ofColumn column: Int) -> CGRect {
        let padding = columns.padding
        return CGRect(
            x: columns.textEdge(ofColumn: column) - padding.left,
            y: 0,
            width: padding.left + columns.widths[column] + padding.right,
            height: height
        )
    }

    /// Returns the links of a cell that have text to show.
    package func links(ofColumn column: Int) -> [LinkArea] {
        let first = links.partitioningIndex { $0.range.lowerBound >= cells[column].text.lowerBound }
        let end =
            column + 1 < cells.count
            ? links.partitioningIndex { $0.range.lowerBound >= cells[column + 1].text.lowerBound }
            : links.count
        return links[first..<end].filter { !$0.frames.isEmpty }
    }

    /// Returns the link whose text is the whole text of a cell, or `nil` for any other cell.
    package func link(fillingColumn column: Int) -> LinkArea? {
        let links = links(ofColumn: column)
        return links.count == 1 && links[0].text == text(ofColumn: column) ? links[0] : nil
    }

    package func top(ofLines range: Range<Int>) -> CGFloat { 0 }

    package func bottom(ofLines range: Range<Int>) -> CGFloat { height }

    /// Returns the lines of each cell whose text draws into a band of heights, with the row's top at
    /// a height.
    ///
    /// A band that meets the row but none of its text gets the first line, so that the row draws
    /// its background and its lines there.
    package func lineIndices(
        drawingIn heights: Range<CGFloat>,
        placedAt top: CGFloat
    ) -> RangeSet<Int> {
        var found = block.lineIndices(drawingIn: heights, placedAt: top)
        if found.isEmpty, top < heights.upperBound, top + height > heights.lowerBound {
            found.insert(contentsOf: 0..<min(1, lines.count))
        }
        return found
    }

    /// Returns the offset of the caret position nearest to a point, in the column nearest to it.
    package func offset(closestTo point: CGPoint) -> Int {
        guard let cell = cell(nearestTo: point.x), let line = block.heldLine(at: point.y, of: cell)
        else {
            return 0
        }
        let offset = block.offset(closestTo: point, foundOnLine: line)
        return self.offset(offset, orLastOffsetOnLine: line, of: cell, closestTo: point.x)
    }

    /// Returns an offset of a cell, or the last one on its line when ``caretRect(at:)`` moves the
    /// caret there to the edge of the column and so closer to a horizontal place.
    ///
    /// The end of a line that wraps is also the start of the next line, where its caret stands. Such
    /// an offset stays as it is.
    private func offset(
        _ offset: Int,
        orLastOffsetOnLine line: Int,
        of cell: LineStack,
        closestTo x: CGFloat
    ) -> Int {
        let caret = cell.movedIntoColumn(block.caretRect(at: offset).midX)
        let edges = [cell.columns.lowerBound, cell.columns.upperBound].filter {
            abs($0 - x) < abs(caret - x)
        }
        guard !edges.isEmpty, block.line(ofCaretAt: offset) == line else {
            return offset
        }
        var last = cell.text.upperBound
        if line + 1 < cell.lines.upperBound {
            last = min(last, block.start(ofLine: line + 1))
            last = block.characterRange(containing: max(0, last - 1)).lowerBound
        }
        let lastCaret = block.caretRect(at: last).midX
        let edge = cell.movedIntoColumn(lastCaret)
        return edge != lastCaret && edges.contains(edge) ? last : offset
    }

    package func start(ofLine line: Int) -> Int {
        block.start(ofLine: line)
    }

    package func offset(closestTo x: CGFloat, onLine line: Int) -> Int {
        guard let cell = cell(ofLine: line) else {
            return 0
        }
        return offset(
            block.offset(closestTo: x, onLine: line),
            orLastOffsetOnLine: line,
            of: cell,
            closestTo: x
        )
    }

    /// Returns the line above or below a line in the same cell, so that a caret that leaves the
    /// cell moves on to the next row.
    package func line(besideLine line: Int, below: Bool) -> Int? {
        let target = below ? line + 1 : line - 1
        return cell(ofLine: line)?.lines.contains(target) == true ? target : nil
    }

    package func line(enteredFromAbove fromAbove: Bool, at x: CGFloat) -> Int? {
        let lines = cell(nearestTo: x)?.lines
        return fromAbove ? lines?.first : lines?.last
    }

    /// Returns the caret at an offset, which stays in the column of its cell.
    ///
    /// After white space that reaches past the column's edge, the caret stands at that edge.
    package func caretRect(at offset: Int) -> CGRect {
        guard let cell = cell(at: offset) else {
            return CGRect(x: 0, y: 0, width: 2, height: height)
        }
        let offset = min(max(cell.text.lowerBound, offset), cell.text.upperBound)
        let caret = block.caretRect(at: offset)
        return caret.offsetBy(dx: cell.movedIntoColumn(caret.midX) - caret.midX, dy: 0)
    }

    package func heights(ofLine line: Int) -> Range<CGFloat> {
        lines.indices.contains(line) ? block.heights(ofLine: line) : 0..<height
    }

    /// Returns whether the line that holds a character overlaps a band of heights.
    ///
    /// The tab between two cells is on no line, because no selection rectangle covers it.
    package func holdsCharacter(at offset: Int, onLinesIn heights: Range<CGFloat>) -> Bool {
        guard let cell = cell(at: offset), cell.text.contains(offset) else {
            return false
        }
        return block.textRange(onLinesIn: heights, of: cell).contains(offset)
    }

    package func extents(
        of ranges: [Range<Int>],
        onLine line: Int
    ) -> [[ClosedRange<CGFloat>]] {
        guard let cell = cell(ofLine: line) else {
            return ranges.map { _ in [] }
        }
        return block.extents(of: ranges.map { $0.clamped(to: cell.text) }, onLine: line)
    }

    package func selectionRects(
        in range: Range<Int>,
        onLinesIn heights: Range<CGFloat>
    ) -> [FragmentSelectionRect] {
        cells.flatMap { selectionRects(in: range, onLinesIn: heights, of: $0) }
    }

    /// Returns the rectangles that a selection of a range of the row's text covers in each cell.
    ///
    /// The rectangles of a cell come together, in the order of the text. A tab between two cells
    /// has no rectangle.
    package func selectionRects(in range: Range<Int>) -> [FragmentSelectionRect] {
        cells.flatMap { selectionRects(in: range, onLinesIn: nil, of: $0) }
    }

    /// Returns the rectangles that a selection covers in a cell.
    ///
    /// A selection that goes on after a line reaches the side of the column where the line ends, but
    /// never the next column. The core starts right-to-left lines that do not wrap at the left edge
    /// of their text, so its own rectangles can end before that side.
    private func selectionRects(
        in range: Range<Int>,
        onLinesIn heights: Range<CGFloat>?,
        of cell: LineStack
    ) -> [FragmentSelectionRect] {
        let range = range.clamped(to: cell.text)
        guard !range.isEmpty else {
            return []
        }
        return block.selectionRects(in: range, onLinesIn: heights, of: cell).map { selected in
            var placed = selected
            placed.rect = cell.cutOffAtColumn(selected.rect)
            guard let line = block.heldLine(at: selected.rect.midY, of: cell),
                line + 1 < cell.lines.upperBound,
                goesOn(range, afterLineBefore: block.start(ofLine: line + 1))
            else {
                return placed
            }
            let bounds = lines[line].bounds
            let tolerance: CGFloat = 0.01
            if selected.isRightToLeft, selected.rect.minX <= bounds.minX + tolerance {
                placed.rect.size.width = placed.rect.maxX - cell.columns.lowerBound
                placed.rect.origin.x = cell.columns.lowerBound
            } else if !selected.isRightToLeft, selected.rect.maxX >= bounds.maxX - tolerance {
                placed.rect.size.width = cell.columns.upperBound - placed.rect.minX
            }
            return placed
        }
    }

    /// Returns whether a range that starts on an earlier line goes on after the line before an
    /// offset, or holds the line break that ends that line.
    ///
    /// A range that ends where the text wraps holds no more than the last word of the line.
    private func goesOn(_ range: Range<Int>, afterLineBefore start: Int) -> Bool {
        guard range.upperBound == start else {
            return range.upperBound > start
        }
        let text = block.text.utf16
        return text[text.index(text.startIndex, offsetBy: start - 1)] == 0x2028
    }

    /// Returns the character of the row's text that holds an offset.
    ///
    /// A tab between two cells is a character of its own.
    package func characterRange(containing offset: Int) -> Range<Int> {
        guard let cell = cell(at: offset), cell.text.contains(offset) else {
            return offset..<offset + 1
        }
        return block.characterRange(containing: offset)
    }

    /// Returns the character under a point or the one nearest to it in the nearest column, or `nil`
    /// when the cell there is empty.
    package func characterRange(at point: CGPoint) -> Range<Int>? {
        cell(nearestTo: point.x).flatMap { block.characterRange(at: point, in: $0) }
    }

    package func characters(
        in columns: ClosedRange<CGFloat>,
        onLineAt y: CGFloat
    ) -> [CoreDisplayList.GraphemeEdges] {
        cells.filter { $0.columns.overlaps(columns) }
            .flatMap { block.characters(in: columns, onLineAt: y, of: $0) }
    }

    package func isRightToLeft(at offset: Int) -> Bool {
        guard let cell = cell(at: offset) else {
            return columns.isRightToLeft
        }
        let last = max(cell.text.lowerBound, cell.text.upperBound - 1)
        return block.line(containing: min(max(cell.text.lowerBound, offset), last))
            .map(block.isRightToLeft(onLine:)) ?? columns.isRightToLeft
    }

    /// Draws the row's shapes and the text of its cells.
    ///
    /// The background of a header row replaces what the context holds there, so the row has to draw
    /// before anything else, as it does in a tile. Core Graphics took 18 times as many instructions to
    /// blend a translucent color over the empty tile (iOS 27.2 simulator, 2026-12-30), and the header
    /// row was then the most expensive tile of a list.
    package func draw(lines range: Range<Int>, in context: CGContext, for traits: UITraitCollection)
    {
        guard range.overlaps(lines.indices) else {
            return
        }
        let area = context.boundingBoxOfClipPath
        let shapes = shapes.rectangles(from: area.minX, to: area.maxX)
        func drawShapes(_ kind: TextRectangle.Kind) {
            traits.performAsCurrent {
                GlyphRenderer.draw(
                    [],
                    rectangles: shapes.filter { $0.kind == kind },
                    in: context
                )
            }
        }
        context.saveGState()
        context.setBlendMode(.copy)
        drawShapes(.background)
        context.restoreGState()
        let heights = area.minY - DocumentLayout.lineReach..<area.maxY + DocumentLayout.lineReach
        for cell in cells {
            let drawn = block.lineIndices(of: cell, drawingIn: heights, placedAt: 0)
                .clamped(to: range)
            if block.draws(lines: drawn, between: area.minX, and: area.maxX) {
                block.draw(lines: drawn, in: context, for: traits)
            }
        }
        drawShapes(.rule)
    }

    package func glyphRuns(lines range: Range<Int>) -> [GlyphRun] {
        block.glyphRuns(lines: range)
    }

    package func rectangles(lines range: Range<Int>, scale: CGFloat) -> [TextRectangle] {
        guard range.overlaps(lines.indices) else {
            return []
        }
        return shapes.rectangles(from: -.infinity, to: .infinity)
            + block.rectangles(lines: range, scale: scale)
    }
}

extension LineStack {
    /// Returns a horizontal place in a row, moved to the nearer edge of the column's text when it
    /// lies outside.
    ///
    /// White space at the end of a line can reach past the edges, because a column aligns only
    /// the text before it.
    fileprivate func movedIntoColumn(_ x: CGFloat) -> CGFloat {
        min(max(columns.lowerBound, x), columns.upperBound)
    }

    /// Returns a rectangle of a row, cut off at the edges of the column's text.
    fileprivate func cutOffAtColumn(_ rect: CGRect) -> CGRect {
        let left = movedIntoColumn(rect.minX)
        let right = max(left, movedIntoColumn(rect.maxX))
        return CGRect(x: left, y: rect.minY, width: right - left, height: rect.height)
    }
}
