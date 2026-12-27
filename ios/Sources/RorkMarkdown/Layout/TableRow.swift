import CRorkMarkdown
import UIKit

/// A row of a table before its cells lie in the columns.
///
/// The widths of the columns come from cells on lines that do not wrap. A cell whose text fits its
/// column keeps these lines, so measuring a table lays out twice only the cells that wrap.
struct TableRow {
    /// The text of the row with its cells on lines that do not wrap.
    private struct Unwrapped {
        /// The font state that built the text.
        let fonts: CoreFontState

        let simplification: CoreBlockLayout.Simplification
        let text: CoreAttributedText
        let cells: CoreTableRow
    }

    /// What placing the row in columns gives.
    private enum Placement {
        case placed(CoreBlockLayout)

        /// A column is too narrow for its cell, as ``fits(_:cells:)`` describes.
        case tooNarrow
    }

    private let element: TextElement
    private let style: CoreLayoutStyle
    private let sourceFormulas: Set<UInt32>

    /// The row on lines that do not wrap, once it is measured.
    private var unwrapped: Unwrapped?

    /// The row in the columns that ``fits(_:cells:)`` last found wide enough.
    private var placed: CoreBlockLayout?

    /// Creates a row.
    ///
    /// - Parameters:
    ///   - element: An element of a table, which holds the table's record and one row.
    ///   - style: The look of the text.
    ///   - sourceFormulas: The formulas that show their source without the core reading them, by
    ///     the offsets of their opening delimiters in the source text.
    init(element: TextElement, style: CoreLayoutStyle, sourceFormulas: Set<UInt32> = []) {
        self.element = element
        self.style = style
        self.sourceFormulas = sourceFormulas
    }

    /// Builds what VoiceOver reads for a cell without laying out its row.
    ///
    /// - Parameters:
    ///   - column: The index of the cell's column.
    ///   - element: An element of a table, which holds the table's record and one row.
    ///   - style: The look of the text.
    /// - Returns: The text of the cell, or `nil` if the row has no such cell.
    static func accessibilityText(
        ofColumn column: Int,
        in element: TextElement,
        style: CoreLayoutStyle
    ) -> AccessibilityText? {
        let row = TableRow(element: element, style: style)
        guard let records = row.records(ofColumn: column) else {
            return nil
        }
        let text = CoreFontState.simplifyingOnFailure { fonts, simplification in
            try row.text(of: records, fonts: fonts, simplification: simplification)
        }
        return text.map(AccessibilityText.init(ofCell:))
    }

    /// The index of the row among the records of the element.
    private var row: Int? { element.records.firstIndex { $0.kind == .row } }

    /// Returns the records of a cell, or `nil` if the row has no such cell.
    private func records(ofColumn column: Int) -> ElementRecords? {
        guard let row, let cell = element.records.children(of: row).dropFirst(column).first else {
            return nil
        }
        return ElementRecords(cell: cell, ofRow: row, in: element)
    }

    /// Builds the text of the row or of one of its cells.
    private func text(
        of records: ElementRecords,
        fonts: CoreFontState,
        simplification: CoreBlockLayout.Simplification
    ) throws(CoreFontState.Failure) -> CoreAttributedText {
        try fonts.attributedText(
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
    private func unwrap(_ records: ElementRecords) -> Unwrapped? {
        CoreFontState.simplifyingOnFailure { fonts, simplification in
            let text = try text(of: records, fonts: fonts, simplification: simplification)
            return Unwrapped(
                fonts: fonts,
                simplification: simplification,
                text: text,
                cells: try fonts.unwrappedRow(of: text)
            )
        }
    }

    /// Lays out one cell on lines that do not wrap.
    ///
    /// - Parameter column: The index of the cell's column.
    /// - Returns: The cell, or `nil` when the row has no such cell or the core refuses it.
    func measure(column: Int) -> CoreTableRow? {
        records(ofColumn: column).flatMap(unwrap)?.cells
    }

    /// Lays out the cells on lines that do not wrap.
    ///
    /// The row keeps these lines for ``layout(in:cells:minimumHeight:)``, unless the core refused
    /// its look. A simpler text has a font state of its own, and a long table would keep one for
    /// each row.
    ///
    /// - Returns: The cells, or `nil` when the core refuses them.
    mutating func measure() -> CoreTableRow? {
        let row = unwrap(element.records)
        if row?.simplification == CoreBlockLayout.Simplification.none {
            unwrapped = row
        }
        return row?.cells
    }

    /// Lays out the row in the columns of its table.
    ///
    /// - Parameters:
    ///   - columns: The table's columns, at least one for each cell.
    ///   - cells: The widths of the row's cells, which tell whether a cell of a row that this value
    ///     has not measured wraps, or nothing when they are not known.
    ///   - minimumHeight: The least height of the row in points. While a document streams, its
    ///     table passes the height that the row had, so that the row does not get shorter.
    /// - Returns: The cells side by side, with their first lines on one baseline.
    func layout(
        in columns: TableColumns,
        cells: [RmdCellWidths],
        minimumHeight: CGFloat = 0
    ) -> TableRowLayout {
        var block = placed
        if block == nil,
            case let .placed(layout) = place(in: columns, cells: cells, leastWrappingWidth: 0)
        {
            block = layout
        }
        return TableRowLayout(
            block: block ?? CoreBlockLayout(emptyWithWidth: columns.extent.upperBound),
            columns: columns,
            style: style.style.table,
            isHeader: row.map { element.records[$0].flags & 1 != 0 } ?? false,
            minimumHeight: minimumHeight
        )
    }

    /// Returns whether columns that were estimated from other rows have room for the row.
    ///
    /// The row keeps its lines in these columns for ``layout(in:cells:minimumHeight:)``, which
    /// then takes the same columns.
    ///
    /// - Parameters:
    ///   - columns: The table's columns, at least one for each cell.
    ///   - cells: The same as in ``layout(in:cells:minimumHeight:)``.
    /// - Returns: `false` if text wraps in a column narrower than 2 em, or if a part of a formula
    ///   that no line can break is wider than its column.
    mutating func fits(_ columns: TableColumns, cells: [RmdCellWidths]) -> Bool {
        guard placed == nil else {
            return true
        }
        let leastWidth = 2 * style.style.tableText.font.pointSize
        switch place(in: columns, cells: cells, leastWrappingWidth: leastWidth) {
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
        cells: [RmdCellWidths],
        leastWrappingWidth: CGFloat
    ) -> Placement? {
        func place(
            _ text: CoreAttributedText,
            unwrapped: CoreTableRow?,
            fonts: CoreFontState,
            simplification: CoreBlockLayout.Simplification
        ) throws(CoreFontState.Failure) -> Placement {
            let layout = try fonts.rowLayout(
                of: text,
                unwrapped: unwrapped,
                in: columns,
                cells: cells,
                borderWidth: style.style.table.card.borderWidth,
                leastWrappingWidth: leastWrappingWidth
            )
            guard let layout else {
                return .tooNarrow
            }
            return .placed(
                try CoreBlockLayout(
                    text: text,
                    fragment: layout,
                    records: element.records,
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
            let text = try text(of: element.records, fonts: fonts, simplification: simplification)
            return try place(text, unwrapped: nil, fonts: fonts, simplification: simplification)
        }
    }
}
