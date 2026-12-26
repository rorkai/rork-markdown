package import UIKit

/// The cells of a table row before they lie in the columns of the table.
///
/// The widths of the columns come from cells on lines that do not wrap. A cell whose text fits its
/// column keeps that layout, so measuring a table lays out twice only the cells that wrap.
package struct TableRow {
    /// Lays out the text of one cell.
    ///
    /// The records are a row that holds only the cell. The lines wrap at the width, or not at all
    /// when it is `nil`. Lines that do not wrap start at the left edge.
    package typealias CellLayout = (_ cell: UnitRecords, _ width: CGFloat?) -> any UnitLayout

    private struct Cell {
        let records: UnitRecords

        /// The alignment that the table's delimiter row gives the column, or `nil` for the side
        /// where the table starts.
        let alignment: NSTextAlignment?

        /// The text on lines that do not wrap, once it is measured.
        var layout: (any UnitLayout)?
    }

    private var cells: [Cell] = []
    private let isHeader: Bool
    private let layOut: CellLayout

    /// Splits a row into its cells.
    ///
    /// - Parameters:
    ///   - unit: A unit of a table, which holds the table's record and one row.
    ///   - layOut: Lays out the text of a cell.
    package init(unit: LayoutUnit, layOut: @escaping CellLayout) {
        self.layOut = layOut
        (cells, isHeader) = Self.cells(of: unit)
    }

    /// Builds what VoiceOver reads for a cell without laying out its row.
    ///
    /// - Parameters:
    ///   - column: The index of the cell's column.
    ///   - unit: A unit of a table, which holds the table's record and one row.
    ///   - style: The look of the text.
    /// - Returns: The text of the cell, or `nil` if the row has no such cell.
    static func spokenText(
        ofColumn column: Int,
        in unit: LayoutUnit,
        style: CoreLayoutStyle
    ) -> SpokenText? {
        let cells = cells(of: unit).cells
        guard cells.indices.contains(column) else {
            return nil
        }
        let text = CoreFontState.simplifyingOnFailure { fonts, simplification in
            try fonts.unitText(
                of: cells[column].records,
                style: style.simplified(by: simplification),
                width: 0,
                wrappingWidth: .infinity,
                simplification: simplification
            )
        }
        return text.map(SpokenText.init(ofCell:))
    }

    /// Splits the records of a row into one row for each of its cells.
    ///
    /// - Parameter unit: A unit of a table, which holds the table's record and one row.
    /// - Returns: For each cell, the record of the row followed by the records of the cell.
    static func cellRecords(of unit: LayoutUnit) -> [UnitRecords] {
        cells(of: unit).cells.map(\.records)
    }

    private static func cells(of unit: LayoutUnit) -> (cells: [Cell], isHeader: Bool) {
        let records = unit.records
        guard let row = records.firstIndex(where: { $0.kind == .row }) else {
            return ([], false)
        }
        let cells = records.children(of: row).map { cell in
            let alignment: NSTextAlignment? =
                switch records[cell].values[0] {
                case 1: .left
                case 2: .center
                case 3: .right
                default: nil
                }
            return Cell(
                records: UnitRecords(cell: cell, ofRow: row, in: unit),
                alignment: alignment
            )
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
        let records = unit.records
        guard let row = records.firstIndex(where: { $0.kind == .row }) else {
            return []
        }
        return records.children(of: row).map { cell in
            let next = min(records.count, cell + records[cell].step)
            var length = 0
            var index = cell
            while index < next {
                let record = records[index]
                if record.kind == .inlineHTML, record.end - record.start <= 16,
                    unit.isLineBreak(record)
                {
                    index += record.step
                    continue
                }
                if record.kind == .text || record.kind == .replaced {
                    length += Int(record.values[2])
                }
                index += 1
            }
            return length
        }
    }

    /// Returns how many UTF-16 code units of source a cell holds, or 0 when the row has no such cell.
    func sourceLength(ofColumn column: Int) -> Int {
        guard cells.indices.contains(column) else {
            return 0
        }
        let cell = cells[column].records[0]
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
            cells[column].records.contains(where: { $0.kind == .inlineMath })
        else {
            return 0
        }
        return (unwrappedLayout(ofColumn: column) as? CoreBlockLayout)?.widestFormulaPiece ?? 0
    }

    private mutating func unwrappedLayout(ofColumn column: Int) -> any UnitLayout {
        let layout = cells[column].layout ?? layOut(cells[column].records, nil)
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
            of: layOut(cells[column].records, nil),
            isHeader: isHeader
        )
    }

    /// Lays out each cell on lines that do not wrap and returns the widths of its text.
    package mutating func measure() -> TableRowMeasures {
        var measures = TableRowMeasures(cells: [])
        for index in cells.indices {
            let layout = layOut(cells[index].records, nil)
            cells[index].layout = layout
            measures.cells.append(TableCellMeasures(of: layout, isHeader: isHeader))
            if measures.isRightToLeft == nil {
                measures.isRightToLeft = Self.runsRightToLeft(layout.text)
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
            let unwrapped = cell.layout ?? (mayFit ? layOut(cell.records, nil) : nil)
            let layout =
                unwrapped.flatMap { $0.contentWidth <= width ? $0 : nil }
                ?? layOut(cell.records, width)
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

    /// Returns whether the first letter or directional mark of a text outside directional isolates
    /// belongs to right-to-left text, or `nil` without one.
    private static func runsRightToLeft(_ text: String) -> Bool? {
        var openIsolates = 0
        for scalar in text.unicodeScalars {
            switch scalar {
            case "\u{2066}"..."\u{2068}": openIsolates += 1
            case "\u{2069}": openIsolates = max(0, openIsolates - 1)
            case _ where openIsolates > 0: continue
            case "\u{200E}": return false
            case "\u{200F}", "\u{061C}": return true
            default:
                if scalar.properties.isAlphabetic {
                    return rightToLeftCharacters.contains(scalar)
                }
            }
        }
        return nil
    }

    /// The letters of right-to-left scripts, with the right-to-left mark.
    ///
    /// The set holds the blocks of these scripts in the Basic Multilingual Plane and beyond it.
    private static let rightToLeftCharacters = CharacterSet(charactersIn: "\u{0590}"..."\u{08FF}")
        .union(CharacterSet(charactersIn: "\u{200F}"))
        .union(CharacterSet(charactersIn: "\u{FB1D}"..."\u{FDFF}"))
        .union(CharacterSet(charactersIn: "\u{FE70}"..."\u{FEFC}"))
        .union(CharacterSet(charactersIn: "\u{10800}"..."\u{10FFF}"))
        .union(CharacterSet(charactersIn: "\u{1E800}"..."\u{1EFFF}"))
}

extension LayoutUnit {
    /// Returns whether inline HTML is a `<br>` tag, in any letter case and with or without a slash
    /// at its end.
    fileprivate func isLineBreak(_ html: UnitRecord) -> Bool {
        let tag = text(from: html.start, to: html.end).lowercased()
        guard tag.hasPrefix("<br"), tag.hasSuffix(">") else {
            return false
        }
        return ["", "/"].contains(tag.dropFirst(3).dropLast().filter { !$0.isWhitespace })
    }
}
