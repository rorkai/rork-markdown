package import UIKit

/// The widths of the text of a table's cells and the columns that fit them.
///
/// A block keeps this value with the rows that it shows. A change to the table then measures only
/// the rows that it changed.
package struct MeasuredTable: Sendable {
    /// The measures of the rows from the header row on.
    ///
    /// A row whose text got narrower keeps its widest measures until its room gets another width.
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

    /// The part of the reply's width that the columns were fitted to.
    package let room: TableRoom

    /// Whether the columns were fitted to only some of the rows.
    ///
    /// A row can then be taller in them than it ends up.
    package let isEstimate: Bool

    /// Records that a row and every row after it changed.
    package mutating func discardRows(from row: Int) {
        currentRowCount = min(currentRowCount, row)
    }

    fileprivate init(
        rows: [TableRowMeasures],
        narrowerRows: [Int: TableRowMeasures],
        currentRowCount: Int,
        columns: TableColumns,
        room: TableRoom,
        isEstimate: Bool
    ) {
        self.rows = rows
        self.narrowerRows = narrowerRows
        self.currentRowCount = currentRowCount
        self.columns = columns
        self.room = room
        self.isEstimate = isEstimate
    }
}

/// The layout of a table's rows in columns that fit the text of all of them.
///
/// The widths of the columns depend on the text of every row. A view that has to show the first
/// rows of a long table at once cannot wait for that, so this layout can also estimate the columns
/// from a few rows, as
/// ``init(units:earlier:room:style:sourceFormulas:showing:maximumRowLength:while:)`` describes.
package struct TableLayout {
    /// The measures and the columns that the rows lie in.
    package let measured: MeasuredTable

    /// Whether the columns fit the text of every row, instead of an estimate from some rows.
    package var fitsEveryRow: Bool {
        !measured.isEstimate
    }

    /// The most rows that a frame lays out at once, which is at least 1.
    ///
    /// Without a limit, the many cells of a wide table could stall the frame.
    package var largestFrameRowCount: Int {
        max(1, Self.largestSample / max(1, measured.columns.widths.count))
    }

    /// The most cells that a layout measures when it can estimate the columns instead, and the most
    /// that a frame lays out.
    ///
    /// The four rows at the top and the longest texts count too. A screen of an iPhone shows about 20
    /// rows, so an estimate of up to 9 columns has room for every row that shows, unless their
    /// source is too long.
    private static let largestSample = 256

    /// The number of rows at the top that an estimate measures first.
    ///
    /// The header row and the start of the table decide on which side the first column lies.
    private static let sampledTopRowCount = 4

    /// The most cells that an estimate measures in each column because their text is the longest.
    ///
    /// The length counts half ems, so the longest text by that count need not be the widest one.
    private static let longestTextCount = 4

    /// The most rows whose cells an estimate compares by the length of their text.
    private static let comparedRowCount = 2_048

    /// The most records of those rows that an estimate reads.
    ///
    /// One row can hold any number of links and emphasized words. An estimate passes over a row
    /// that would exceed the limit.
    private static let comparedRecordCount = 65_536

    private let units: ArraySlice<LayoutUnit>
    private let style: CoreLayoutStyle
    private let sourceFormulas: Set<UInt32>

    /// The rows with cells that this layout laid out already, by their index in the table.
    private var measuredRows: [Int: TableRow]

    /// Measures the rows of a table that have no measures yet and fits the columns to all rows.
    ///
    /// In a room of another width, the columns fit the text of the rows as if the table had never
    /// been wider.
    ///
    /// The time grows with the text of the rows to measure and with the number of all cells.
    ///
    /// With a `maximumRowLength`, a table with too much to measure gets an estimate of its columns
    /// instead. That is a table with a longer row to measure, with more than twice as much source
    /// in all of them or with more than ``largestSample`` cells. An estimate in `earlier` stays, so
    /// that new rows lie in line with those that show already. Otherwise the layout measures the
    /// rows at the top, the rows that show and the cells with the longest text in each column.
    /// ``fitsEveryRow`` is then `false`. If the table has too many rows to look at, each column is at
    /// least 1 em wide, because a row that the estimate passed over can hold text in a column that
    /// seemed empty.
    ///
    /// The result is `nil` when an estimate needs a header row that holds more source than
    /// `maximumRowLength` or more than half as many cells as ``largestSample``. A table that
    /// needs an estimate also gives `nil` when `shown` is `nil`. With a `maximumRowLength`, a header
    /// row of more than ``largestSample`` cells makes the result `nil`, even if every row has
    /// measures. For a table that needs no estimate, it is `nil` when `shouldContinue` returns
    /// `false` before a row.
    ///
    /// - Parameters:
    ///   - units: Every unit of the table, each of which holds one row.
    ///   - earlier: The measures from the table's latest layout in the same style, or `nil` to
    ///     measure every row.
    ///   - room: The part of the reply's width that the columns can take.
    ///   - style: The style of the text.
    ///   - sourceFormulas: The formulas that show their source without the core reading them, by
    ///     the offsets of their opening delimiters in the reply's source.
    ///   - shown: The rows that show, the most important first, or `nil` to get no estimate.
    ///   - maximumRowLength: The most UTF-16 code units of source in a row to measure, or `nil` to
    ///     measure every row however long that takes.
    ///   - shouldContinue: Whether to go on. The layout asks before it measures each row, unless it
    ///     estimates the columns.
    package init?(
        units: ArraySlice<LayoutUnit>,
        earlier: MeasuredTable?,
        room: TableRoom,
        style: CoreLayoutStyle,
        sourceFormulas: Set<UInt32> = [],
        showing shown: [Int]? = nil,
        maximumRowLength: Int? = nil,
        while shouldContinue: () -> Bool = { true }
    ) {
        self.units = units
        self.style = style
        self.sourceFormulas = sourceFormulas
        func row(_ index: Int) -> TableRow {
            TableRow(
                unit: units[units.startIndex + index],
                style: style,
                sourceFormulas: sourceFormulas
            )
        }
        let columnCount = units.first.map(Self.cellCount) ?? 0
        if maximumRowLength != nil, columnCount > Self.largestSample {
            return nil
        }
        let known = min(earlier?.currentRowCount ?? 0, units.count)
        if let earlier, !earlier.isEstimate, known == units.count, known == earlier.rows.count,
            room == earlier.room
        {
            measured = earlier
            measuredRows = [:]
            return
        }
        var estimateLength: Int?
        if let maximumRowLength,
            (units.count - known) * columnCount > Self.largestSample
                || Self.holdsTooMuch(units.dropFirst(known), maximumRowLength: maximumRowLength)
        {
            guard shown != nil, let header = units.first, header.sourceLength <= maximumRowLength,
                columnCount <= Self.largestSample / 2
            else {
                return nil
            }
            if let earlier, earlier.isEstimate, room == earlier.room,
                earlier.columns.widths.count == columnCount
            {
                measured = earlier
                measuredRows = [:]
                return
            }
            estimateLength = maximumRowLength
        }
        let isResized = earlier.map { $0.room.width != room.width } ?? false
        var narrowerRows = (earlier?.narrowerRows ?? [:]).filter { $0.key < known }
        var measures = Array((earlier?.rows ?? []).prefix(known))
        if isResized {
            for (index, narrower) in narrowerRows {
                measures[index] = narrower
            }
            narrowerRows = [:]
        }
        var measuredRows: [Int: TableRow] = [:]
        func measure(_ index: Int) -> TableRowMeasures {
            var row = row(index)
            var rowMeasures = row.measure()
            if let earlier, !isResized, index < earlier.rows.count {
                let current = rowMeasures
                rowMeasures.widen(to: earlier.rows[index])
                narrowerRows[index] = rowMeasures == current ? nil : current
            }
            measuredRows[index] = row
            return rowMeasures
        }
        if let estimateLength {
            let (sample, comparesEveryRow) = Self.sample(
                of: units,
                after: known,
                showing: shown ?? [],
                columnCount: columnCount,
                maximumRowLength: estimateLength
            )
            let halfEm = style.style.tableText.font.pointSize / 2
            var remainingLength = 2 * estimateLength
            var fitted =
                measures
                + sample.map { index, textLengths in
                    guard let textLengths else {
                        return measure(index)
                    }
                    var cells = [TableCellMeasures](
                        repeating: TableCellMeasures(text: 0, word: 0),
                        count: columnCount
                    )
                    let row = row(index)
                    for (column, length) in textLengths.sorted(by: { $0.key < $1.key }) {
                        let estimate = CGFloat(length) * halfEm
                        let sourceLength = row.sourceLength(ofColumn: column)
                        guard estimate <= 2 * room.width,
                            sourceLength <= min(estimateLength, remainingLength)
                        else {
                            cells[column] = TableCellMeasures(text: estimate, word: 0)
                            continue
                        }
                        remainingLength -= sourceLength
                        cells[column] = row.measures(ofColumn: column)
                    }
                    return TableRowMeasures(cells: cells)
                }
            if !comparesEveryRow {
                let em = TableCellMeasures(text: 2 * halfEm, word: 0)
                fitted.append(TableRowMeasures(cells: Array(repeating: em, count: columnCount)))
            }
            measured = MeasuredTable(
                rows: isResized ? measures : earlier?.rows ?? [],
                narrowerRows: narrowerRows,
                currentRowCount: known,
                columns: Self.columns(fitting: fitted, room: room, style: style.style),
                room: room,
                isEstimate: true
            )
        } else {
            measures.reserveCapacity(units.count)
            for index in known..<units.count {
                guard shouldContinue() else {
                    return nil
                }
                measures.append(measure(index))
            }
            measured = MeasuredTable(
                rows: measures,
                narrowerRows: narrowerRows,
                currentRowCount: units.count,
                columns: Self.columns(fitting: measures, room: room, style: style.style),
                room: room,
                isEstimate: false
            )
        }
        self.measuredRows = measuredRows
    }

    private static func columns(
        fitting rows: [TableRowMeasures],
        room: TableRoom,
        style: LayoutStyle
    ) -> TableColumns {
        TableColumns(
            fitting: rows,
            room: room,
            pointSize: style.tableText.font.pointSize,
            padding: style.table.cellPadding
        )
    }

    /// Returns whether a row holds more UTF-16 code units of source than the most for one row, or
    /// all rows more than twice as many.
    private static func holdsTooMuch(
        _ units: ArraySlice<LayoutUnit>,
        maximumRowLength: Int
    ) -> Bool {
        var total = 0
        return units.contains { unit in
            total += unit.sourceLength
            return unit.sourceLength > maximumRowLength || total > 2 * maximumRowLength
        }
    }

    /// Returns how many cells a row has.
    private static func cellCount(of unit: LayoutUnit) -> Int {
        unit.records.count { $0.kind == .cell }
    }

    /// Chooses the cells that an estimate of the columns measures, at most ``largestSample``.
    ///
    /// - Returns: The rows in the order of the table. Those at the top and those that show come
    ///   whole, as far as the longest texts leave room. Every other row comes with the columns in
    ///   which its text is one of the longest, and the length of each such text in half ems. The
    ///   second value is `false` when the limits kept the choice from comparing every row.
    private static func sample(
        of units: ArraySlice<LayoutUnit>,
        after known: Int,
        showing shown: [Int],
        columnCount: Int,
        maximumRowLength: Int
    ) -> (rows: [(row: Int, textLengths: [Int: Int]?)], comparesEveryRow: Bool) {
        var whole: Set<Int> = []
        var length = 0
        let cellCount = largestSample / max(1, columnCount)
        let count = min(longestTextCount, max(1, cellCount / 2))
        let rowLimit = max(1, cellCount - count)
        for index in Array(0..<sampledTopRowCount) + shown
        where (known..<units.count).contains(index) && !whole.contains(index) {
            let source = units[units.startIndex + index].sourceLength
            if whole.count < rowLimit, source <= maximumRowLength,
                length + source <= 2 * maximumRowLength
            {
                length += source
                whole.insert(index)
            }
        }
        var longest = [[(row: Int, length: Int)]](repeating: [], count: columnCount)
        let first = max(known, min(shown.min() ?? 0, units.count - comparedRowCount))
        var comparesEveryRow = first == known && units.count - first <= comparedRowCount
        var recordCount = 0
        for index in first..<min(units.count, first + comparedRowCount)
        where !whole.contains(index) {
            let unit = units[units.startIndex + index]
            guard recordCount + unit.records.count <= comparedRecordCount else {
                comparesEveryRow = false
                continue
            }
            recordCount += unit.records.count
            let lengths = TableRow.textLengths(ofCellsIn: unit)
            for (column, length) in lengths.prefix(columnCount).enumerated()
            where length > (longest[column].count < count ? 0 : longest[column][count - 1].length) {
                let position = longest[column].firstIndex { $0.length < length }
                longest[column].insert((index, length), at: position ?? longest[column].count)
                longest[column].removeLast(max(0, longest[column].count - count))
            }
        }
        var single: [Int: [Int: Int]] = [:]
        for (column, texts) in longest.enumerated() {
            for text in texts {
                single[text.row, default: [:]][column] = text.length
            }
        }
        let rows = whole.map { ($0, nil) } + single.map { ($0.key, $0.value) }
        return (rows.sorted { $0.0 < $1.0 }, comparesEveryRow)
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
        let hasRoom = row.fits(measured.columns, measures: measures(ofRow: index))
        measuredRows[index] = row
        return hasRoom
    }

    /// Returns a row with what this layout knows of it already.
    private func row(at index: Int) -> TableRow {
        measuredRows[index]
            ?? TableRow(
                unit: units[units.startIndex + index],
                style: style,
                sourceFormulas: sourceFormulas
            )
    }

    /// Returns the widths of the cells of a row, or `nil` when they are not known.
    private func measures(ofRow index: Int) -> TableRowMeasures? {
        index < measured.currentRowCount ? measured.rows[index] : nil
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
            measures: measures(ofRow: index),
            minimumHeight: minimumHeight
        )
    }
}
