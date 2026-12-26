import UIKit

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
