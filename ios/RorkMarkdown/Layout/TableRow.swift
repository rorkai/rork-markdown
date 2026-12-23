package import UIKit

/// The cells of a table row before they lie in the columns of the table.
///
/// The widths of the columns come from cells on lines that do not wrap. A cell whose text fits its
/// column keeps that layout, so measuring a table lays out twice only the cells that wrap.
package struct TableRow {
    /// Lays out the text of one cell with the engine that the reply uses.
    ///
    /// The block is a row that holds only the cell. The lines wrap at the width, or not at all
    /// when it is `nil`. Lines that do not wrap start at the left edge.
    package typealias CellLayout = (
        _ block: PatchBlock,
        _ source: SourceSpan,
        _ width: CGFloat?
    ) -> any UnitLayout

    private struct Cell {
        let block: PatchBlock

        /// The alignment that the table's delimiter row gives the column, or `nil` for the side
        /// where the table starts.
        let alignment: NSTextAlignment?

        /// The text on lines that do not wrap, once it is measured.
        var layout: (any UnitLayout)?
    }

    private var cells: [Cell] = []
    private let source: SourceSpan
    private let isHeader: Bool
    private let layOut: CellLayout

    /// Splits a row into its cells.
    ///
    /// - Parameters:
    ///   - unit: A unit of a table, which holds the table's record and one row.
    ///   - layOut: Lays out the text of a cell.
    package init(unit: LayoutUnit, layOut: @escaping CellLayout) {
        source = unit.source
        self.layOut = layOut
        (cells, isHeader) = Self.cells(of: unit)
    }

    /// Builds what VoiceOver reads for a cell without laying out its row.
    ///
    /// - Parameters:
    ///   - column: The index of the cell's column.
    ///   - unit: A unit of a table, which holds the table's record and one row.
    ///   - style: The look of the text.
    ///   - fonts: The core's font state that lays out the row, or `nil` when TextKit 2 lays it out
    ///     and formulas show their source.
    /// - Returns: The text of the cell, or `nil` if the row has no such cell.
    static func spokenText(
        ofColumn column: Int,
        in unit: LayoutUnit,
        style: LayoutStyle,
        fonts: CoreFontState?
    ) -> SpokenText? {
        let cells = cells(of: unit).cells
        guard cells.indices.contains(column) else {
            return nil
        }
        let block = cells[column].block
        let hasCoreText = ReplyLayout.hasCoreText(block, source: unit.source)
        return SpokenText(
            ofCell: BlockText(
                block: block,
                source: unit.source,
                style: style,
                width: 0,
                fonts: hasCoreText ? fonts : nil
            )
        )
    }

    /// Splits the records of a row into one row for each of its cells.
    ///
    /// - Parameter unit: A unit of a table, which holds the table's record and one row.
    /// - Returns: For each cell, the record of the row followed by the records of the cell.
    static func cellBlocks(of unit: LayoutUnit) -> [PatchBlock] {
        cells(of: unit).cells.map(\.block)
    }

    private static func cells(of unit: LayoutUnit) -> (cells: [Cell], isHeader: Bool) {
        let records = unit.block.records
        guard let row = records.firstIndex(where: { $0.kind == .row }) else {
            return ([], false)
        }
        var cells: [Cell] = []
        let end = min(records.count, row + max(1, Int(records[row].size)))
        var position = row + 1
        while position < end {
            let next = min(end, position + max(1, Int(records[position].size)))
            var root = records[row]
            root.size = UInt32(1 + next - position)
            root.start = records[position].start
            root.end = records[position].end
            let alignment: NSTextAlignment? =
                switch records[position].values.first {
                case 1: .left
                case 2: .center
                case 3: .right
                default: nil
                }
            cells.append(
                Cell(
                    block: PatchBlock(
                        id: unit.block.id,
                        records: [root] + records[position..<next]
                    ),
                    alignment: alignment
                )
            )
            position = next
        }
        return (cells, records[row].flags & 1 != 0)
    }

    /// Returns the length of the text in each cell of a row.
    ///
    /// The call reads only the records of the row and short HTML tags, so it is much faster than
    /// measuring the text.
    ///
    /// - Parameter unit: A unit of a table, which holds the table's record and one row.
    /// - Returns: The lengths in half ems as the parser counts them, from the first column on. A
    ///   `<br>` of up to 16 UTF-16 code units has no length.
    package static func textLengths(ofCellsIn unit: LayoutUnit) -> [Int] {
        let records = unit.block.records
        guard let row = records.firstIndex(where: { $0.kind == .row }) else {
            return []
        }
        let end = min(records.count, row + max(1, Int(records[row].size)))
        var lengths: [Int] = []
        var position = row + 1
        while position < end {
            let next = min(end, position + max(1, Int(records[position].size)))
            var length = 0
            var index = position
            while index < next {
                let record = records[index]
                if record.kind == .inlineHTML, record.end - record.start <= 16,
                    BlockText.isLineBreak(record, in: unit.source)
                {
                    index += max(1, Int(record.size))
                    continue
                }
                if record.kind == .text || record.kind == .replaced {
                    length += Int(record.values[2])
                }
                index += 1
            }
            lengths.append(length)
            position = next
        }
        return lengths
    }

    /// Returns how many UTF-16 code units of source a cell holds, or 0 when the row has no such cell.
    func sourceLength(ofColumn column: Int) -> Int {
        guard cells.indices.contains(column) else {
            return 0
        }
        let cell = cells[column].block.records[0]
        return Int(cell.end - cell.start)
    }

    /// Returns the width that the text of a cell takes without wrapping, or 0 when the row has no
    /// such cell.
    ///
    /// The row keeps the layout of the cell for ``layout(in:measures:style:minimumHeight:)``.
    mutating func unwrappedWidth(ofColumn column: Int) -> CGFloat {
        guard cells.indices.contains(column) else {
            return 0
        }
        return unwrappedLayout(ofColumn: column).contentWidth
    }

    /// Returns the width of the widest part of a formula in a cell that no line can break, or 0
    /// when the row has no such cell or the cell has no formula.
    ///
    /// The row lays out the cell only if it has a formula, and keeps the layout as
    /// ``unwrappedWidth(ofColumn:)`` does.
    mutating func widestFormulaPiece(ofColumn column: Int) -> CGFloat {
        guard cells.indices.contains(column),
            cells[column].block.records.contains(where: { $0.kind == .inlineMath })
        else {
            return 0
        }
        return (unwrappedLayout(ofColumn: column) as? CoreBlockLayout)?.widestFormulaPiece ?? 0
    }

    private mutating func unwrappedLayout(ofColumn column: Int) -> any UnitLayout {
        let layout = cells[column].layout ?? layOut(cells[column].block, source, nil)
        cells[column].layout = layout
        return layout
    }

    /// Lays out one cell on lines that do not wrap and returns the widths of its text, which are 0
    /// when the row has no such cell.
    func measures(ofColumn column: Int) -> TableCellMeasures {
        guard cells.indices.contains(column) else {
            return TableCellMeasures(text: 0, word: 0)
        }
        return TableCellMeasures(
            of: layOut(cells[column].block, source, nil),
            isHeader: isHeader
        )
    }

    /// Lays out each cell on lines that do not wrap and returns the widths of its text.
    package mutating func measure() -> TableRowMeasures {
        var measures = TableRowMeasures(cells: [])
        for index in cells.indices {
            let layout = layOut(cells[index].block, source, nil)
            cells[index].layout = layout
            measures.cells.append(TableCellMeasures(of: layout, isHeader: isHeader))
            if measures.isRightToLeft == nil {
                measures.isRightToLeft = BlockText.runsRightToLeft(layout.text)
            }
        }
        return measures
    }

    /// Lays out the row in the columns of its table.
    ///
    /// - Parameters:
    ///   - columns: The table's columns, at least one for each cell.
    ///   - measures: The widths of the row's cells, which tell whether a cell that this value has
    ///     not measured wraps, or `nil` when they are not known.
    ///   - style: The look of the table.
    ///   - minimumHeight: The least height of the row in points. While a reply streams, its table
    ///     passes the height that the row had, so that the row does not get shorter.
    /// - Returns: The cells side by side, with their first lines on one baseline.
    package func layout(
        in columns: TableColumns,
        measures: TableRowMeasures?,
        style: TableStyle,
        minimumHeight: CGFloat = 0
    ) -> TableRowLayout {
        let placed = cells.enumerated().map { column, cell in
            let width = columns.widths[column]
            let alignment = cell.alignment ?? (columns.isRightToLeft ? .right : .left)
            let known = measures.map { $0.cells.dropFirst(column).first?.text ?? .infinity }
            let mayFit = known.map { $0 <= width } ?? false
            let unwrapped = cell.layout ?? (mayFit ? layOut(cell.block, source, nil) : nil)
            let layout =
                unwrapped.flatMap { $0.contentWidth <= width ? $0 : nil }
                ?? layOut(cell.block, source, width)
            return (layout: layout, alignment: alignment)
        }
        return TableRowLayout(
            cells: placed,
            columns: columns,
            style: style,
            isHeader: isHeader,
            minimumHeight: minimumHeight
        )
    }
}
