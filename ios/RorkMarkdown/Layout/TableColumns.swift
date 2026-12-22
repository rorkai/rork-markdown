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

    /// Creates the measures of a cell from its widths.
    package init(text: CGFloat, word: CGFloat) {
        self.text = text
        self.word = word
    }

    /// Measures a cell that is laid out on lines that do not wrap.
    ///
    /// The core finds the words. The layout measures them, so that the widths come from the engine
    /// that draws the cell.
    ///
    /// - Parameters:
    ///   - layout: The cell's text, with its lines at the left edge.
    ///   - isHeader: Whether the cell belongs to the header row.
    package init(of layout: any UnitLayout, isHeader: Bool) {
        text = layout.contentWidth
        word = 0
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
            for parts in layout.extents(of: ranges, onLine: line) {
                word = max(word, Self.width(of: parts).rounded(.up))
            }
        }
        word = min(word, text)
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
        TableCellMeasures(text: max(text, other.text), word: max(word, other.word))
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

    /// The width in points of all columns with the padding of their cells, or of the reply when
    /// that is larger.
    package let contentWidth: CGFloat

    /// The distances in points from the left edge of the reply to the text of each column.
    private let textEdges: [CGFloat]

    /// How far in points rounding can move the sum of the core's single-precision widths past the
    /// width that they fit.
    private static let tolerance: CGFloat = 0.01

    /// Places columns side by side.
    ///
    /// The columns start at the left edge of the reply, or at its right edge in a right-to-left
    /// table. Each column's text starts at a whole point, so that the edges of the columns stay
    /// sharp.
    ///
    /// - Parameters:
    ///   - widths: The widths in points of the text of each column.
    ///   - padding: The space between the edges of a cell and its text.
    ///   - isRightToLeft: Whether the first column is the rightmost one.
    ///   - width: The width of the reply in points.
    package init(
        widths: [CGFloat],
        padding: BlockPadding,
        isRightToLeft: Bool,
        width: CGFloat
    ) {
        self.widths = widths
        self.padding = padding
        self.isRightToLeft = isRightToLeft
        let sides = padding.left + padding.right
        let total = widths.reduce(0) { $0 + $1 + sides }
        contentWidth = max(width, (total - Self.tolerance).rounded(.up))
        var edges: [CGFloat] = []
        var edge = isRightToLeft ? contentWidth : 0
        for width in widths {
            if isRightToLeft {
                edge -= width + sides
                edges.append((edge + padding.left).rounded())
            } else {
                edges.append((edge + padding.left).rounded())
                edge += width + sides
            }
        }
        textEdges = edges
    }

    /// Sets the widths of a table's columns from the text of its cells, with the core's rules.
    ///
    /// The columns run from right to left when the first letter of the table belongs to
    /// right-to-left text. When the core fails, the columns share the width of the reply equally.
    ///
    /// A table does not scroll sideways, so columns that are wider than the reply together shrink
    /// to its width, each in proportion to its own. A column keeps at least 1 em, so a table with
    /// very many columns ends past the edge of the reply.
    ///
    /// - Parameters:
    ///   - rows: The measures of the cells of each row, with the header row first and one cell for
    ///     each column in it. A later row can hold fewer cells.
    ///   - width: The width of the reply in points.
    ///   - pointSize: The point size of the table's text.
    ///   - padding: The space between the edges of a cell and its text.
    package init(
        fitting rows: [TableRowMeasures],
        width: CGFloat,
        pointSize: CGFloat,
        padding: BlockPadding
    ) {
        let count = rows.first?.cells.count ?? 0
        var cells: [RmdCellWidths] = []
        cells.reserveCapacity(rows.reduce(0) { $0 + min(count, $1.cells.count) })
        for row in rows {
            for (column, cell) in row.cells.prefix(count).enumerated() {
                cells.append(
                    RmdCellWidths(
                        column: UInt32(column),
                        text: Float(cell.text),
                        word: Float(cell.word)
                    )
                )
            }
        }
        let sides = padding.left + padding.right
        let metrics = RmdTableMetrics(
            width: Float(width),
            point_size: Float(pointSize),
            cell_padding: Float(sides)
        )
        var fitted = [Float](repeating: 0, count: count)
        let status = rmd_table_column_widths(cells, cells.count, count, metrics, &fitted)
        let equal = max(0, width / CGFloat(max(1, count)) - sides)
        var widths = fitted.map { status == RMD_OK ? CGFloat($0) : equal }
        let room = max(0, width - CGFloat(count) * sides)
        if widths.reduce(0, +) > room + Self.tolerance {
            widths = Self.shrink(widths, to: room, least: pointSize)
        }
        self.init(
            widths: widths,
            padding: padding,
            isRightToLeft: rows.lazy.compactMap(\.isRightToLeft).first ?? false,
            width: width
        )
    }

    /// Shrinks widths in proportion until they add up to another width.
    ///
    /// A width that would get smaller than the least one stays at the least one, or as it is when
    /// it was smaller before. If the least widths need more room, the result is wider than asked.
    private static func shrink(
        _ widths: [CGFloat],
        to total: CGFloat,
        least: CGFloat
    ) -> [CGFloat] {
        var shrunk = widths
        var wide = Array(widths.indices)
        var room = total
        while !wide.isEmpty {
            let scale = max(0, room) / wide.reduce(0) { $0 + widths[$1] }
            let narrow = wide.filter { widths[$0] * scale < least }
            guard !narrow.isEmpty else {
                for index in wide {
                    shrunk[index] = widths[index] * scale
                }
                break
            }
            for index in narrow {
                shrunk[index] = min(widths[index], least)
                room -= shrunk[index]
            }
            wide.removeAll { widths[$0] * scale < least }
        }
        return shrunk
    }

    /// Returns the distance in points from the left edge of the reply to the text of a column.
    package func textEdge(ofColumn column: Int) -> CGFloat {
        textEdges[column]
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
