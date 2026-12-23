import CRorkMarkdown
package import CoreGraphics

/// The widths in points of a table cell's text, which set the width of the cell's column.
package struct TableCellMeasures: Equatable, Sendable {
    /// The width of the widest line when lines end only where the text breaks them.
    package var text: CGFloat

    /// The width of the widest word in a cell of the header row.
    ///
    /// In any other cell, it is the width of the first line up to the end of the cell's first word.
    package var word: CGFloat

    /// The width of the widest part of a formula that no line can break, or 0 without a formula.
    package var piece: CGFloat

    /// Creates the measures of a cell from its widths.
    package init(text: CGFloat, word: CGFloat, piece: CGFloat = 0) {
        self.text = text
        self.word = word
        self.piece = piece
    }

    /// Measures a cell that is laid out on lines that do not wrap.
    ///
    /// The core finds the words. The layout measures them, so that the widths come from the engine
    /// that draws the cell. A formula without spaces is one word of its TeX, but lines can break
    /// inside it, so each part of a word between two such breaks counts on its own.
    ///
    /// - Parameters:
    ///   - layout: The cell's text, with its lines at the left edge.
    ///   - isHeader: Whether the cell belongs to the header row.
    package init(of layout: any UnitLayout, isHeader: Bool) {
        text = layout.contentWidth
        word = 0
        piece = (layout as? CoreBlockLayout)?.widestFormulaPiece ?? 0
        let breaks = (layout as? CoreBlockLayout)?.formulaBreaks ?? []
        var words = Self.words(in: layout.text, atMost: isHeader ? layout.textLength : 1)[...]
        for line in layout.lines.indices {
            let isLast = line + 1 == layout.lines.count
            let end = isLast ? layout.textLength : layout.start(ofLine: line + 1)
            var ranges = Array(words.prefix { $0.lowerBound < end })
            guard !ranges.isEmpty else {
                continue
            }
            words = words.dropFirst(ranges.count)
            if !isHeader {
                ranges = [layout.start(ofLine: line)..<ranges[0].upperBound]
            }
            ranges = ranges.flatMap { Self.parts(of: $0, between: breaks) }
            for parts in layout.extents(of: ranges, onLine: line) {
                word = max(word, Self.width(of: parts).rounded(.up))
            }
        }
        word = min(word, text)
    }

    /// Returns the parts of a range that lie between some offsets, which are in order.
    private static func parts(of range: Range<Int>, between offsets: [Int]) -> [Range<Int>] {
        let first = offsets.partitioningIndex { $0 > range.lowerBound }
        let end = offsets.partitioningIndex { $0 >= range.upperBound }
        guard first < end else {
            return [range]
        }
        let bounds = [range.lowerBound] + offsets[first..<end] + [range.upperBound]
        return zip(bounds, bounds.dropFirst()).map { $0..<$1 }
    }

    /// Returns the width that the parts of a word take on a line, without other text between them.
    private static func width(of parts: [ClosedRange<CGFloat>]) -> CGFloat {
        let tolerance: CGFloat = 0.01
        var width: CGFloat = 0
        var end = -CGFloat.infinity
        for part in parts.sorted(by: { $0.lowerBound < $1.lowerBound }) {
            let start = part.lowerBound > end + tolerance ? part.lowerBound : end
            width += max(0, part.upperBound - start)
            end = max(end, part.upperBound)
        }
        return width
    }

    /// Returns the UTF-16 ranges of the first words of a text, or none when the core fails.
    private static func words(in text: String, atMost limit: Int) -> [Range<Int>] {
        var text = text
        var ranges = [RmdTextRange](repeating: RmdTextRange(), count: limit)
        var count = 0
        let status = text.withUTF8 { bytes in
            rmd_word_ranges(bytes.baseAddress, bytes.count, &ranges, limit, &count)
        }
        guard status == RMD_OK else {
            return []
        }
        return ranges.prefix(count).map { Int($0.start)..<Int($0.end) }
    }

    /// Returns the measures that hold both these measures and others.
    package func union(_ other: TableCellMeasures) -> TableCellMeasures {
        TableCellMeasures(
            text: max(text, other.text),
            word: max(word, other.word),
            piece: max(piece, other.piece)
        )
    }
}

