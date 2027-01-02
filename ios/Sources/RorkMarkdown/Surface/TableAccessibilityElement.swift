package import UIKit

/// The VoiceOver container of a table, which gives VoiceOver the row and the column of each cell and
/// the header of each column.
///
/// The container makes the element of a cell when VoiceOver first asks for it, because a long table
/// has thousands of cells. The cells come in the order of the source, and the links of a cell
/// follow it. A cell whose whole text is one link is a link itself.
///
/// The view keeps the container while the table stays in the document. An element belongs to its
/// row and column and reads their latest layout, so VoiceOver keeps its place in a table while text
/// streams in. The container holds no layout, because it can outlive the one that the document
/// shows. The elements of a table that is gone read nothing and open nothing.
///
/// A document that opens at its end shows the last rows of a long table before the rows above them
/// are laid out. The headers of the columns then read the text of the first row.
///
/// Formulas read in words, in the language of the text near the table, because the words of a cell
/// are often too few to tell a language.
package final class TableAccessibilityElement: UIAccessibilityElement,
    UIAccessibilityContainerDataTable
{
    /// The view that shows the table, or `nil` once the view has let go of the container.
    fileprivate private(set) weak var surface: MarkdownSurfaceView?

    /// The rows that are laid out, from top to bottom.
    private var rows: [LayoutFragmentID] = []

    /// The ``PlacedFragment/serial`` of each of those rows.
    private var serials: [UInt64] = []
    private var rowCount = 0
    private var columnCount = 0
    private var parts: [TablePart] = []

    /// The position in ``parts`` of the first cell of each row.
    private var rowStarts: [Int] = []
    private var positions: [TablePart: Int] = [:]

    /// The links in the cells, and the link of each cell whose whole text is one.
    private var links: [TablePart: LinkArea] = [:]
    private var elements: [TablePart: TablePartElement] = [:]

    /// The text near the table, or `nil` if the document has none.
    private var words: FragmentAccessibility.Words? {
        didSet {
            if words?.serials != oldValue?.serials {
                language = nil
            }
        }
    }
    private var language: FormulaAccessibility.Language?

    /// Creates the container of a table in the document that a view shows.
    init(surface: MarkdownSurfaceView) {
        self.surface = surface
        super.init(accessibilityContainer: surface)
        isAccessibilityElement = false
        accessibilityContainerType = .dataTable
    }

    /// Empties the container for good, because the view no longer shows its table.
    ///
    /// Another document can have rows with the same IDs, so the elements that VoiceOver still holds
    /// must not look for them there.
    func retire() {
        surface = nil
        update(rows: [], rowCount: 0, words: nil)
    }

    /// Returns whether the container belongs to the table of a row.
    func holds(_ row: PlacedFragment) -> Bool {
        rows.first?.isInSameBlock(as: row.id) ?? false
    }

    /// Takes the rows of the latest layout and keeps the elements of the cells that are still there.
    ///
    /// The rows above the first one that changed take no time beyond a look at each of them.
    ///
    /// - Parameters:
    ///   - rows: The rows that are laid out, from top to bottom.
    ///   - rowCount: The number of rows with those that are not laid out yet.
    ///   - words: The text near the table, which tells the language that formulas read in.
    func update(
        rows: ArraySlice<PlacedFragment>,
        rowCount: Int,
        words: FragmentAccessibility.Words?
    ) {
        self.rowCount = rowCount
        self.words = words
        let serials = rows.map(\.serial)
        let kept = zip(serials, self.serials).prefix { $0 == $1 }.count
        guard kept < max(serials.count, self.serials.count) else {
            return
        }
        self.serials = serials
        self.rows = rows.map(\.id)
        columnCount = (rows.first?.layout as? TableRowLayout)?.columns.widths.count ?? 0
        let end = kept < rowStarts.count ? rowStarts[kept] : parts.count
        let replaced = Array(parts[end...])
        for part in replaced {
            positions[part] = nil
            links[part] = nil
        }
        parts.removeSubrange(end...)
        rowStarts.removeSubrange(kept...)
        for row in rows.dropFirst(kept) {
            rowStarts.append(parts.count)
            guard let layout = row.layout as? TableRowLayout else {
                continue
            }
            for (part, link) in TablePart.parts(of: layout, row: row.id.index) {
                positions[part] = parts.count
                links[part] = link
                parts.append(part)
            }
        }
        for part in replaced where positions[part] == nil && !isHeader(part) {
            elements[part] = nil
        }
    }

    /// Where the table shows on the screen, with the part of a wide table that its card hides.
    package override var accessibilityFrame: CGRect {
        get {
            takeLatestRows()
            guard let surface, let first = rows.first, let last = rows.last,
                let top = row(first.index)?.fragment.top, let bottom = row(last.index)
            else {
                return .zero
            }
            let frame = CGRect(
                x: 0,
                y: top,
                width: surface.bounds.width,
                height: bottom.fragment.top + bottom.layout.height - top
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
        let cell = TablePart(row: row, column: column)
        return positions[cell] == nil ? nil : element(for: cell) as? TableCellAccessibilityElement
    }

    package func accessibilityHeaderElements(
        forColumn column: Int
    ) -> [any UIAccessibilityContainerDataTableCell]? {
        takeLatestRows()
        let header = TablePart(row: 0, column: column)
        guard isHeader(header), let cell = element(for: header) as? TableCellAccessibilityElement
        else {
            return nil
        }
        return [cell]
    }

    /// Takes the rows that arrived since VoiceOver last read the elements of the view.
    ///
    /// The view updates each table when it makes its elements again, which it does only once after
    /// a change of the document.
    private func takeLatestRows() {
        _ = surface?.accessibilityElements
    }

    private func isHeader(_ part: TablePart) -> Bool {
        part.row == 0 && part.link == nil && (0..<columnCount).contains(part.column)
    }

    private func element(for part: TablePart) -> TablePartElement {
        if let element = elements[part] {
            return element
        }
        let element =
            part.link == nil
            ? TableCellAccessibilityElement(part, of: self) : TablePartElement(part, of: self)
        elements[part] = element
        return element
    }

    /// Returns the language that the formulas of the table read in.
    fileprivate func formulaLanguage() -> FormulaAccessibility.Language {
        let language = language ?? FormulaAccessibility.Language(of: words?.text ?? "")
        self.language = language
        return language
    }

    /// Returns the text of a header cell, which can come before the layout of its row, or `nil` for
    /// any other part and for a table that is gone.
    fileprivate func headerText(of part: TablePart) -> AccessibilityText? {
        guard isHeader(part), let row = rows.first else {
            return nil
        }
        return surface?.layout?.headerText(ofColumn: part.column, inTableWithRow: row)
    }

    /// Returns the link of a part in the latest layout of the document, or `nil` if the part has
    /// none or its row is not laid out.
    ///
    /// Looking a link up takes the same time however many links the cell has.
    fileprivate func link(of part: TablePart) -> LinkArea? {
        row(part.row) == nil ? nil : links[part]
    }

    /// Returns a row in the latest layout of the document, or `nil` if it is not laid out.
    fileprivate func row(_ index: Int) -> (fragment: PlacedFragment, layout: TableRowLayout)? {
        takeLatestRows()
        guard let first = rows.first?.index, rows.indices.contains(index - first),
            let fragment = surface?.layout?.fragment(rows[index - first]),
            let layout = fragment.layout as? TableRowLayout
        else {
            return nil
        }
        return (fragment, layout)
    }
}

/// Names a cell of a table or a link in one.
private struct TablePart: Hashable {
    /// The index of the row in the table.
    let row: Int
    let column: Int

    /// The link, or `nil` for the cell.
    var link: LinkName?

    /// Returns the cells of a row, each followed by its links.
    ///
    /// A cell comes with a link of its own only if the link is its whole text.
    static func parts(
        of layout: TableRowLayout,
        row: Int
    ) -> [(part: TablePart, link: LinkArea?)] {
        (0..<layout.cellCount).flatMap { column -> [(part: TablePart, link: LinkArea?)] in
            let cell = TablePart(row: row, column: column)
            if let link = layout.link(fillingColumn: column) {
                return [(cell, link)]
            }
            let links = layout.links(ofColumn: column)
            return [(cell, nil)]
                + zip(LinkName.names(of: links), links).map { name, link in
                    (TablePart(row: row, column: column, link: name), link)
                }
        }
    }
}

/// A cell of a table or a link in one, whose place follows the sideways scroll of the table.
package class TablePartElement: CardContentAccessibilityElement {
    fileprivate let part: TablePart

    fileprivate init(_ part: TablePart, of table: TableAccessibilityElement) {
        self.part = part
        super.init(accessibilityContainer: table)
    }

    private var table: TableAccessibilityElement? {
        accessibilityContainer as? TableAccessibilityElement
    }

    override var surface: MarkdownSurfaceView? {
        table?.surface
    }

    /// The row of the element in the latest layout, or `nil` if the table no longer has the cell.
    private var row: (fragment: PlacedFragment, layout: TableRowLayout)? {
        guard let row = table?.row(part.row), part.column < row.layout.cellCount else {
            return nil
        }
        return row
    }

    /// The link that activating the element opens, or `nil` for a cell with other text.
    private var link: LinkArea? {
        table?.link(of: part)
    }

    /// The text that holds the element's words and their UTF-16 offsets in it, or `nil` if the table
    /// no longer has the part.
    private var words: (text: AccessibilityText, range: Range<Int>)? {
        guard let row else {
            return table?.headerText(of: part).map { ($0, 0..<$0.length) }
        }
        let range = part.link == nil ? row.layout.textRange(ofColumn: part.column) : link?.range
        return range.map { (AccessibilityText(row.layout), $0) }
    }

    /// The text of the cell, or `nil` for a link beside other text, which the cell holds too.
    override var textRange: DocumentTextRange? {
        guard part.link == nil, let row else {
            return nil
        }
        let range = row.layout.textRange(ofColumn: part.column)
        return (
            DocumentTextPosition(fragment: row.fragment.id, offset: range.lowerBound),
            DocumentTextPosition(fragment: row.fragment.id, offset: range.upperBound)
        )
    }

    override var cards: [CardID] { areas.compactMap(\.card?.id) }

    override var areas: [Area] {
        guard let surface, let row else {
            return []
        }
        let frames =
            part.link == nil ? [row.layout.frame(ofColumn: part.column)] : link?.frames ?? []
        return surface.areas(of: frames, in: row.fragment)
    }

    /// The rectangles of the link, of the images in the cell outside of links, or of the whole cell
    /// if it has neither.
    ///
    /// A cell that is a link is as wide as its column, and its menu opens only on the link's text. A
    /// double tap of VoiceOver on a cell with an image touches the view that the app draws for it.
    override var touchAreas: [Area] {
        guard let surface, let row else {
            return areas
        }
        let frames = link?.frames ?? images(in: row.layout).map(\.frame)
        return frames.isEmpty ? areas : surface.areas(of: frames, in: row.fragment)
    }

    /// Returns the images of the cell that are in no link.
    private func images(in layout: TableRowLayout) -> [ImageAttachment] {
        let links = layout.links(ofColumn: part.column).map(\.range)
        return layout.images.within(layout.textRange(ofColumn: part.column)).filter { image in
            !links.contains { $0.contains(image.offset) }
        }
    }

    package override var accessibilityLabel: String? {
        get {
            guard let table, let words else {
                return nil
            }
            let label = words.text.words(in: words.range, formulaLanguage: table.formulaLanguage)
            return label.isEmpty ? link?.destination ?? label : label
        }
        set {}
    }

    /// The language of a cell or a link that is one formula, or `nil` for any other text, whose
    /// language VoiceOver tells.
    package override var accessibilityLanguage: String? {
        get {
            guard let table, let words, words.text.isFormula(words.range) else {
                return nil
            }
            return table.formulaLanguage().rawValue
        }
        set {}
    }

    /// The traits of a link or of text, and those of an image for a part that holds nothing else.
    package override var accessibilityTraits: UIAccessibilityTraits {
        get {
            let isImage = words.map { $0.text.holdsOnlyImages($0.range) } ?? false
            if link == nil {
                return isImage ? .image : .staticText
            }
            return isImage ? [.link, .image] : .link
        }
        set {}
    }

    /// Scrolls the table sideways to the element, which VoiceOver can reach although the table
    /// hides it.
    ///
    /// A cell that is wider than the screen shows the link or the images that a double tap touches.
    ///
    /// The scroll posts no notification, because VoiceOver finds the new frame of the element on
    /// its own. After a `layoutChanged` notification with the element, VoiceOver moved back to it
    /// once the reader had scrolled the table and then the document, and the table scrolled back
    /// (iOS 27.0.1, 2026-12-23).
    package override func accessibilityElementDidBecomeFocused() {
        guard let surface, let card = areas.first?.card else {
            return
        }
        for areas in [areas, touchAreas] {
            surface.scroll(card, toShow: areas.reduce(CGRect.null) { $0.union($1.rect) })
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
package final class TableCellAccessibilityElement: TablePartElement,
    UIAccessibilityContainerDataTableCell
{
    package func accessibilityRowRange() -> NSRange {
        NSRange(location: part.row, length: 1)
    }

    package func accessibilityColumnRange() -> NSRange {
        NSRange(location: part.column, length: 1)
    }
}
