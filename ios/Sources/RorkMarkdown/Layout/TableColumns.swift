package import CoreGraphics

/// The part of the document's width that a table can take.
package struct AvailableTableWidth: Equatable, Sendable {
    /// The distance in points from the left edge of the document to the left edge of the room.
    package let left: CGFloat

    /// The distance in points from the left edge of the document to the right edge of the room.
    package let right: CGFloat

    /// Whether a table that is narrower than the room lies at its right edge.
    ///
    /// It is `nil` when the direction of the table decides, as at the root of the document.
    package let isFilledFromRight: Bool?

    /// The width of the room in points.
    package var width: CGFloat { right - left }

    /// Creates the room beside the text of lists and quotes.
    ///
    /// - Parameters:
    ///   - left: The distance in points from the left edge of the document to the left edge of the
    ///     room.
    ///   - right: The distance to the right edge of the room, which is not smaller than `left`.
    ///   - isFilledFromRight: Whether a table that is narrower than the room lies at its right
    ///     edge.
    package init(left: CGFloat, right: CGFloat, isFilledFromRight: Bool) {
        self.left = left
        self.right = right
        self.isFilledFromRight = isFilledFromRight
    }

    /// Creates the room of a table at the root of the document, which is the whole document.
    ///
    /// - Parameter width: The width of the document in points.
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
