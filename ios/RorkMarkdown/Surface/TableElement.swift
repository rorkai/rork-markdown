package import UIKit

/// The VoiceOver container of a table, which gives VoiceOver the row and the column of each cell and
/// the header of each column.
///
/// The container makes the element of a cell when VoiceOver first asks for it, because a long table
/// has thousands of cells. The cells come in the order of the source, and the links of a cell
/// follow it. A cell whose whole text is one link is a link itself.
///
/// The view keeps the container while the table stays in the reply. An element belongs to its row
/// and column and reads their latest layout, so VoiceOver keeps its place in a table while text
/// streams in. The container holds no layout, because it can outlive the one that the reply shows.
/// The elements of a table that is gone read nothing and open nothing.
package final class TableElement: UIAccessibilityElement, UIAccessibilityContainerDataTable {
    fileprivate weak var surface: MarkdownSurfaceView?

    /// The reply that the table belongs to, because the rows of another reply can have the same IDs.
    private weak var reply: ReplyLayout?

    /// The rows that are laid out, from top to bottom.
    private var rows: [ReplyUnitID] = []

    /// The ``PlacedUnit/serial`` of each of those rows.
    private var serials: [UInt64] = []
    private var rowCount = 0
    private var columnCount = 0
    private var parts: [TablePart] = []
    private var positions: [TablePart: Int] = [:]
    private var elements: [TablePart: TablePartElement] = [:]

    /// Creates the container of a table in the reply that a view shows.
    init(surface: MarkdownSurfaceView) {
        self.surface = surface
        reply = surface.reply
        super.init(accessibilityContainer: surface)
        isAccessibilityElement = false
        accessibilityContainerType = .dataTable
    }

    /// Returns whether the container belongs to the table of a row.
    func holds(_ row: PlacedUnit) -> Bool {
        rows.first?.isInSameBlock(as: row.id) ?? false
    }

    /// Takes the rows of the latest layout and keeps the elements of the cells that are still there.
    ///
    /// A long table above the text that streams in takes no time beyond a look at each row.
    ///
    /// - Parameters:
    ///   - rows: The rows that are laid out, from top to bottom.
    ///   - rowCount: The number of rows with those that are not laid out yet.
    func update(rows: ArraySlice<PlacedUnit>, rowCount: Int) {
        self.rowCount = rowCount
        let serials = rows.map(\.serial)
        guard serials != self.serials else {
            return
        }
        self.serials = serials
        self.rows = rows.map(\.id)
        columnCount = (rows.first?.layout as? TableRowLayout)?.columns.widths.count ?? 0
        parts = rows.flatMap { row in
            (row.layout as? TableRowLayout).map { TablePart.parts(of: $0, row: row.id.index) } ?? []
        }
        positions = Dictionary(uniqueKeysWithValues: zip(parts, parts.indices))
        elements = elements.filter { positions[$0.key] != nil }
    }

    /// Where the table shows on the screen, with the part of a wide table that its card hides.
    package override var accessibilityFrame: CGRect {
        get {
            takeLatestRows()
            guard let surface, let first = rows.first, let last = rows.last,
                let top = row(first.index)?.unit.top, let bottom = row(last.index)
            else {
                return .zero
            }
            let frame = CGRect(
                x: 0,
                y: top,
                width: surface.bounds.width,
                height: bottom.unit.top + bottom.layout.height - top
            )
            return UIAccessibility.convertToScreenCoordinates(frame, in: surface)
        }
        set {}
    }

    package override func accessibilityElementCount() -> Int {
        takeLatestRows()
        return parts.count
    }

    package override func accessibilityElement(at index: Int) -> Any? {
        takeLatestRows()
        return parts.indices.contains(index) ? element(for: parts[index]) : nil
    }

    package override func index(ofAccessibilityElement element: Any) -> Int {
        takeLatestRows()
        guard let element = element as? TablePartElement, elements[element.part] === element else {
            return NSNotFound
        }
        return positions[element.part] ?? NSNotFound
    }

    package func accessibilityRowCount() -> Int {
        takeLatestRows()
        return rowCount
    }

    package func accessibilityColumnCount() -> Int {
        takeLatestRows()
        return columnCount
    }

    package func accessibilityDataTableCellElement(
        forRow row: Int,
        column: Int
    ) -> (any UIAccessibilityContainerDataTableCell)? {
        takeLatestRows()
        return element(for: TablePart(row: row, column: column)) as? TableCellElement
    }

    package func accessibilityHeaderElements(
        forColumn column: Int
    ) -> [any UIAccessibilityContainerDataTableCell]? {
        accessibilityDataTableCellElement(forRow: 0, column: column).map { [$0] }
    }

    /// Takes the rows that arrived since VoiceOver last read the elements of the view.
    ///
    /// The view updates each table when it makes its elements again, which it does only once after
    /// a change of the reply.
    private func takeLatestRows() {
        _ = surface?.accessibilityElements
    }

    private func element(for part: TablePart) -> TablePartElement? {
        guard positions[part] != nil else {
            return nil
        }
        if let element = elements[part] {
            return element
        }
        let element =
            part.link == nil
            ? TableCellElement(part, of: self) : TablePartElement(part, of: self)
        elements[part] = element
        return element
    }

    /// Returns a row in the latest layout of the reply, or `nil` if it is not laid out.
    fileprivate func row(_ index: Int) -> (unit: PlacedUnit, layout: TableRowLayout)? {
        guard let first = rows.first?.index, rows.indices.contains(index - first),
            let reply, surface?.reply === reply,
            let unit = reply.unit(rows[index - first]),
            let layout = unit.layout as? TableRowLayout
        else {
            return nil
        }
        return (unit, layout)
    }
}

