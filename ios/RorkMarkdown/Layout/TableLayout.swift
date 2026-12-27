import CRorkMarkdown
package import UIKit

/// The widths of the text of a table's cells and the columns that fit them.
///
/// A block keeps this value with the rows that it shows. A change to the table then measures only
/// the rows that it changed.
package struct MeasuredTable: Sendable {
    /// The columns that the rows were last laid out in.
    package let columns: TableColumns

    /// The number of rows from the top that did not change since the core measured the table.
    fileprivate private(set) var unchangedRowCount: Int

    /// The core's widths and columns, or `nil` when the core could not measure the table.
    fileprivate let measures: CoreTableMeasures?

    /// Whether the columns were fitted to only some of the rows.
    ///
    /// A row can then be taller in them than it ends up.
    package var isEstimate: Bool { measures?.contents.is_estimate ?? false }

    /// Records that a row and every row after it changed.
    package mutating func discardRows(from row: Int) {
        unchangedRowCount = min(unchangedRowCount, row)
    }

    /// Returns the widths that the text in the cells of a row had when the core measured the table,
    /// or nothing for a row that it measured only for an estimate, or not at all.
    func cells(ofRow row: Int) -> [RmdCellWidths] {
        measures?.cells(ofRow: row) ?? []
    }
}

/// The layout of a table's rows in columns that fit the text of all of them.
///
/// The widths of the columns depend on the text of every row. A view that has to show the first
/// rows of a long table at once cannot wait for that, so the core can also estimate the columns
/// from a few rows, as
/// ``init(elements:earlier:availableWidth:style:sourceFormulas:showing:maximumRowLength:while:)``
/// describes.
package struct TableLayout {
    /// The widths and the columns that the rows lie in.
    package let measured: MeasuredTable

    /// Whether the columns fit the text of every row, instead of an estimate from some rows.
    package var fitsEveryRow: Bool {
        !measured.isEstimate
    }

    /// The most rows that a frame lays out at once, which is at least 1.
    package var largestFrameRowCount: Int {
        measured.measures?.contents.largest_frame_row_count ?? 1
    }

    private let elements: ArraySlice<TextElement>
    private let style: CoreLayoutStyle
    private let sourceFormulas: Set<UInt32>

    /// The rows with cells that this layout laid out already, by their index in the table.
    private var measuredRows: [Int: TableRow]

    /// Measures the rows of a table that have no widths yet and fits the columns to all rows.
    ///
    /// In a room of another width, the columns fit the text of the rows as if the table had never
    /// been wider. The time grows with the text of the rows to measure and with the number of all
    /// cells.
    ///
    /// With a `maximumRowLength`, a table with too much to measure gets an estimate of its columns
    /// instead, and ``fitsEveryRow`` is `false`. The core measures the rows at the top, the rows
    /// that show and the cells with the longest text for it. An estimate in `earlier` stays while
    /// the table has the same room and as many columns, so that new rows lie in line with those
    /// that show already.
    ///
    /// The result is `nil` when the table waits for a later layout. It waits when an estimate would
    /// need a header row with too much source or too many cells for a frame, when it needs an
    /// estimate and `shown` is `nil`, and when `shouldContinue` returns `false`. A table that the
    /// core cannot measure has no columns, and its rows no text.
    ///
    /// - Parameters:
    ///   - elements: Every element of the table, each of which holds one row.
    ///   - earlier: The measures from the table's latest layout in the same style, or `nil` to
    ///     measure every row.
    ///   - availableWidth: The part of the document's width that the columns can take.
    ///   - style: The style of the text.
    ///   - sourceFormulas: The formulas that show their source without the core reading them, by
    ///     the offsets of their opening delimiters in the source text.
    ///   - shown: The rows that show, the most important first, or `nil` to get no estimate.
    ///   - maximumRowLength: The most UTF-16 code units of source in a row to measure, or `nil` to
    ///     measure every row however long that takes.
    ///   - shouldContinue: Whether to go on. The layout asks before it measures each row, unless it
    ///     estimates the columns.
    package init?(
        elements: ArraySlice<TextElement>,
        earlier: MeasuredTable?,
        availableWidth: AvailableTableWidth,
        style: CoreLayoutStyle,
        sourceFormulas: Set<UInt32> = [],
        showing shown: [Int]? = nil,
        maximumRowLength: Int? = nil,
        while shouldContinue: () -> Bool = { true }
    ) {
        let table = style.style.table
        var options = RmdTableOptions()
        options.unchanged_row_count = earlier?.unchangedRowCount ?? 0
        options.left = availableWidth.left
        options.right = availableWidth.right
        options.direction =
            availableWidth.isFilledFromRight.map {
                $0 ? RMD_WRITING_DIRECTION_RIGHT_TO_LEFT : RMD_WRITING_DIRECTION_LEFT_TO_RIGHT
            } ?? RMD_WRITING_DIRECTION_NATURAL
        options.point_size = style.style.tableText.font.pointSize
        options.left_padding = table.cellPadding.left
        options.right_padding = table.cellPadding.right
        options.longest_row = maximumRowLength ?? 0
        options.can_estimate = shown != nil
        let (measures, rows) = withoutActuallyEscaping(shouldContinue) { shouldContinue in
            let cells = CellMeasuring(while: shouldContinue) { row in
                TableRow(
                    element: elements[elements.startIndex + row],
                    style: style,
                    sourceFormulas: sourceFormulas
                )
            }
            let measures = cells.measures(
                of: elements,
                earlier: earlier?.measures,
                showing: shown ?? [],
                options: options
            )
            return (measures, cells.rows)
        }
        switch measures {
        case .success(nil):
            return nil
        case .success(let measures?):
            measured = MeasuredTable(
                columns: TableColumns(measures, padding: table.cellPadding),
                unchangedRowCount: elements.count,
                measures: measures
            )
        case .failure:
            measured = MeasuredTable(
                columns: TableColumns(
                    widths: [],
                    padding: table.cellPadding,
                    isRightToLeft: false,
                    extent: availableWidth.left..<availableWidth.left,
                    scrolls: false,
                    textEdges: []
                ),
                unchangedRowCount: elements.count,
                measures: nil
            )
        }
        self.elements = elements
        self.style = style
        self.sourceFormulas = sourceFormulas
        measuredRows = rows
    }

    /// Returns whether the columns have room for all the text of a row.
    ///
    /// A column can hold only narrow letters in the rows that an estimate measured. A wide character
    /// in another row would then lie over the next column. A formula in such a row can also have a
    /// part that no line can break and that is wider than its column.
    ///
    /// - Parameter index: The index of the row in the table, from 0 for the header row.
    /// - Returns: `false` if an estimated column narrower than 2 em cannot hold the row's text on
    ///   one line, or if an estimated column of any width cannot hold a part of a formula.
    package mutating func hasRoom(forRow index: Int) -> Bool {
        guard measured.isEstimate else {
            return true
        }
        var row = row(at: index)
        let hasRoom = row.fits(measured.columns, cells: measured.cells(ofRow: index))
        measuredRows[index] = row
        return hasRoom
    }

    /// Returns a row with what this layout knows of it already.
    private func row(at index: Int) -> TableRow {
        measuredRows[index]
            ?? TableRow(
                element: elements[elements.startIndex + index],
                style: style,
                sourceFormulas: sourceFormulas
            )
    }

    /// Lays out one row.
    ///
    /// - Parameters:
    ///   - index: The index of the row in the table, from 0 for the header row.
    ///   - minimumHeight: The least height of the row in points.
    /// - Returns: The row in the columns of ``measured``.
    package func row(_ index: Int, minimumHeight: CGFloat = 0) -> TableRowLayout {
        row(at: index).layout(
            in: measured.columns,
            cells: measured.cells(ofRow: index),
            minimumHeight: minimumHeight
        )
    }
}

