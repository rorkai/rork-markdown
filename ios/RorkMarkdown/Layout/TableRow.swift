package import UIKit

/// A row of a table before its cells lie in the columns.
///
/// The widths of the columns come from cells on lines that do not wrap. A cell whose text fits its
/// column keeps these lines, so measuring a table lays out twice only the cells that wrap.
package struct TableRow {
    /// The text of the row with its cells on lines that do not wrap.
    private struct Unwrapped {
        /// The font state that built the text.
        let fonts: CoreFontState

        let simplification: CoreBlockLayout.Simplification
        let text: CoreUnitText
        let cells: CoreTableRow
    }

    /// What placing the row in columns gives.
    private enum Placement {
        case placed(CoreBlockLayout)

        /// A column is too narrow for its cell, as ``fits(_:measures:)`` describes.
        case tooNarrow
    }

    private let unit: LayoutUnit
    private let style: CoreLayoutStyle
    private let sourceFormulas: Set<UInt32>

    /// The row on lines that do not wrap, once it is measured.
    private var unwrapped: Unwrapped?

    /// The row in the columns that ``fits(_:measures:)`` last found wide enough.
    private var placed: CoreBlockLayout?

    /// Creates a row.
    ///
    /// - Parameters:
    ///   - unit: A unit of a table, which holds the table's record and one row.
    ///   - style: The look of the text.
    ///   - sourceFormulas: The formulas that show their source without the core reading them, by
    ///     the offsets of their opening delimiters in the reply's source.
    package init(unit: LayoutUnit, style: CoreLayoutStyle, sourceFormulas: Set<UInt32> = []) {
        self.unit = unit
        self.style = style
        self.sourceFormulas = sourceFormulas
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
        let row = TableRow(unit: unit, style: style)
        guard let records = row.records(ofColumn: column) else {
            return nil
        }
        let text = CoreFontState.simplifyingOnFailure { fonts, simplification in
            try row.text(of: records, fonts: fonts, simplification: simplification)
        }
        return text.map(SpokenText.init(ofCell:))
    }

    /// The index of the row among the records of the unit.
    private var row: Int? { unit.records.firstIndex { $0.kind == .row } }

    /// Returns the records of a cell, or `nil` if the row has no such cell.
    private func records(ofColumn column: Int) -> UnitRecords? {
        guard let row, let cell = unit.records.children(of: row).dropFirst(column).first else {
            return nil
        }
        return UnitRecords(cell: cell, ofRow: row, in: unit)
    }

    /// Builds the text of the row or of one of its cells.
    private func text(
        of records: UnitRecords,
        fonts: CoreFontState,
        simplification: CoreBlockLayout.Simplification
    ) throws(CoreFontState.Failure) -> CoreUnitText {
        try fonts.unitText(
            of: records,
            style: style.simplified(by: simplification),
            width: 0,
            wrappingWidth: .infinity,
            sourceFormulas: sourceFormulas,
            simplification: simplification
        )
    }

    /// Lays out the row or one of its cells on lines that do not wrap, or returns `nil` if the core
    /// refuses even its plain text.
    private func unwrap(
        _ records: UnitRecords
    ) -> (row: Unwrapped, measures: [TableCellMeasures])? {
        CoreFontState.simplifyingOnFailure { fonts, simplification in
            let text = try text(of: records, fonts: fonts, simplification: simplification)
            let cells = try fonts.unwrappedRow(of: text)
            let row = Unwrapped(
                fonts: fonts,
                simplification: simplification,
                text: text,
                cells: cells
            )
            return (row, try cells.measures(cellCount: text.cells.count))
        }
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
        records(ofColumn: column).map { Int($0[0].end - $0[0].start) } ?? 0
    }

    /// Lays out one cell on lines that do not wrap and returns the widths of its text, which are 0
    /// when the row has no such cell.
    func measures(ofColumn column: Int) -> TableCellMeasures {
        records(ofColumn: column).flatMap(unwrap)?.measures.first
            ?? TableCellMeasures(text: 0, word: 0)
    }

    /// Lays out the cells on lines that do not wrap and returns the widths of their text.
    ///
    /// The row keeps these lines for ``layout(in:measures:minimumHeight:)``, unless the core
    /// refused its look. A simpler text has a font state of its own, and a long table would keep
    /// one for each row.
    package mutating func measure() -> TableRowMeasures {
        guard let (row, measures) = unwrap(unit.records) else {
            let count = row.map { unit.records.children(of: $0).count } ?? 0
            let nothing = TableCellMeasures(text: 0, word: 0)
            return TableRowMeasures(cells: Array(repeating: nothing, count: count))
        }
        if row.simplification == .none {
            unwrapped = row
        }
        let characters = row.text.string as NSString
        return TableRowMeasures(
            cells: measures,
            isRightToLeft: row.text.cellRanges.lazy.compactMap { cell in
                Self.runsRightToLeft(characters.substring(with: NSRange(cell)))
            }.first
        )
    }

    /// Lays out the row in the columns of its table.
    ///
    /// - Parameters:
    ///   - columns: The table's columns, at least one for each cell.
    ///   - measures: The widths of the row's cells, which tell whether a cell of a row that this
    ///     value has not measured wraps, or `nil` when they are not known.
    ///   - minimumHeight: The least height of the row in points. While a reply streams, its table
    ///     passes the height that the row had, so that the row does not get shorter.
    /// - Returns: The cells side by side, with their first lines on one baseline.
    package func layout(
        in columns: TableColumns,
        measures: TableRowMeasures?,
        minimumHeight: CGFloat = 0
    ) -> TableRowLayout {
        var block = placed
        if block == nil,
            case let .placed(layout) = place(in: columns, measures: measures, leastWrappingWidth: 0)
        {
            block = layout
        }
        return TableRowLayout(
            block: block ?? CoreBlockLayout(emptyWithWidth: columns.extent.upperBound),
            columns: columns,
            style: style.style.table,
            isHeader: row.map { unit.records[$0].flags & 1 != 0 } ?? false,
            minimumHeight: minimumHeight
        )
    }

    /// Returns whether columns that were estimated from other rows have room for the row.
    ///
    /// The row keeps its lines in these columns for ``layout(in:measures:minimumHeight:)``, which
    /// then takes the same columns.
    ///
    /// - Parameters:
    ///   - columns: The table's columns, at least one for each cell.
    ///   - measures: The same as in ``layout(in:measures:minimumHeight:)``.
    /// - Returns: `false` if text wraps in a column narrower than 2 em, or if a part of a formula
    ///   that no line can break is wider than its column.
    mutating func fits(_ columns: TableColumns, measures: TableRowMeasures?) -> Bool {
        guard placed == nil else {
            return true
        }
        let leastWidth = 2 * style.style.tableText.font.pointSize
        switch place(in: columns, measures: measures, leastWrappingWidth: leastWidth) {
        case let .placed(layout):
            placed = layout
            return true
        case .tooNarrow:
            return false
        case nil:
            return true
        }
    }

    /// Places the cells in the columns of the table, or returns `nil` if the core refuses even the
    /// plain text of the row.
    private func place(
        in columns: TableColumns,
        measures: TableRowMeasures?,
        leastWrappingWidth: CGFloat
    ) -> Placement? {
        func place(
            _ text: CoreUnitText,
            unwrapped: CoreTableRow?,
            fonts: CoreFontState,
            simplification: CoreBlockLayout.Simplification
        ) throws(CoreFontState.Failure) -> Placement {
            let layout = try fonts.rowLayout(
                of: text,
                unwrapped: unwrapped,
                in: columns,
                measures: measures,
                borderWidth: style.style.table.card.borderWidth,
                leastWrappingWidth: leastWrappingWidth
            )
            guard let layout else {
                return .tooNarrow
            }
            return .placed(
                try CoreBlockLayout(
                    text: text,
                    unit: layout,
                    records: unit.records,
                    style: style.simplified(by: simplification),
                    width: columns.extent.upperBound,
                    fonts: fonts,
                    simplification: simplification,
                    columns: text.cellRanges.indices.map { column in
                        let left = columns.textEdge(ofColumn: column)
                        return left...left + columns.widths[column]
                    }
                )
            )
        }
        if let unwrapped,
            let placement = try? place(
                unwrapped.text,
                unwrapped: unwrapped.cells,
                fonts: unwrapped.fonts,
                simplification: unwrapped.simplification
            )
        {
            return placement
        }
        return CoreFontState.simplifyingOnFailure { fonts, simplification in
            let text = try text(of: unit.records, fonts: fonts, simplification: simplification)
            return try place(text, unwrapped: nil, fonts: fonts, simplification: simplification)
        }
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