/// What the columns of a table take from one of its rows.
package struct TableRowMeasures: Equatable, Sendable {
    /// The widths of the text of each cell.
    package var cells: [TableCellMeasures]

    /// Whether the first letter of the row belongs to right-to-left text, or `nil` when the row
    /// has no letters.
    package var isRightToLeft: Bool?

    /// Creates the measures of a row.
    package init(cells: [TableCellMeasures], isRightToLeft: Bool? = nil) {
        self.cells = cells
        self.isRightToLeft = isRightToLeft
    }

    /// Widens each cell to the width that it had in earlier measures of the row.
    package mutating func widen(to earlier: TableRowMeasures) {
        for (column, cell) in earlier.cells.enumerated() where column < cells.count {
            cells[column] = cells[column].union(cell)
        }
    }
}

/// The part of the reply's width that a table can take.
package struct TableRoom: Equatable, Sendable {
    /// The distance in points from the left edge of the reply to the left edge of the room.
    package let left: CGFloat

    /// The distance in points from the left edge of the reply to the right edge of the room.
    package let right: CGFloat

    /// Whether a table that is narrower than the room lies at its right edge.
    ///
    /// It is `nil` when the direction of the table decides, as at the root of the reply.
    package let isFilledFromRight: Bool?

    /// The width of the room in points.
    package var width: CGFloat { right - left }

    /// Creates the room beside the text of lists and quotes.
    ///
    /// - Parameters:
    ///   - left: The distance in points from the left edge of the reply to the left edge of the
    ///     room.
    ///   - right: The distance to the right edge of the room, which is not smaller than `left`.
    ///   - isFilledFromRight: Whether a table that is narrower than the room lies at its right
    ///     edge.
    package init(left: CGFloat, right: CGFloat, isFilledFromRight: Bool) {
        self.left = left
        self.right = right
        self.isFilledFromRight = isFilledFromRight
    }

    /// Creates the room of a table at the root of the reply, which is the whole reply.
    ///
    /// - Parameter width: The width of the reply in points.
    package init(width: CGFloat) {
        left = 0
        right = width
        isFilledFromRight = nil
    }
}

