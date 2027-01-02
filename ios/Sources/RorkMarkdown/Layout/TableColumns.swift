import CRorkMarkdown
package import CoreGraphics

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
    /// document.
    ///
    /// Columns that are wider together than their room go on past its right edge, or past its left
    /// edge in a right-to-left table.
    package let extent: Range<CGFloat>

    /// Whether the columns are wider together than their room, so that the table scrolls sideways.
    package let scrolls: Bool

    /// The distances in points from the left edge of the document to the text of each column.
    let textEdges: [CGFloat]

    /// Returns the distance in points from the left edge of the document to the text of a column.
    package func textEdge(ofColumn column: Int) -> CGFloat {
        textEdges[column]
    }

    /// Returns where the text of a column can lie, in points from the left edge of the document.
    func textExtent(ofColumn column: Int) -> ClosedRange<CGFloat> {
        textEdges[column]...textEdges[column] + widths[column]
    }

    /// Returns the columns whose left edges, with the padding of their cells, lie between two
    /// horizontal places.
    ///
    /// - Parameters:
    ///   - left: The distance in points from the left edge of the document to the first place.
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
    ///   - x: The distance in points from the left edge of the document.
    ///   - count: The number of columns to look at, from the first one on.
    /// - Returns: A column below `count`, or 0 when the table has no columns.
    package func column(nearestTo x: CGFloat, among count: Int) -> Int {
        let distances = zip(textEdges, widths).prefix(count).map { edge, width in
            max(edge - padding.left - x, x - (edge + width + padding.right), 0)
        }
        return distances.indices.min { distances[$0] < distances[$1] } ?? 0
    }
}

/// The columns of a table while a card shows a part of them.
struct ShownColumns {
    let columns: TableColumns

    /// How many points of the table the reader sees.
    let visibleWidth: CGFloat
}

extension TableColumns {
    /// Returns how far to scroll the table so that its text stays where the reader sees it, once
    /// these columns take the place of other ones.
    ///
    /// The first column that shows at least half of its width keeps its place, as
    /// `rmd_table_adjusted_offset` describes.
    ///
    /// - Parameters:
    ///   - offset: How far in points the reader scrolled the table to the right from its start,
    ///     which is negative in a right-to-left table.
    ///   - earlier: The columns that the table had at that offset.
    /// - Returns: The offset for these columns, which can lie past the end of the table.
    func adjustedOffset(_ offset: CGFloat, from earlier: ShownColumns) -> CGFloat {
        guard offset != 0, self != earlier.columns else {
            return offset
        }
        let width = earlier.visibleWidth
        var adjusted = 0.0
        _ = earlier.columns.withContents { earlier in
            withContents { latest in
                rmd_table_adjusted_offset(offset, width, &earlier, &latest, &adjusted)
            }
        }
        return adjusted
    }

    /// Calls a closure with the columns as the core reads them, which stay valid until it returns.
    private func withContents<Result>(_ body: (inout RmdTableContents) -> Result) -> Result {
        zip(textEdges, widths).map { RmdColumn(left: $0, width: $1) }
            .withUnsafeBufferPointer { columns in
                var contents = RmdTableContents(
                    columns: columns.baseAddress,
                    column_count: columns.count,
                    left: extent.lowerBound,
                    right: extent.upperBound,
                    is_right_to_left: isRightToLeft,
                    scrolls: scrolls
                )
                return body(&contents)
            }
    }

    /// Reads the columns that the core fitted to a table, while it keeps their measures.
    init(_ contents: RmdTableContents, padding: BlockPadding) {
        let columns = UnsafeBufferPointer(start: contents.columns, count: contents.column_count)
        let left = CGFloat(contents.left)
        self.init(
            widths: columns.map { CGFloat($0.width) },
            padding: padding,
            isRightToLeft: contents.is_right_to_left,
            extent: left..<max(left, CGFloat(contents.right)),
            scrolls: contents.scrolls,
            textEdges: columns.map { CGFloat($0.left) }
        )
    }
}
