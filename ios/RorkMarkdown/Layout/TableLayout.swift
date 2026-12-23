package import UIKit

/// The widths of the text of a table's cells and the columns that fit them.
///
/// A block keeps this value with the rows that it shows. A change to the table then measures only
/// the rows that it changed.
package struct MeasuredTable: Sendable {
    /// The measures of the rows from the header row on.
    ///
    /// A row whose text got narrower keeps its widest measures until the reply gets another width.
    package let rows: [TableRowMeasures]

    /// The measures of the text of those narrower rows, by the index of the row.
    fileprivate let narrowerRows: [Int: TableRowMeasures]

    /// The number of rows from the top that did not change since they were measured.
    ///
    /// The measures after them belong to earlier text. A row that streams in keeps them as its
    /// least widths, so that its columns do not move back when text such as the source of a link
    /// gets shorter.
    package private(set) var currentRowCount: Int

    /// The columns that the rows were last laid out in.
    package let columns: TableColumns

    /// The width of the reply in points that the columns were fitted to.
    package let width: CGFloat

    /// Records that a row and every row after it changed.
    package mutating func discardRows(from row: Int) {
        currentRowCount = min(currentRowCount, row)
    }

    fileprivate init(
        rows: [TableRowMeasures],
        narrowerRows: [Int: TableRowMeasures],
        columns: TableColumns,
        width: CGFloat
    ) {
        self.rows = rows
        self.narrowerRows = narrowerRows
        currentRowCount = rows.count
        self.columns = columns
        self.width = width
    }
}

/// The layout of a table's rows in columns that fit the text of all of them.
package struct TableLayout {
    /// The measures and the columns that the rows lie in.
    package let measured: MeasuredTable

    /// The most rows that a frame lays out at once, which is at least 1.
    ///
    /// Without a limit, the many cells of a wide table could stall the frame.
    package var largestFrameRowCount: Int {
        max(1, Self.largestCellCount / max(1, measured.columns.widths.count))
    }

    /// The most cells that a layout with a limited length of source measures, and the most that a
    /// frame lays out.
    ///
    /// The parser fills short rows with empty cells, so a table can have many more cells than its
    /// source suggests. Measuring 3,010 cells took 60 to 70 ms on an Apple M5 Max (2026-12-22).
    private static let largestCellCount = 256

    private let units: ArraySlice<LayoutUnit>
    private let style: TableStyle
    private let layOut: TableRow.CellLayout

    /// The rows that this layout measured, which follow the rows with earlier measures.
    private let measuredRows: [TableRow]

    /// Measures the rows of a table that have no measures yet and fits the columns to all rows.
    ///
    /// At a new width, the columns fit the text of the rows as if the table had never been wider.
    ///
    /// The time grows with the text of the rows to measure and with the number of all cells. With a
    /// `maximumRowLength`, the result is `nil` when one of those rows holds more source, when all of
    /// them hold more than twice as much or when they have more than ``largestCellCount`` cells. It
    /// is also `nil` when the header row alone has more cells, even if every row has measures, and
    /// when `shouldContinue` returns `false` before a row.
    ///
    /// - Parameters:
    ///   - units: Every unit of the table, each of which holds one row.
    ///   - earlier: The measures from the table's latest layout in the same style, or `nil` to
    ///     measure every row.
    ///   - width: The width of the reply in points.
    ///   - style: The style of the text.
    ///   - maximumRowLength: The most UTF-16 code units of source in a row to measure.
    ///   - shouldContinue: Whether to go on. The layout asks before it measures each row.
    ///   - layOut: Lays out the text of a cell.
    package init?(
        units: ArraySlice<LayoutUnit>,
        earlier: MeasuredTable?,
        width: CGFloat,
        style: LayoutStyle,
        maximumRowLength: Int = .max,
        while shouldContinue: () -> Bool = { true },
        layOut: @escaping TableRow.CellLayout
    ) {
        self.units = units
        self.style = style.table
        self.layOut = layOut
        if maximumRowLength != .max, let header = units.first,
            Self.cellCount(of: header) > Self.largestCellCount
        {
            return nil
        }
        let known = min(earlier?.currentRowCount ?? 0, units.count)
        if let earlier, known == units.count, known == earlier.rows.count, width == earlier.width {
            measured = earlier
            measuredRows = []
            return
        }
        if maximumRowLength != .max {
            var length = 0
            var cellCount = 0
            for unit in units.dropFirst(known) {
                length += unit.sourceLength
                cellCount += Self.cellCount(of: unit)
                guard unit.sourceLength <= maximumRowLength, length <= 2 * maximumRowLength,
                    cellCount <= Self.largestCellCount
                else {
                    return nil
                }
            }
        }
        let isResized = earlier.map { $0.width != width } ?? false
        var narrowerRows = (earlier?.narrowerRows ?? [:]).filter { $0.key < known }
        var rows = Array((earlier?.rows ?? []).prefix(known))
        if isResized {
            for (index, measures) in narrowerRows {
                rows[index] = measures
            }
            narrowerRows = [:]
        }
        rows.reserveCapacity(units.count)
        var measuredRows: [TableRow] = []
        measuredRows.reserveCapacity(units.count - known)
        for unit in units.dropFirst(known) {
            guard shouldContinue() else {
                return nil
            }
            var row = TableRow(unit: unit, layOut: layOut)
            var measures = row.measure()
            if let earlier, !isResized, rows.count < earlier.rows.count {
                let current = measures
                measures.widen(to: earlier.rows[rows.count])
                narrowerRows[rows.count] = measures == current ? nil : current
            }
            measuredRows.append(row)
            rows.append(measures)
        }
        self.measuredRows = measuredRows
        let columns = TableColumns(
            fitting: rows,
            width: width,
            pointSize: style.tableText.font.pointSize,
            padding: style.table.cellPadding
        )
        measured = MeasuredTable(
            rows: rows,
            narrowerRows: narrowerRows,
            columns: columns,
            width: width
        )
    }

    /// Returns how many cells a row has.
    private static func cellCount(of unit: LayoutUnit) -> Int {
        unit.block.records.count { $0.kind == .cell }
    }

    /// Lays out one row.
    ///
    /// - Parameters:
    ///   - index: The index of the row in the table, from 0 for the header row.
    ///   - minimumHeight: The least height of the row in points.
    /// - Returns: The row in the columns of ``measured``.
    package func row(_ index: Int, minimumHeight: CGFloat = 0) -> TableRowLayout {
        let first = units.count - measuredRows.count
        let row =
            index < first
            ? TableRow(unit: units[units.startIndex + index], layOut: layOut)
            : measuredRows[index - first]
        return row.layout(
            in: measured.columns,
            measures: measured.rows[index],
            style: style,
            minimumHeight: minimumHeight
        )
    }
}