/// Lays out the cells that the core asks for while it measures a table.
private final class CellMeasuring {
    /// The rows whose cells the core has asked for, by their index in the table.
    private(set) var rows: [Int: TableRow] = [:]

    /// The cells that the core reads until it asks for others.
    private var latest: CoreTableRow?

    private let row: (Int) -> TableRow
    private let shouldContinue: () -> Bool

    /// Creates an object for one table.
    ///
    /// - Parameters:
    ///   - shouldContinue: Whether to measure the next row.
    ///   - row: Returns the row at an index in the table.
    init(while shouldContinue: @escaping () -> Bool, row: @escaping (Int) -> TableRow) {
        self.row = row
        self.shouldContinue = shouldContinue
    }

    /// Lets the core measure a table.
    ///
    /// - Parameters:
    ///   - elements: Every element of the table, each of which holds one row.
    ///   - earlier: The measures from the table's latest layout in the same style.
    ///   - shown: The rows that show, the most important first.
    ///   - options: The other options without callbacks.
    /// - Returns: The measures, or `nil` when the table waits for a later layout.
    func measures(
        of elements: ArraySlice<TextElement>,
        earlier: CoreTableMeasures?,
        showing shown: [Int],
        options: RmdTableOptions
    ) -> Result<CoreTableMeasures?, CoreFontState.Failure> {
        var options = options
        options.context = Unmanaged.passUnretained(self).toOpaque()
        options.measure_cells = { context, row, column in
            guard let context else {
                return nil
            }
            return CellMeasuring.at(context).measure(row: row, column: column)
        }
        options.should_continue = { context in
            guard let context else {
                return false
            }
            return CellMeasuring.at(context).shouldContinue()
        }
        var measures: OpaquePointer?
        let status = withExtendedLifetime((self, earlier)) {
            TextElement.withPointers(to: elements) { elements in
                shown.withUnsafeBufferPointer { shown in
                    options.earlier = earlier?.pointer
                    options.shown_rows = shown.baseAddress
                    options.shown_row_count = shown.count
                    return rmd_table_measures_create(elements, elements.count, &options, &measures)
                }
            }
        }
        latest = nil
        guard status == RMD_OK else {
            return .failure(.status(status))
        }
        guard let measures else {
            return .success(nil)
        }
        do {
            return .success(try CoreTableMeasures(taking: measures))
        } catch {
            return .failure(error)
        }
    }

    /// Returns the object that a callback has as its context.
    private static func at(_ context: UnsafeMutableRawPointer) -> CellMeasuring {
        Unmanaged<CellMeasuring>.fromOpaque(context).takeUnretainedValue()
    }

    /// Lays out one cell of a row, or all of them for `RMD_NO_INDEX`, on lines that do not wrap.
    private func measure(row index: Int, column: UInt32) -> OpaquePointer? {
        if column == RMD_NO_INDEX {
            var row = row(index)
            latest = row.measure()
            rows[index] = row
        } else {
            latest = row(index).measure(column: Int(column))
        }
        return latest?.pointer
    }
}

extension TableColumns {
    /// Reads the columns that the core fitted to a table.
    fileprivate init(_ measures: CoreTableMeasures, padding: BlockPadding) {
        let contents = measures.contents
        let left = CGFloat(contents.left)
        self.init(
            widths: measures.columns.map { CGFloat($0.width) },
            padding: padding,
            isRightToLeft: contents.is_right_to_left,
            extent: left..<max(left, CGFloat(contents.right)),
            scrolls: contents.scrolls,
            textEdges: measures.columns.map { CGFloat($0.left) }
        )
    }
}