/// Where the columns of a table lie, and how wide the text of their cells is.
///
/// Columns count from 0 in the order of the source. In a right-to-left table the first column is
/// the rightmost one.
package struct TableColumns: Equatable, Sendable {
    /// The widths in points that the lines of each column's cells wrap at.
    package let widths: [CGFloat]

    /// The space between the edges of a cell and its text.
    package let padding: BlockPadding

    /// Whether the columns run from right to left.
    package let isRightToLeft: Bool

    /// Where the columns lie with the padding of their cells, in points from the left edge of the
    /// reply.
    ///
    /// Columns that are wider together than their room go on past its right edge, or past its left
    /// edge in a right-to-left table.
    package let extent: Range<CGFloat>

    /// Whether the columns are wider together than their room, so that the table scrolls sideways.
    package let scrolls: Bool

    /// The distances in points from the left edge of the reply to the text of each column.
    private let textEdges: [CGFloat]

    /// How far in points rounding can move the sum of the core's single-precision widths past the
    /// width that they fit.
    private static let tolerance: CGFloat = 0.01

    /// The least width in em that the padding of a cell leaves to the text of a column.
    private static let leastTextWidth: CGFloat = 6

    /// Places columns side by side.
    ///
    /// Columns that are wider than their room start at its left edge, or at its right edge in a
    /// right-to-left table. Narrower columns lie at the edge that ``TableRoom/isFilledFromRight``
    /// names. Each column's text starts at a whole point, so that the edges of the columns stay
    /// sharp. That point lies at the exact place or left of it, because a point to the right could
    /// push the text of the last column under the border. When the padding is too small for such a
    /// step to the left, a column starts right where its own padding or the text beside it ends.
    ///
    /// - Parameters:
    ///   - widths: The widths in points of the text of each column.
    ///   - padding: The space between the edges of a cell and its text.
    ///   - isRightToLeft: Whether the first column is the rightmost one.
    ///   - room: The part of the reply's width that the columns can take.
    package init(
        widths: [CGFloat],
        padding: BlockPadding,
        isRightToLeft: Bool,
        room: TableRoom
    ) {
        self.padding = padding
        self.isRightToLeft = isRightToLeft
        let sides = padding.left + padding.right
        let total = widths.reduce(0) { $0 + $1 + sides }
        scrolls = total > room.width + Self.tolerance
        let whole = (total - Self.tolerance).rounded(.up)
        let size = max(0, scrolls ? whole : min(whole, room.width))
        let isAtRight = scrolls ? isRightToLeft : room.isFilledFromRight ?? isRightToLeft
        extent = isAtRight ? (room.right - size)..<room.right : room.left..<(room.left + size)
        self.widths = widths
        var edges = [CGFloat](repeating: 0, count: widths.count)
        var edge = (isAtRight ? room.right - total : room.left) + padding.left + Self.tolerance
        var end = extent.lowerBound + padding.left
        for position in widths.indices {
            let column = isRightToLeft ? widths.count - 1 - position : position
            edges[column] = max(end, edge.rounded(.down))
            end = edges[column] + widths[column]
            edge += widths[column] + sides
        }
        textEdges = edges
    }

    /// Sets the widths of a table's columns from the text of its cells, with the core's rules.
    ///
    /// The columns run from right to left when the first letter of the table belongs to
    /// right-to-left text. When the core fails, the columns share their room equally, but none is
    /// narrower than a part of a formula that no line can break.
    ///
    /// When some text has to wrap and the padding leaves less than 6 em beside it, the columns fit
    /// more room than they have. They then keep space for text, and the table scrolls.
    ///
    /// - Parameters:
    ///   - rows: The measures of the cells of each row, with the header row first and one cell for
    ///     each column in it. A later row can hold fewer cells.
    ///   - room: The part of the reply's width that the columns can take.
    ///   - pointSize: The point size of the table's text.
    ///   - padding: The space between the edges of a cell and its text.
    package init(
        fitting rows: [TableRowMeasures],
        room: TableRoom,
        pointSize: CGFloat,
        padding: BlockPadding
    ) {
        let count = rows.first?.cells.count ?? 0
        var texts = [CGFloat](repeating: 0, count: count)
        var pieces = texts
        var cells: [RmdCellWidths] = []
        cells.reserveCapacity(rows.reduce(0) { $0 + min(count, $1.cells.count) })
        for row in rows {
            for (column, cell) in row.cells.prefix(count).enumerated() {
                texts[column] = max(texts[column], cell.text)
                pieces[column] = max(pieces[column], cell.piece)
                cells.append(
                    RmdCellWidths(
                        column: UInt32(column),
                        text: Float(cell.text),
                        word: Float(cell.word),
                        piece: Float(cell.piece)
                    )
                )
            }
        }
        let sides = padding.left + padding.right
        let fits = texts.reduce(0) { $0 + $1 + sides } <= room.width + Self.tolerance
        let least = fits ? 0 : sides + Self.leastTextWidth * pointSize
        let fittedWidth = max(room.width, least)
        let metrics = RmdTableMetrics(
            width: Float(fittedWidth + Self.tolerance / 2),
            point_size: Float(pointSize),
            cell_padding: Float(sides)
        )
        var fitted = [Float](repeating: 0, count: count)
        let status = rmd_table_column_widths(cells, cells.count, count, metrics, &fitted)
        let equal = max(0, fittedWidth / CGFloat(max(1, count)) - sides)
        self.init(
            widths: status == RMD_OK ? fitted.map { CGFloat($0) } : pieces.map { max($0, equal) },
            padding: padding,
            isRightToLeft: rows.lazy.compactMap(\.isRightToLeft).first ?? false,
            room: room
        )
    }

    /// Returns the distance in points from the left edge of the reply to the text of a column.
    package func textEdge(ofColumn column: Int) -> CGFloat {
        textEdges[column]
    }

    /// Returns the columns whose left edges, with the padding of their cells, lie between two
    /// horizontal places.
    ///
    /// - Parameters:
    ///   - left: The distance in points from the left edge of the reply to the first place.
    ///   - right: The distance to the second place, which does not lie left of the first.
    /// - Returns: The columns in the order of the source, without one that starts at a place itself.
    package func columns(startingBetween left: CGFloat, and right: CGFloat) -> Range<Int> {
        let left = left + padding.left
        let right = right + padding.left
        let columns = textEdges.indices
        let first = columns.partitioningIndex {
            isRightToLeft ? textEdges[$0] < right : textEdges[$0] > left
        }
        let end = columns.partitioningIndex {
            isRightToLeft ? textEdges[$0] <= left : textEdges[$0] >= right
        }
        return first..<max(first, end)
    }

    /// Returns the column nearest to a horizontal place.
    ///
    /// - Parameters:
    ///   - x: The distance in points from the left edge of the reply.
    ///   - count: The number of columns to look at, from the first one on.
    /// - Returns: A column below `count`, or 0 when the table has no columns.
    package func column(nearestTo x: CGFloat, among count: Int) -> Int {
        let distances = zip(textEdges, widths).prefix(count).map { edge, width in
            max(edge - padding.left - x, x - (edge + width + padding.right), 0)
        }
        return distances.indices.min { distances[$0] < distances[$1] } ?? 0
    }
}