/// Names a cell of a table or a link in one.
private struct TablePart: Hashable {
    /// Names a link of a cell by what it opens.
    ///
    /// The place of a link in its cell can change, because a definition at the end of a reply turns
    /// earlier text into a link.
    struct Link: Hashable {
        let destination: String

        /// The number of links before this one in the cell that open the same destination.
        let position: Int
    }

    /// The index of the row in the table.
    let row: Int
    let column: Int

    /// The link, or `nil` for the cell.
    var link: Link?

    /// Returns the cells of a row, each followed by its links.
    static func parts(of layout: TableRowLayout, row: Int) -> [TablePart] {
        (0..<layout.cellCount).flatMap { column in
            let cell = TablePart(row: row, column: column)
            guard layout.link(fillingColumn: column) == nil else {
                return [cell]
            }
            var positions: [String: Int] = [:]
            let links = layout.links(ofColumn: column).map { link in
                let position = positions[link.destination, default: 0]
                positions[link.destination] = position + 1
                return Link(destination: link.destination, position: position)
            }
            return [cell] + links.map { TablePart(row: row, column: column, link: $0) }
        }
    }
}

/// A cell of a table or a link in one, whose place follows the sideways scroll of the table.
package class TablePartElement: CardContentElement {
    fileprivate let part: TablePart

    fileprivate init(_ part: TablePart, of table: TableElement) {
        self.part = part
        super.init(accessibilityContainer: table)
    }

    private var table: TableElement? {
        accessibilityContainer as? TableElement
    }

    override var surface: MarkdownSurfaceView? {
        table?.surface
    }

    /// The row of the element in the latest layout, or `nil` if the table no longer has the cell.
    private var row: (unit: PlacedUnit, layout: TableRowLayout)? {
        guard let row = table?.row(part.row), part.column < row.layout.cellCount else {
            return nil
        }
        return row
    }

    /// The link that activating the element opens, or `nil` for a cell with other text.
    private var link: LinkArea? {
        guard let layout = row?.layout else {
            return nil
        }
        guard let name = part.link else {
            return layout.link(fillingColumn: part.column)
        }
        let links = layout.links(ofColumn: part.column)
            .filter { $0.destination == name.destination }
        return links.indices.contains(name.position) ? links[name.position] : nil
    }

    override var areas: [Area] {
        guard let surface, let row else {
            return []
        }
        let frames =
            part.link == nil ? [row.layout.frame(ofColumn: part.column)] : link?.frames ?? []
        return surface.areas(of: frames, in: row.unit)
    }

    package override var accessibilityLabel: String? {
        get {
            part.link == nil ? row?.layout.text(ofColumn: part.column) : link?.text
        }
        set {}
    }

    package override var accessibilityTraits: UIAccessibilityTraits {
        get { link == nil ? .staticText : .link }
        set {}
    }

    /// Scrolls the table sideways to the element, which VoiceOver can reach although the table
    /// hides it.
    package override func accessibilityElementDidBecomeFocused() {
        let areas = areas
        guard let surface, let card = areas.first?.card else {
            return
        }
        let frame = areas.reduce(CGRect.null) { $0.union($1.rect) }
        if surface.scroll(card, toShow: frame) {
            UIAccessibility.post(notification: .layoutChanged, argument: self)
        }
    }

    package override func accessibilityActivate() -> Bool {
        guard let link, let open = surface?.onOpenLink else {
            return false
        }
        open(link.destination)
        return true
    }
}

/// A cell of a table, which tells VoiceOver its row and its column.
package final class TableCellElement: TablePartElement, UIAccessibilityContainerDataTableCell {
    package func accessibilityRowRange() -> NSRange {
        NSRange(location: part.row, length: 1)
    }

    package func accessibilityColumnRange() -> NSRange {
        NSRange(location: part.column, length: 1)
    }
}
