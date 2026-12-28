import CRorkMarkdown
import CoreGraphics

/// The widths of the text of a table's cells and the columns that fit them.
///
/// A block keeps this value with the rows that it shows. A change to the table then measures only
/// the rows that it changed.
package struct MeasuredTable: Sendable {
    /// The columns that the rows were last laid out in.
    package let columns: TableColumns

    /// The number of rows from the top that did not change since the core measured the table.
    private(set) var unchangedRowCount: Int

    /// The core's widths and columns.
    let measures: CoreTableMeasures

    /// Takes the measures of a table whose rows have not changed since.
    ///
    /// - Parameters:
    ///   - measures: The core's widths and columns.
    ///   - rowCount: The number of rows of the table.
    ///   - padding: The space between the edges of a cell and its text.
    init(_ measures: CoreTableMeasures, rowCount: Int, padding: BlockPadding) {
        columns = withExtendedLifetime(measures) {
            TableColumns(measures.contents, padding: padding)
        }
        unchangedRowCount = rowCount
        self.measures = measures
    }

    /// Whether the columns were fitted to only some of the rows.
    ///
    /// A row can then be taller in them than it ends up.
    package var isEstimate: Bool { measures.contents.is_estimate }

    /// Records that a row and every row after it changed.
    package mutating func discardRows(from row: Int) {
        unchangedRowCount = min(unchangedRowCount, row)
    }
}

extension TableColumns {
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
