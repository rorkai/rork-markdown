package import UIKit

/// One row of a table, whose cells lie side by side in the table's columns.
///
/// The text of the row holds the text of its cells in the order of the source, with a tab between
/// two cells. Each cell lays out on its own, and the row passes a question about a place or an
/// offset on to the cell that holds it. The first lines of all cells share a baseline.
///
/// The row also draws the background of the header row, the line above any other row and the lines
/// between the columns. Whichever of its lines are drawn, it draws them over its whole height.
///
/// Lines count in the order of the text, so the lines of the second cell follow those of the first
/// one although they lie beside them. An empty cell has one line without text.
///
/// The row moves each line to where the alignment of the column puts it, for text of either layout
/// engine. When TextKit 2 centers a wrapped paragraph itself, a point on its last line finds an
/// offset up to 61 points away (iOS 27.2 simulator, 2026-12-22).
package final class TableRowLayout: UnitLayout {
    private struct Cell: PlacedTableCell {
        let layout: any UnitLayout

        /// The offset in the row's text where the cell's text starts.
        let start: Int

        /// The length of the cell's text, which is 0 for an empty cell although its layout holds a
        /// zero-width space.
        let length: Int

        let placement: TableCellPlacement

        /// The rectangle in the row that drawing the cell may paint.
        let drawingBounds: CGRect

        var end: Int { start + length }
        var firstLine: Int { placement.firstLine }
        var origin: CGPoint { placement.origin }
        var width: CGFloat { placement.width }
        var shifts: [CGFloat] { placement.shifts }

        /// Returns the line whose heights hold a height, or the one nearest to it.
        func line(at y: CGFloat) -> Int {
            let next = layout.lines.indices.partitioningIndex {
                layout.heights(ofLine: $0).lowerBound > y
            }
            return max(0, next - 1)
        }

        /// Returns the part of a range of the row's text that lies in the cell, in the cell's
        /// offsets.
        func local(_ range: Range<Int>) -> Range<Int> {
            let range = range.clamped(to: start..<end)
            return (range.lowerBound - start)..<(range.upperBound - start)
        }

        /// Returns a point of the row in the coordinates of the cell's layout, before the line at
        /// its height moves.
        func local(_ point: CGPoint) -> CGPoint {
            let y = point.y - origin.y
            return CGPoint(x: point.x - origin.x - (shifts[safe: line(at: y)] ?? 0), y: y)
        }

        /// Returns a rectangle on a line of the cell's layout in the coordinates of the row.
        func placed(_ rect: CGRect, onLine line: Int) -> CGRect {
            rect.offsetBy(dx: origin.x + (shifts[safe: line] ?? 0), dy: origin.y)
        }

        /// Returns the caret at an offset of the cell's text in the coordinates of the row, which
        /// can lie past the edges of the column.
        func caretRect(at offset: Int) -> CGRect {
            placed(layout.caretRect(at: offset), onLine: layout.line(ofCaretAt: offset) ?? 0)
        }

        /// Returns a rectangle that a selection of a range of the cell's text covers, in the
        /// coordinates of the row.
        ///
        /// A selection that goes on after a line reaches the side of the column where the line
        /// ends, but never the next column. The layout of a short cell is only as wide as its text,
        /// so its own rectangles can end before that side.
        func placed(selection rect: CGRect, isRightToLeft: Bool, of range: Range<Int>) -> CGRect {
            let line = line(at: rect.midY)
            var placed = placement.cutOffAtColumn(placed(rect, onLine: line))
            guard line + 1 < layout.lines.count,
                goesOn(range, afterLineBefore: layout.start(ofLine: line + 1))
            else {
                return placed
            }
            let bounds = layout.lines[line].bounds
            let tolerance: CGFloat = 0.01
            if isRightToLeft, rect.minX <= bounds.minX + tolerance {
                placed.size.width = placed.maxX - origin.x
                placed.origin.x = origin.x
            } else if !isRightToLeft, rect.maxX >= bounds.maxX - tolerance {
                placed.size.width = origin.x + width - placed.minX
            }
            return placed
        }

        /// Returns whether a range that starts on an earlier line goes on after the line before an
        /// offset, or holds the line break that ends that line.
        ///
        /// A range that ends where the text wraps holds no more than the last word of the line.
        private func goesOn(_ range: Range<Int>, afterLineBefore start: Int) -> Bool {
            guard range.upperBound == start else {
                return range.upperBound > start
            }
            let text = layout.text.utf16
            return text[text.index(text.startIndex, offsetBy: start - 1)] == 0x2028
        }

        /// Returns the glyphs of some of the cell's lines in the coordinates of the row.
        func glyphRuns(lines: Range<Int>) -> [GlyphRun] {
            placement.glyphRuns(lines: lines) { layout.glyphRuns(lines: $0) }
        }

        /// Returns the rectangles of some of the cell's lines in the coordinates of the row, where
        /// the background of text ends at the edges of the column's text.
        func rectangles(lines: Range<Int>, scale: CGFloat) -> [TextRectangle] {
            placement.rectangles(lines: lines) { layout.rectangles(lines: $0, scale: scale) }
        }

        /// Returns those of some lines that have a background that reaches past an edge of the
        /// column's text.
        func linesWithCutBackgrounds(among lines: RangeSet<Int>) -> RangeSet<Int> {
            var found = RangeSet<Int>()
            for run in lines.ranges {
                for rectangle in layout.rectangles(lines: run, scale: 1)
                where rectangle.kind == .background {
                    let line = line(at: rectangle.frame.midY)
                    let frame = placed(rectangle.frame, onLine: line)
                    if frame.minX < origin.x || frame.maxX > origin.x + width {
                        found.insert(contentsOf: line..<line + 1)
                    }
                }
            }
            return found
        }

        /// The horizontal extent of the cell's ink in the row.
        ///
        /// The layout knows the extent of all lines together. The ink of one line reaches at most
        /// the width of the cell's widest glyph past the line.
        var horizontalInkExtent: ClosedRange<CGFloat>? {
            guard let ink = layout.horizontalInkExtent else {
                return nil
            }
            let overhang = layout.largestGlyphInk?.width ?? 0
            return TableRowLayout.hull(
                zip(layout.lines, shifts).map { line, shift in
                    let left = max(ink.lowerBound, line.bounds.minX - overhang)
                    let right = min(ink.upperBound, line.bounds.maxX + overhang)
                    return (origin.x + shift + left)...(origin.x + shift + max(left, right))
                }
            )
        }
    }

    private let cells: [Cell]

    /// The lines that ``linesDrawnFromGlyphs(among:of:)`` looked at in each cell from TextKit 2, and
    /// those that it found, by the first line of the cell.
    private var cutLines: [Int: (checked: RangeSet<Int>, found: RangeSet<Int>)] = [:]

    private let shapes: TableRowShapes

    /// The columns of the table that the cells lie in.
    package let columns: TableColumns

    package let text: String
    package let textLength: Int
    package let thematicBreakParagraphs: Set<Int> = []
    package let tasks: [TaskBoxSpan] = []
    package let headings: [HeadingSpan] = []
    package let listItemStarts: [ListItemStart] = []
    package let quotedText: [QuotedText] = []
    package let lines: [LaidOutLine]
    package let links: [LinkArea]
    package let formulas: [LaidOutFormula]
    package let drawingBounds: CGRect
    package let verticalInkExtent: ClosedRange<CGFloat>?

    package var clearInkExtent: ClosedRange<CGFloat>? { verticalInkExtent }

    /// The height in points of the tallest cell with its padding, or the least height that the row
    /// was laid out with.
    ///
    /// It holds the ink of all cells, so the backgrounds and the lines of two rows meet.
    package let height: CGFloat

    /// Always 0, because the padding of the cells sets the rows apart.
    package let leadingSpacing: CGFloat = 0

    package var advance: CGFloat { height }

    package var contentWidth: CGFloat { columns.extent.upperBound }

    /// Always `false`, because the height of the row holds the ink of its cells.
    package let inkCanLeaveItsLine = false

    package var openFormulasShownAsSource: [UInt32] {
        cells.flatMap(\.layout.openFormulasShownAsSource)
    }

    package var retainedBytes: Int { cells.reduce(0) { $0 + $1.layout.retainedBytes } }

    /// Places the cells of a row in the columns of its table.
    ///
    /// - Parameters:
    ///   - cells: The laid-out text of each cell from the first column on, and whether its column
    ///     aligns lines `.left`, `.center` or `.right`.
    ///   - columns: The table's columns, at least one for each cell.
    ///   - style: The look of the table.
    ///   - isHeader: Whether the row is the header row.
    ///   - minimumHeight: The least height of the row in points.
    package init(
        cells: [(layout: any UnitLayout, alignment: NSTextAlignment)],
        columns: TableColumns,
        style: TableStyle,
        isHeader: Bool,
        minimumHeight: CGFloat = 0
    ) {
        self.columns = columns
        let borderWidth = style.card.borderWidth
        let padding = columns.padding
        let baselines = cells.map { $0.layout.lines.first?.baseline ?? 0 }
        let baseline = baselines.max() ?? 0
        let tops = baselines.map { padding.top + baseline - $0 }
        let highestInk = zip(cells, tops).map { cell, top in
            top + (cell.layout.verticalInkExtent?.lowerBound ?? 0)
        }
        let room = max(0, borderWidth - (highestInk.min() ?? borderWidth)).rounded(.up)
        var placed: [Cell] = []
        var texts: [String] = []
        var start = 0
        var firstLine = 0
        for (column, cell) in cells.enumerated() {
            let isEmpty = cells.count > 1 && cell.layout.text == "\u{200B}"
            let width = columns.widths[column]
            let origin = CGPoint(
                x: columns.textEdge(ofColumn: column),
                y: tops[column] + room
            )
            let shifts = cell.layout.lines.indices.map {
                Self.shift(ofLine: $0, in: cell.layout, width: width, cell.alignment)
            }
            let bounds = cell.layout.drawingBounds.offsetBy(dx: origin.x, dy: origin.y)
            let next = Cell(
                layout: cell.layout,
                start: start,
                length: isEmpty ? 0 : cell.layout.textLength,
                placement: TableCellPlacement(
                    firstLine: firstLine,
                    origin: origin,
                    width: width,
                    shifts: shifts
                ),
                drawingBounds: bounds.offsetBy(dx: shifts.min() ?? 0, dy: 0)
                    .union(bounds.offsetBy(dx: shifts.max() ?? 0, dy: 0))
            )
            placed.append(next)
            texts.append(isEmpty ? "" : cell.layout.text)
            start = next.end + 1
            firstLine += cell.layout.lines.count
        }
        self.cells = placed
        text = texts.joined(separator: "\t")
        textLength = placed.last?.end ?? 0
        lines = placed.flatMap { cell in
            cell.layout.lines.enumerated().map { index, line in
                LaidOutLine(
                    bounds: cell.placed(line.bounds, onLine: index),
                    baseline: line.baseline + cell.origin.y
                )
            }
        }
        links = placed.filter { !Self.shownText(of: $0.layout.text).isEmpty }.flatMap { cell in
            cell.layout.links.map { link in
                var link = link
                link.range =
                    (cell.start + link.range.lowerBound)..<(cell.start + link.range.upperBound)
                link.frames = link.frames.map {
                    cell.placement.cutOffAtColumn(cell.placed($0, onLine: cell.line(at: $0.midY)))
                }
                return link
            }
        }
        formulas = placed.flatMap { cell in
            cell.layout.formulas.map { formula in
                let start = cell.start + formula.range.lowerBound
                var formula = formula
                formula.range = start..<start + formula.range.count
                return formula
            }
        }
        let bottoms = placed.map { cell in
            let ink = (cell.layout.verticalInkExtent?.upperBound ?? 0) + ReplyLayout.drawingShift
            return cell.origin.y + max(cell.layout.height + padding.bottom, ink + borderWidth)
        }
        height = max(minimumHeight, (bottoms.max() ?? 0).rounded(.up))
        shapes = TableRowShapes(
            columns: columns,
            height: height,
            background: isHeader ? style.headerBackground : nil,
            borderColor: style.card.borderColor,
            borderWidth: borderWidth,
            hasLineAbove: !isHeader
        )
        drawingBounds = placed.reduce(shapes.box) { $0.union($1.drawingBounds) }
        verticalInkExtent = 0...height
    }

    /// Returns how far a line has to move to the right to lie where an alignment puts it in a
    /// width.
    ///
    /// The core starts the lines of a right-to-left paragraph at the right edge of the width, so
    /// the distance can be negative.
    private static func shift(
        ofLine line: Int,
        in layout: any UnitLayout,
        width: CGFloat,
        _ alignment: NSTextAlignment
    ) -> CGFloat {
        guard alignment != .left || layout.isRightToLeft(at: layout.start(ofLine: line)) else {
            return 0
        }
        let edges = textEdges(ofLine: line, in: layout)
        let room = max(0, width - (edges.upperBound - edges.lowerBound))
        return switch alignment {
        case .right: room - edges.lowerBound
        case .center: room / 2 - edges.lowerBound
        default: -edges.lowerBound
        }
    }

    /// The characters that can be the last ones of a line when the row aligns it, which are all but
    /// white space.
    ///
    /// Foundation counts a zero-width space as white space, but TextKit 2 gives an empty rectangle
    /// for a line's text up to such a space at its end (iOS 27.2 simulator, 2026-12-22).
    private static let lastCharacters = CharacterSet.whitespacesAndNewlines.inverted
        .union(CharacterSet(charactersIn: "\u{200B}"))

    /// Returns where the text of a line lies without the white space at its end, which TextKit 2
    /// counts in the bounds of the line and the core does not.
    private static func textEdges(
        ofLine line: Int,
        in layout: any UnitLayout
    ) -> ClosedRange<CGFloat> {
        let bounds = layout.lines[line].bounds
        let start = layout.start(ofLine: line)
        let end =
            line + 1 < layout.lines.count ? layout.start(ofLine: line + 1) : layout.textLength
        let text = layout.text as NSString
        let lastCharacter = text.rangeOfCharacter(
            from: lastCharacters,
            options: .backwards,
            range: NSRange(location: start, length: end - start)
        )
        guard lastCharacter.location != NSNotFound else {
            return bounds.minX...bounds.minX
        }
        let textEnd = layout.characterRange(containing: lastCharacter.location).upperBound
        guard textEnd < end else {
            return bounds.minX...bounds.maxX
        }
        let parts = layout.extents(of: [start..<textEnd], onLine: line)[0]
        let left = max(bounds.minX, parts.map(\.lowerBound).min() ?? bounds.minX)
        return left...max(left, min(bounds.maxX, parts.map(\.upperBound).max() ?? bounds.maxX))
    }

    /// Does what the first draw of each cell would do, so that the thread that draws the row does
    /// not have to.
    ///
    /// - Parameter preparesGlyphRuns: Whether cells that TextKit 2 lays out also prepare the glyphs
    ///   that a glyph atlas draws.
    package func prepareForDrawing(preparesGlyphRuns: Bool) {
        for cell in cells {
            if let layout = cell.layout as? CoreBlockLayout {
                layout.prepareForDrawing()
            } else if preparesGlyphRuns, let layout = cell.layout as? BlockLayout {
                layout.prepareGlyphRuns()
            }
            _ = linesDrawnFromGlyphs(among: RangeSet(cell.layout.lines.indices), of: cell)
        }
    }

    /// Returns those of some lines of a cell that draw from their glyphs and their cut rectangles.
    ///
    /// A cell from the core always draws that way. TextKit 2 draws a background together with its
    /// text, so in its cells only the lines with a background that reaches past the column do. The
    /// row looks at each of those lines once. The background stays whole in a cell that cannot draw
    /// from glyph runs.
    private func linesDrawnFromGlyphs(
        among lines: RangeSet<Int>,
        of cell: Cell
    ) -> RangeSet<Int> {
        guard let layout = cell.layout as? BlockLayout else {
            return lines
        }
        guard layout.hasBackgrounds else {
            return RangeSet()
        }
        var known = cutLines[cell.firstLine] ?? (checked: RangeSet(), found: RangeSet())
        let unknown = lines.subtracting(known.checked)
        if !unknown.isEmpty {
            let found = cell.linesWithCutBackgrounds(among: unknown)
            known.checked.formUnion(unknown)
            known.found.formUnion(found)
            if !found.isEmpty {
                layout.prepareGlyphRuns()
                if !layout.isDrawableFromRuns {
                    known = (checked: RangeSet(layout.lines.indices), found: RangeSet())
                }
            }
            cutLines[cell.firstLine] = known
        }
        return known.found.intersection(lines)
    }

    package var isDrawableFromRuns: Bool {
        cells.allSatisfy(\.layout.isDrawableFromRuns)
    }

    package var horizontalInkExtent: ClosedRange<CGFloat>? {
        let box = columns.extent.lowerBound...columns.extent.upperBound
        return Self.hull([box] + cells.map(\.horizontalInkExtent))
    }

    package var largestGlyphInk: LargestGlyphInk? {
        cells.reduce(LargestGlyphInk()) { largest, cell in
            guard var largest, let ink = cell.layout.largestGlyphInk else {
                return nil
            }
            largest.formUnion(ink)
            return largest
        }
    }

    /// Returns the smallest range that holds every range, or `nil` without ranges.
    private static func hull(_ ranges: [ClosedRange<CGFloat>?]) -> ClosedRange<CGFloat>? {
        ranges.compactMap(\.self).reduce(nil) { hull, range in
            guard let hull else {
                return range
            }
            return min(hull.lowerBound, range.lowerBound)...max(hull.upperBound, range.upperBound)
        }
    }

    /// Returns the cell that holds an offset, where the offset of a tab lies in the cell before it.
    private func cell(at offset: Int) -> Cell? {
        let next = cells.partitioningIndex { $0.start > offset }
        return next > 0 ? cells[next - 1] : cells.first
    }

    /// Returns whether a range of ``text`` reaches from one cell into another.
    func spansCells(_ range: Range<Int>) -> Bool {
        cell(at: range.lowerBound)?.start != cell(at: range.upperBound)?.start
    }

    private func cell(ofLine line: Int) -> Cell? {
        let next = cells.partitioningIndex { $0.firstLine > line }
        return next > 0 ? cells[next - 1] : cells.first
    }

    private func cell(nearestTo x: CGFloat) -> Cell? {
        let column = columns.column(nearestTo: x, among: cells.count)
        return cells.indices.contains(column) ? cells[column] : nil
    }

    /// The number of cells, which is at most the number of the table's columns.
    package var cellCount: Int { cells.count }

    /// The layouts of the cells, in the order of the source.
    var cellLayouts: [any UnitLayout] { cells.map(\.layout) }

    /// Returns the text of a cell with each formula as its source, which is empty for a cell
    /// without text.
    private func text(ofColumn column: Int) -> String {
        let layout = cells[column].layout
        return Self.shownText(of: layout.copiedText(in: 0..<layout.textLength) ?? "")
    }

    /// Returns the UTF-16 offsets of a cell in ``text``.
    ///
    /// The range of a cell without text is empty, or holds the zero-width space of the cell when it
    /// is the only one of the row.
    func textRange(ofColumn column: Int) -> Range<Int> {
        let cell = cells[column]
        return cell.start..<cell.start + cell.length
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
            x: cells[column].origin.x - padding.left,
            y: 0,
            width: padding.left + cells[column].width + padding.right,
            height: height
        )
    }

    /// Returns the links of a cell that have text to show.
    package func links(ofColumn column: Int) -> [LinkArea] {
        let first = links.partitioningIndex { $0.range.lowerBound >= cells[column].start }
        let end =
            column + 1 < cells.count
            ? links.partitioningIndex { $0.range.lowerBound >= cells[column + 1].start }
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
        var found = RangeSet<Int>()
        for cell in cells {
            let lines = cell.layout.lineIndices(drawingIn: heights, placedAt: top + cell.origin.y)
            for run in lines.ranges {
                let start = cell.firstLine + run.lowerBound
                found.insert(contentsOf: start..<start + run.count)
            }
        }
        if found.isEmpty, top < heights.upperBound, top + height > heights.lowerBound {
            found.insert(contentsOf: 0..<min(1, lines.count))
        }
        return found
    }

    /// Returns the offset of the caret position nearest to a point, in the column nearest to it.
    package func offset(closestTo point: CGPoint) -> Int {
        guard let cell = cell(nearestTo: point.x) else {
            return 0
        }
        let local = cell.local(point)
        let offset = min(cell.length, cell.layout.offset(closestTo: local))
        let line = cell.line(at: local.y)
        return self.offset(offset, orLastOffsetOnLine: line, of: cell, closestTo: point.x)
    }

    /// Returns an offset of a cell in the row's text, or the last one on its line when
    /// ``caretRect(at:)`` moves the caret there to the edge of the column and so closer to a
    /// horizontal place.
    ///
    /// The end of a line that wraps is also the start of the next line, where its caret stands. Such
    /// an offset stays as it is.
    private func offset(
        _ offset: Int,
        orLastOffsetOnLine line: Int,
        of cell: Cell,
        closestTo x: CGFloat
    ) -> Int {
        let caret = cell.placement.movedIntoColumn(cell.caretRect(at: offset).midX)
        let edges = [cell.origin.x, cell.origin.x + cell.width].filter {
            abs($0 - x) < abs(caret - x)
        }
        guard !edges.isEmpty, cell.layout.line(ofCaretAt: offset) == line else {
            return cell.start + offset
        }
        var last = cell.length
        if line + 1 < cell.layout.lines.count {
            last = min(last, cell.layout.start(ofLine: line + 1))
            last = cell.layout.characterRange(containing: max(0, last - 1)).lowerBound
        }
        let lastCaret = cell.caretRect(at: last).midX
        let edge = cell.placement.movedIntoColumn(lastCaret)
        return cell.start + (edge != lastCaret && edges.contains(edge) ? last : offset)
    }

    package func start(ofLine line: Int) -> Int {
        guard let cell = cell(ofLine: line) else {
            return 0
        }
        return cell.start + min(cell.length, cell.layout.start(ofLine: line - cell.firstLine))
    }

    package func offset(closestTo x: CGFloat, onLine line: Int) -> Int {
        guard let cell = cell(ofLine: line) else {
            return 0
        }
        let line = line - cell.firstLine
        let offset = cell.layout.offset(
            closestTo: x - cell.origin.x - cell.shifts[line],
            onLine: line
        )
        return self.offset(
            min(cell.length, offset),
            orLastOffsetOnLine: line,
            of: cell,
            closestTo: x
        )
    }

    /// Returns the line above or below a line in the same cell, so that a caret that leaves the
    /// cell moves on to the next row.
    package func line(besideLine line: Int, below: Bool) -> Int? {
        guard let cell = cell(ofLine: line),
            let target = cell.layout.line(besideLine: line - cell.firstLine, below: below)
        else {
            return nil
        }
        return cell.firstLine + target
    }

    package func line(enteredFromAbove fromAbove: Bool, at x: CGFloat) -> Int? {
        guard let cell = cell(nearestTo: x),
            let line = cell.layout.line(enteredFromAbove: fromAbove, at: x - cell.origin.x)
        else {
            return nil
        }
        return cell.firstLine + line
    }

    /// Returns the caret at an offset, which stays in the column of its cell.
    ///
    /// After white space that reaches past the column's edge, the caret stands at that edge.
    package func caretRect(at offset: Int) -> CGRect {
        guard let cell = cell(at: offset) else {
            return CGRect(x: 0, y: 0, width: 2, height: height)
        }
        let caret = cell.caretRect(at: min(max(0, offset - cell.start), cell.length))
        return caret.offsetBy(dx: cell.placement.movedIntoColumn(caret.midX) - caret.midX, dy: 0)
    }

    package func heights(ofLine line: Int) -> Range<CGFloat> {
        guard let cell = cell(ofLine: line) else {
            return 0..<height
        }
        let heights = cell.layout.heights(ofLine: line - cell.firstLine)
        return (heights.lowerBound + cell.origin.y)..<(heights.upperBound + cell.origin.y)
    }

    /// Returns whether the line that holds a character overlaps a band of heights.
    ///
    /// The tab between two cells is on no line, because no selection rectangle covers it.
    package func holdsCharacter(at offset: Int, onLinesIn heights: Range<CGFloat>) -> Bool {
        guard let cell = cell(at: offset), offset < cell.end else {
            return false
        }
        return cell.layout.holdsCharacter(
            at: offset - cell.start,
            onLinesIn: cell.placement.local(heights: heights)
        )
    }

    package func extents(
        of ranges: [Range<Int>],
        onLine line: Int
    ) -> [[ClosedRange<CGFloat>]] {
        guard let cell = cell(ofLine: line) else {
            return ranges.map { _ in [] }
        }
        let line = line - cell.firstLine
        let shift = cell.origin.x + cell.shifts[line]
        let local = ranges.map { cell.local($0) }
        return cell.layout.extents(of: local, onLine: line).map { parts in
            parts.map { ($0.lowerBound + shift)...($0.upperBound + shift) }
        }
    }

    package func selectionRects(
        in range: Range<Int>,
        onLinesIn heights: Range<CGFloat>
    ) -> [UnitSelectionRect] {
        selectionRects(in: range) { cell, range in
            cell.layout.selectionRects(in: range, onLinesIn: cell.placement.local(heights: heights))
        }
    }

    /// Returns the rectangles that a selection of a range of the row's text covers in each cell.
    ///
    /// The rectangles of a cell come together, in the order of the text. A tab between two cells
    /// has no rectangle.
    package func selectionRects(in range: Range<Int>) -> [UnitSelectionRect] {
        selectionRects(in: range) { cell, range in cell.layout.selectionRects(in: range) }
    }

    private func selectionRects(
        in range: Range<Int>,
        _ rects: (Cell, Range<Int>) -> [UnitSelectionRect]
    ) -> [UnitSelectionRect] {
        cells.flatMap { cell in
            let range = cell.local(range)
            let selected = range.isEmpty ? [] : rects(cell, range)
            return selected.map { selected in
                UnitSelectionRect(
                    rect: cell.placed(
                        selection: selected.rect,
                        isRightToLeft: selected.isRightToLeft,
                        of: range
                    ),
                    isRightToLeft: selected.isRightToLeft
                )
            }
        }
    }

    /// Returns the character of the row's text that holds an offset.
    ///
    /// A tab between two cells is a character of its own.
    package func characterRange(containing offset: Int) -> Range<Int> {
        guard let cell = cell(at: offset), offset < cell.end else {
            return offset..<offset + 1
        }
        let range = cell.layout.characterRange(containing: offset - cell.start)
        return (range.lowerBound + cell.start)..<(range.upperBound + cell.start)
    }

    /// Returns the character under a point or the one nearest to it in the nearest column, or `nil`
    /// when the cell there is empty.
    package func characterRange(at point: CGPoint) -> Range<Int>? {
        guard let cell = cell(nearestTo: point.x), cell.length > 0,
            let range = cell.layout.characterRange(at: cell.local(point))
        else {
            return nil
        }
        return (range.lowerBound + cell.start)..<(range.upperBound + cell.start)
    }

    package func isRightToLeft(at offset: Int) -> Bool {
        guard let cell = cell(at: offset) else {
            return columns.isRightToLeft
        }
        let offset = min(max(0, offset - cell.start), cell.length)
        return cell.layout.isRightToLeft(at: offset)
    }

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
        drawShapes(.background)
        let transform = context.userSpaceToDeviceSpaceTransform
        let scale = (transform.a * transform.a + transform.b * transform.b).squareRoot()
        let heights = area.minY - ReplyLayout.lineReach..<area.maxY + ReplyLayout.lineReach
        for cell in cells {
            let bounds = cell.drawingBounds
            guard bounds.minX < area.maxX, bounds.maxX > area.minX else {
                continue
            }
            let drawn = cell.layout.lineIndices(drawingIn: heights, placedAt: cell.origin.y)
                .intersection(RangeSet(cell.placement.local(lines: range)))
            let fromGlyphs = linesDrawnFromGlyphs(among: drawn, of: cell)
            let parts = Array(fromGlyphs.ranges) + drawn.subtracting(fromGlyphs).ranges
            for lines in parts.sorted(by: { $0.lowerBound < $1.lowerBound }) {
                if fromGlyphs.contains(lines.lowerBound) {
                    let runs = cell.glyphRuns(lines: lines)
                    let rectangles = cell.rectangles(lines: lines, scale: scale)
                    traits.performAsCurrent {
                        GlyphRenderer.draw(runs, rectangles: rectangles, in: context)
                    }
                } else {
                    cell.placement.forEachPart(lines: lines) { lines, origin in
                        context.saveGState()
                        context.translateBy(x: origin.x, y: origin.y)
                        cell.layout.draw(lines: lines, in: context, for: traits)
                        context.restoreGState()
                    }
                }
            }
        }
        drawShapes(.rule)
    }

    package func glyphRuns(lines range: Range<Int>) -> [GlyphRun] {
        var runs: [GlyphRun] = []
        cells.forEachCell(lines: RangeSet(range)) { cell, lines in
            runs += cell.glyphRuns(lines: lines)
        }
        return runs
    }

    package func rectangles(lines range: Range<Int>, scale: CGFloat) -> [TextRectangle] {
        rectangles(lines: RangeSet(range), scale: scale)
    }

    package func rectangles(lines drawn: RangeSet<Int>, scale: CGFloat) -> [TextRectangle] {
        guard !drawn.intersection(RangeSet(lines.indices)).isEmpty else {
            return []
        }
        var rectangles = shapes.rectangles(from: -.infinity, to: .infinity)
        cells.forEachCell(lines: drawn) { cell, lines in
            rectangles += cell.rectangles(lines: lines, scale: scale)
        }
        return rectangles
    }

    package var drawing: (any UnitDrawing)? {
        let cells = cells.compactMap { cell in
            cell.layout.drawing.map {
                TableRowDrawing.Cell(placement: cell.placement, drawing: $0)
            }
        }
        guard cells.count == self.cells.count else {
            return nil
        }
        return TableRowDrawing(cells: cells, shapes: shapes, lineCount: lines.count)
    }
}
