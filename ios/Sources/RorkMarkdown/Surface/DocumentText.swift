package import UIKit

/// A place between two characters in the text of a document's laid-out fragments.
///
/// The text of the document puts one line break between two fragments. The position after the last
/// character of a fragment and the position before the first character of the next fragment are
/// then one step apart. Fragments that are not laid out have no text.
package struct DocumentTextPosition: Hashable, Sendable {
    /// The fragment that holds the position.
    package var fragment: LayoutFragmentID

    /// The UTF-16 offset in the fragment's ``LayoutFragment/text``.
    package var offset: Int

    /// Creates a position.
    ///
    /// - Parameters:
    ///   - fragment: The fragment that holds the position.
    ///   - offset: The UTF-16 offset in the fragment's text.
    package init(fragment: LayoutFragmentID, offset: Int) {
        self.fragment = fragment
        self.offset = offset
    }
}

/// The text of a fragment in one of its layouts, which tells whether a later layout changed the
/// text before a position.
package struct FragmentText: Sendable {
    /// The serial number of the layout, which no other layout of the document has.
    fileprivate let serial: UInt64

    /// The text as the reader saw it in the layout.
    fileprivate let text: String

    /// The length of ``text`` in UTF-16 code units.
    fileprivate let length: Int

    fileprivate init(_ fragment: PlacedFragment) {
        serial = fragment.serial
        text = fragment.layout.text
        length = fragment.layout.textLength
    }
}

/// The text of a document that a finger landed on.
///
/// Every scroll and every tap starts with a finger that lands, so this holds only the fragment and the
/// place of the finger. ``DocumentLayout/point(on:scrolledBy:)`` finds the character.
struct TouchedText {
    /// The number of the item with the document in a ``MarkdownScrollView``, and 0 in another view.
    let item: UInt64

    fileprivate private(set) weak var document: DocumentLayout?

    /// The fragment as the reader saw it.
    fileprivate let fragment: PlacedFragment

    /// Where the finger landed, in points from the top-left corner of the document.
    fileprivate let point: CGPoint
}

/// A rectangle that a selection covers in a document.
package struct DocumentSelectionRect: Equatable, Sendable {
    /// The rectangle in points from the top-left corner of the document.
    package var rect: CGRect

    /// Whether the paragraph of the rectangle runs right to left.
    package var isRightToLeft: Bool

    /// The card that the rectangle scrolls with, or `nil` for one outside of cards.
    package var card: CardID?

    /// The rectangle where the text lies before the card scrolls, with the part that the card cuts off.
    package var unscrolledRect: CGRect

    /// Creates a rectangle, which lies outside of cards unless you name one.
    package init(
        rect: CGRect,
        isRightToLeft: Bool,
        card: CardID? = nil,
        unscrolledRect: CGRect? = nil
    ) {
        self.rect = rect
        self.isRightToLeft = isRightToLeft
        self.card = card
        self.unscrolledRect = unscrolledRect ?? rect
    }
}

/// The rectangles of a selection in the fragments of a document near the screen.
///
/// While text streams in or the reader scrolls, most of these fragments and the selected part of them
/// stay the same from one call to the next.
struct KnownSelectionRects {
    private struct Part {
        let range: Range<Int>
        let top: CGFloat
        let rects: [DocumentSelectionRect]
    }

    /// The rectangles of the call before this one, by the serial numbers of the fragments' layouts.
    private var earlier: [UInt64: Part] = [:]
    private var latest: [UInt64: Part] = [:]

    /// The fragments near the screen in the latest call, by their serial numbers, with their places.
    fileprivate var places: [FragmentPlace] = []

    fileprivate struct FragmentPlace: Equatable {
        let serial: UInt64
        let top: CGFloat

        init(_ fragment: PlacedFragment) {
            serial = fragment.serial
            top = fragment.top
        }
    }

    /// Whether another call follows, which makes the rectangles of whole fragments worth finding.
    private let isKept: Bool

    init(isKept: Bool = true) {
        self.isKept = isKept
    }

    /// How far the cards were scrolled in the latest call.
    private var offsets: [CardID: CGFloat] = [:]

    /// Forgets the fragments that the latest call left out, or all of them after a card scrolled.
    fileprivate mutating func startCall(
        with fragments: [PlacedFragment],
        scrolledBy offsets: [CardID: CGFloat]
    ) {
        places = fragments.map(FragmentPlace.init)
        earlier = offsets == self.offsets ? latest : [:]
        latest = [:]
        self.offsets = offsets
    }

    /// Returns the rectangles that a selection of a range covers in a fragment that lies in the area
    /// with all of its lines, or `nil` if the fragment or its place changed since the latest call.
    fileprivate mutating func rects(
        in range: Range<Int>,
        of fragment: PlacedFragment
    ) -> [DocumentSelectionRect]? {
        guard let known = earlier[fragment.serial], known.range == range, known.top == fragment.top
        else {
            return nil
        }
        latest[fragment.serial] = known
        return known.rects
    }

    /// Remembers the rectangles that a selection of a range covers in a fragment that lies in the area
    /// with all of its lines.
    fileprivate mutating func keep(
        _ rects: [DocumentSelectionRect],
        in range: Range<Int>,
        of fragment: PlacedFragment
    ) {
        if isKept {
            latest[fragment.serial] = Part(range: range, top: fragment.top, rects: rects)
        }
    }
}

extension DocumentLayout {
    /// The position before the first character of the laid-out fragments.
    package var textStart: DocumentTextPosition? {
        firstFragment.map { DocumentTextPosition(fragment: $0.id, offset: 0) }
    }

    /// The position after the last character of the laid-out fragments.
    package var textEnd: DocumentTextPosition? {
        lastFragment.map { DocumentTextPosition(fragment: $0.id, offset: $0.layout.textLength) }
    }

    /// Returns the fragment of a position and the position's offset in the fragment's current text.
    ///
    /// - Parameter position: A position.
    /// - Returns: The fragment and an offset no larger than the length of its text, or `nil` once
    ///   the document removed or replaced the fragment's block.
    package func resolve(_ position: DocumentTextPosition) -> (
        fragment: PlacedFragment, offset: Int
    )? {
        guard let fragment = fragment(position.fragment) else {
            return nil
        }
        return (fragment, min(max(0, position.offset), fragment.layout.textLength))
    }

    /// Returns the text of the fragment that holds a position.
    ///
    /// - Parameter position: A position.
    /// - Returns: The text, or `nil` once the document removed or replaced the fragment's block.
    package func fragmentText(at position: DocumentTextPosition) -> FragmentText? {
        fragment(position.fragment).map(FragmentText.init)
    }

    /// Returns whether the text before a position is the same as in an earlier text of its
    /// fragment.
    ///
    /// New text in a stream usually lands after a position. Inline syntax that resolves can still
    /// change the text before it. For example, an autolink drops its angle brackets once its
    /// closing bracket arrives.
    ///
    /// - Parameters:
    ///   - position: A position.
    ///   - earlier: The text of the position's fragment in an earlier layout.
    /// - Returns: `false` if the text before the position changed, or if the document removed or
    ///   replaced the fragment's block.
    package func hasSameText(
        before position: DocumentTextPosition,
        as earlier: FragmentText
    ) -> Bool {
        guard let fragment = fragment(position.fragment) else {
            return false
        }
        if fragment.serial == earlier.serial {
            return true
        }
        let offset = position.offset
        guard offset >= 0, offset <= earlier.length, offset <= fragment.layout.textLength else {
            return false
        }
        return fragment.layout.text.utf16.prefix(offset)
            .elementsEqual(earlier.text.utf16.prefix(offset))
    }

    /// Returns the order of two positions in the text.
    ///
    /// - Returns: The order, or `nil` once the document removed or replaced the block of either
    ///   position.
    package func compare(
        _ first: DocumentTextPosition,
        _ second: DocumentTextPosition
    ) -> ComparisonResult? {
        guard let order = compare(first.fragment, second.fragment) else {
            return nil
        }
        guard order == .orderedSame else {
            return order
        }
        if first.offset < second.offset {
            return .orderedAscending
        }
        return first.offset > second.offset ? .orderedDescending : .orderedSame
    }

    /// Returns the position a number of UTF-16 code units away from another.
    ///
    /// - Parameters:
    ///   - position: The position to start from.
    ///   - distance: The number of code units to move, which is negative to move back. The line
    ///     break between two fragments counts as one.
    /// - Returns: The position, or `nil` if it lies outside the text or the document removed or
    ///   replaced the block of `position`.
    package func position(
        _ position: DocumentTextPosition,
        movedBy distance: Int
    ) -> DocumentTextPosition? {
        guard let start = resolve(position) else {
            return nil
        }
        var fragment = start.fragment
        var offset = start.offset
        var remaining = distance
        while true {
            let target = offset + remaining
            if target >= 0, target <= fragment.layout.textLength {
                return DocumentTextPosition(fragment: fragment.id, offset: target)
            }
            if remaining > 0 {
                guard let next = self.fragment(after: fragment.id) else {
                    return nil
                }
                remaining -= fragment.layout.textLength - offset + 1
                fragment = next
                offset = 0
            } else {
                guard let previous = self.fragment(before: fragment.id) else {
                    return nil
                }
                remaining += offset + 1
                fragment = previous
                offset = previous.layout.textLength
            }
        }
    }

    /// Returns the position a number of characters away from another.
    ///
    /// A character is a grapheme cluster, as in
    /// ``LayoutFragment/characterRange(containing:)``.
    ///
    /// - Parameters:
    ///   - position: The position to start from.
    ///   - count: The number of characters to move, which is negative to move back. The line
    ///     break between two fragments counts as one.
    /// - Returns: The position, or `nil` if it lies outside the text or the document removed or
    ///   replaced the block of `position`.
    package func position(
        _ position: DocumentTextPosition,
        movedByCharacters count: Int
    ) -> DocumentTextPosition? {
        guard let start = resolve(position) else {
            return nil
        }
        var fragment = start.fragment
        var offset = start.offset
        for _ in 0..<count.magnitude {
            if count > 0 {
                if offset < fragment.layout.textLength {
                    offset = fragment.layout.characterRange(containing: offset).upperBound
                } else {
                    guard let next = self.fragment(after: fragment.id) else {
                        return nil
                    }
                    fragment = next
                    offset = 0
                }
            } else if offset > 0 {
                offset = fragment.layout.characterRange(containing: offset - 1).lowerBound
            } else {
                guard let previous = self.fragment(before: fragment.id) else {
                    return nil
                }
                fragment = previous
                offset = previous.layout.textLength
            }
        }
        return DocumentTextPosition(fragment: fragment.id, offset: offset)
    }

    /// Returns the position a number of lines above or below another, nearest to the horizontal
    /// place of its caret.
    ///
    /// The move counts the laid-out lines from the caret's line and lands on the last one, as
    /// ``LayoutFragment/offset(closestTo:onLine:)`` finds the caret on it. A line that holds only
    /// part of a character has no caret of its own, so a move down onto it lands after the
    /// character and a move up lands before it. A caret on a card keeps its place past the edge of
    /// the card, so a move from a part of a line that the card hides keeps its column.
    ///
    /// - Parameters:
    ///   - position: The position to start from.
    ///   - lines: The number of lines to move, which is negative to move up.
    ///   - offsets: How far in points each card is scrolled to the right, or to the left when the
    ///     distance is negative, by its id.
    /// - Returns: The position, or `nil` if no line lies that far away or the document removed or
    ///   replaced the block of `position`.
    package func position(
        _ position: DocumentTextPosition,
        movedByLines lines: Int,
        scrolledBy offsets: [CardID: CGFloat] = [:]
    ) -> DocumentTextPosition? {
        guard let start = resolve(position) else {
            return nil
        }
        guard lines != 0 else {
            return position
        }
        let caret = start.fragment.layout.caretRect(at: start.offset)
        var fragment = start.fragment
        var line = start.fragment.layout.line(ofCaretAt: start.offset) ?? -1
        let place = caret.midX - offset(ofLine: line, in: fragment, scrolledBy: offsets)
        for _ in 0..<lines.magnitude {
            let next = self.line(besideLine: line, of: fragment, below: lines > 0) {
                place + offset(of: $0.card, in: offsets)
            }
            guard let next else {
                return nil
            }
            (fragment, line) = next
        }
        guard fragment.layout.lines.indices.contains(line) else {
            return nil
        }
        let x = place + offset(ofLine: line, in: fragment, scrolledBy: offsets)
        let layout = fragment.layout
        var found = layout.offset(closestTo: x, onLine: line)
        if lines < 0, found > 0,
            layout.caretRect(at: found).minY >= layout.heights(ofLine: line).upperBound
        {
            found = layout.characterRange(containing: found - 1).lowerBound
        }
        return DocumentTextPosition(fragment: fragment.id, offset: found)
    }

    /// Returns the fragment and the index of the laid-out line above or below a line of a fragment.
    ///
    /// The result is `nil` if no line is there. The closure gives the horizontal place of the caret
    /// in a fragment. Markers beside a card are not a line of their own.
    private func line(
        besideLine line: Int,
        of fragment: PlacedFragment,
        below: Bool,
        x: (PlacedFragment) -> CGFloat
    ) -> (fragment: PlacedFragment, line: Int)? {
        if let target = fragment.layout.line(besideLine: line, below: below) {
            return (fragment, target)
        }
        var neighbor =
            below ? self.fragment(after: fragment.id) : self.fragment(before: fragment.id)
        while let candidate = neighbor {
            if !candidate.isMarker,
                let line = candidate.layout.line(enteredFromAbove: below, at: x(candidate))
            {
                return (candidate, line)
            }
            neighbor =
                below ? self.fragment(after: candidate.id) : self.fragment(before: candidate.id)
        }
        return nil
    }

    /// Returns the number of UTF-16 code units from one position to another, with the line break
    /// between two fragments counted as one.
    ///
    /// - Returns: The distance, which is negative if `end` comes before `start`, or 0 once the
    ///   document removed or replaced the block of either position.
    package func distance(from start: DocumentTextPosition, to end: DocumentTextPosition) -> Int {
        guard let order = compare(start, end), order != .orderedSame else {
            return 0
        }
        guard order == .orderedAscending else {
            return -distance(from: end, to: start)
        }
        var total = 0
        forEachFragment(from: start, to: end) { fragment, range, isLast in
            total += range.count + (isLast ? 0 : 1)
            return true
        }
        return total
    }

    /// Returns the text between two positions, with a line break between two fragments.
    ///
    /// - Returns: The text, which is empty if `end` does not come after `start`.
    package func text(from start: DocumentTextPosition, to end: DocumentTextPosition) -> String {
        var parts: [String] = []
        forEachFragment(from: start, to: end) { fragment, range, _ in
            parts.append((fragment.layout.text as NSString).substring(with: NSRange(range)))
            return true
        }
        return parts.joined(separator: "\n")
    }

    /// Returns whether ``copiedText(from:to:)`` finds text between two positions, which a selection
    /// of thematic breaks alone does not hold.
    ///
    /// The search stops at the first text it finds, so the text after it adds no cost.
    package func hasTextToCopy(from start: DocumentTextPosition, to end: DocumentTextPosition)
        -> Bool
    {
        var hasText = false
        forEachFragment(from: start, to: end) { fragment, range, _ in
            hasText = fragment.layout.hasTextBesideThematicBreaks(in: range)
            return !hasText
        }
        return hasText
    }

    /// Returns the text between two positions in the form that a reader copies.
    ///
    /// Fragments of one block are joined by a line break and blocks by an empty line. Markers
    /// beside a card share a line with the start of the code or the header row, as in the text of
    /// any other item. A line break inside a paragraph becomes a line feed, and zero-width spaces
    /// are left out. A formula gives its TeX with the delimiters of the source. A fragment that the
    /// range only touches at its edge adds nothing, and neither does a thematic break.
    ///
    /// The cells of a table row are joined by tabs. A line break inside a cell becomes a space when
    /// the range holds more than that cell, because a spreadsheet starts a new row at each line
    /// break.
    ///
    /// - Returns: The text, which is empty if `end` does not come after `start`.
    package func copiedText(from start: DocumentTextPosition, to end: DocumentTextPosition)
        -> String
    {
        var parts: [(fragment: PlacedFragment, range: Range<Int>, text: String)] = []
        forEachFragment(from: start, to: end) { fragment, range, _ in
            if let text = fragment.layout.copiedText(in: range) {
                parts.append((fragment, range, text))
            }
            return true
        }
        while parts.first?.text.isEmpty == true {
            parts.removeFirst()
        }
        while parts.last?.text.isEmpty == true {
            parts.removeLast()
        }
        var text = ""
        for (index, part) in parts.enumerated() {
            if index > 0 {
                let above = parts[index - 1].fragment
                if !above.id.isInSameBlock(as: part.fragment.id) {
                    text += "\n\n"
                } else if !above.isMarker
                    || !PartID.isPart(part.fragment.id.block, rightAfter: above.id.block)
                {
                    text += "\n"
                }
            }
            if let row = part.fragment.layout as? TableRowLayout,
                parts.count > 1 || row.spansCells(part.range)
            {
                text += part.text.replacing("\u{2028}", with: " ")
            } else {
                text += part.text
            }
        }
        return Self.copyCharacters(of: text)
    }

    /// Returns text with a line feed for each line break inside a paragraph and without zero-width
    /// spaces, as every copy holds it.
    nonisolated static func copyCharacters(of text: String) -> String {
        var text = text
        return text.withUTF8 { source in
            String(unsafeUninitializedCapacity: source.count) { copy in
                var count = 0
                var rest = source[...]
                while let byte = rest.first {
                    let isSpace = byte == 0xE2 && rest.starts(with: "\u{200B}".utf8)
                    let isLineBreak = byte == 0xE2 && rest.starts(with: "\u{2028}".utf8)
                    rest.removeFirst(isSpace || isLineBreak ? 3 : 1)
                    if !isSpace {
                        copy.initializeElement(at: count, to: isLineBreak ? 0x0A : byte)
                        count += 1
                    }
                }
                return count
            }
        }
    }

    /// Returns the part of the document between two positions, which can be written as Markdown or
    /// as HTML.
    ///
    /// The call builds only the text of the fragments that the part cuts again, and collects the
    /// others. It also builds the last one again if that has an image or a waiting formula, because
    /// either can still be hidden while the document streams.
    ///
    /// - Returns: `nil` if `end` does not come after `start`, and when ``locatedRecords(of:)``
    ///   finds no records for a fragment that the part cuts.
    func excerpt(
        from start: DocumentTextPosition,
        to end: DocumentTextPosition
    ) -> DocumentExcerpt? {
        var selected: [(fragment: PlacedFragment, shown: TextElement, range: Range<Int>)] = []
        forEachFragment(from: start, to: end) { fragment, range, _ in
            if !range.isEmpty, let shown = shownFragment(fragment.id)?.element {
                selected.append((fragment, shown, range))
            }
            return true
        }
        guard let first = selected.first, let last = selected.last else {
            return nil
        }
        lazy var firstText = sourceMappedText(of: first.fragment)
        lazy var lastText = selected.count == 1 ? firstText : sourceMappedText(of: last.fragment)
        let lower =
            first.range.lowerBound > 0
            ? firstText?.sourceStart(at: first.range.lowerBound)
            : first.shown.records.first.map { Int($0.start) }
        let mayHideText = last.shown.records.contains { $0.kind == .image || $0.isWaitingFormula }
        let upper =
            last.range.upperBound < last.fragment.layout.textLength
            ? lastText?.sourceEnd(at: last.range.upperBound)
            : (mayHideText ? lastText?.sourceEnd : nil)
                ?? last.shown.records.first.map { Int($0.end) }
        guard let lower, let upper, lower < upper else {
            return nil
        }
        var elements: [TextElement] = []
        var above: LayoutFragmentID?
        for (fragment, shown, _) in selected {
            let startsBlock = above?.isInSameBlock(as: fragment.id) != true
            let needsFirst = [.table, .code].contains(shown.records.first?.kind)
            if startsBlock, needsFirst, fragment.id.index > 0,
                let first = firstElement(besides: fragment.id)
            {
                elements.append(first)
            }
            elements.append(shown)
            above = fragment.id
        }
        return DocumentExcerpt(elements: elements, range: UInt32(lower)..<UInt32(upper))
    }

    /// Returns the text of a fragment with its places in the source, or `nil` when
    /// ``locatedRecords(of:)`` finds none.
    private func sourceMappedText(of fragment: PlacedFragment) -> SourceMappedText? {
        locatedRecords(of: fragment).map { shown, ranges in
            SourceMappedText(fragment.layout.text, of: shown, ranges: ranges)
        }
    }

    /// Finds what each record of a fragment shows in the fragment's text.
    ///
    /// The layout does not keep these places, so the call builds the text of the fragment again.
    ///
    /// - Parameter fragment: A laid-out fragment.
    /// - Returns: The fragment's element with the UTF-16 offsets of what each of its records shows,
    ///   or `nil` for a record that shows nothing. The result is `nil` when the fragment is not
    ///   laid out. It is also `nil` when a new image renderer waits for the layout, the fragment
    ///   shows no box of an earlier one, and the text leaves out an image whose address has not
    ///   arrived.
    func locatedRecords(of fragment: PlacedFragment) -> (shown: TextElement, ranges: [Range<Int>?])?
    {
        guard let (shown, style) = shownFragment(fragment.id) else {
            return nil
        }
        for renderer in [imageRenderer, fragment.layout.images.first?.renderer, nil] {
            if let ranges = recordRanges(
                of: fragment,
                showing: shown,
                style: style,
                imageRenderer: renderer
            ) {
                return (shown, ranges)
            }
        }
        return nil
    }

    /// Finds what each record of a fragment shows in the fragment's text, or returns `nil` when a
    /// style and an image renderer give other text, or the core refuses the text now.
    private func recordRanges(
        of fragment: PlacedFragment,
        showing shown: TextElement,
        style: CoreLayoutStyle,
        imageRenderer: ImageRenderer?
    ) -> [Range<Int>?]? {
        let block =
            (fragment.layout as? TableRowLayout)?.block ?? fragment.layout as? CoreBlockLayout
        let simplification = block?.simplification ?? .none
        let fonts = simplification == .none ? CoreFontState.shared : try? CoreFontState()
        let text = try? fonts?.attributedText(
            of: shown.records,
            style: style.simplified(by: simplification),
            width: width,
            wrappingWidth: width > 0 ? width : .infinity,
            imageRenderer: imageRenderer,
            simplification: simplification,
            locatesRecords: true
        )
        guard let text, text.string.utf16.elementsEqual(fragment.layout.text.utf16) else {
            return nil
        }
        return text.recordRanges.map { $0.isEmpty ? nil : $0 }
    }

    /// Returns the position nearest to a point.
    ///
    /// Beside a card, that is the position at the card's nearest edge. At the edge, a table can show
    /// only the space around a cell and hide the text of the cell. The position is then at the nearest
    /// character of the line that shows.
    ///
    /// UIKit asks for the position again during a long press and extends the selection to it (iOS 26.5
    /// simulator, 2026-12-30). The answer is therefore the same for a long press and for a handle of
    /// the selection.
    ///
    /// - Parameters:
    ///   - point: A point in points from the top-left corner of the document.
    ///   - offsets: How far in points each card is scrolled to the right, or to the left when the
    ///     distance is negative, by its id. A missing block has an offset of 0.
    /// - Returns: The position in the laid-out fragment nearest to the point, or `nil` if no
    ///   fragment is laid out.
    package func closestPosition(
        to point: CGPoint,
        scrolledBy offsets: [CardID: CGFloat] = [:]
    ) -> DocumentTextPosition? {
        fragment(nearestTo: point).map {
            position(closestTo: point, in: $0, scrolledBy: offsets)
        }
    }

    /// Returns the text that a finger lands on, or `nil` if no fragment is laid out.
    func touchedText(at point: CGPoint, item: UInt64 = 0) -> TouchedText? {
        fragment(nearestTo: point).map {
            TouchedText(item: item, document: self, fragment: $0, point: point)
        }
    }

    /// Returns where a finger would be if it had moved along with the character that it landed on.
    ///
    /// - Parameters:
    ///   - text: The text that the finger landed on.
    ///   - offsets: How far in points each card is scrolled to the right, or to the left when the
    ///     distance is negative, by its id.
    /// - Returns: A point in points from the top-left corner of the document, or `nil` for text of
    ///   another document and once this one changed the text before the character or removed its
    ///   block.
    func point(on text: TouchedText, scrolledBy offsets: [CardID: CGFloat]) -> CGPoint? {
        let position = position(closestTo: text.point, in: text.fragment, scrolledBy: offsets)
        guard text.document === self, let fragment = fragment(position.fragment),
            hasSameText(before: position, as: FragmentText(text.fragment))
        else {
            return nil
        }
        let earlier = text.fragment.layout.caretRect(at: position.offset)
        let caret = fragment.layout.caretRect(at: position.offset)
        return CGPoint(
            x: text.point.x + caret.midX - earlier.midX,
            y: text.point.y + caret.midY - earlier.midY + fragment.top - text.fragment.top
        )
    }

    private func position(
        closestTo point: CGPoint,
        in fragment: PlacedFragment,
        scrolledBy offsets: [CardID: CGFloat]
    ) -> DocumentTextPosition {
        let local = local(point, in: fragment, scrolledBy: offsets)
        let layout = fragment.layout
        let offset = layout.offset(closestTo: local)
        let closest = DocumentTextPosition(fragment: fragment.id, offset: offset)
        guard let card = card(of: fragment, at: local.y) else {
            return closest
        }
        let isBeside = !card.columns.contains(point.x)
        guard isBeside || layout is TableRowLayout else {
            return closest
        }
        let shown = shownColumns(of: card, scrolledBy: offsets)
        let characters = layout.characters(in: shown, onLineAt: local.y)
        let canMean = characters.contains {
            ($0.textRange.contains(offset - 1) || $0.textRange.contains(offset))
                && (Self.shows($0, in: shown) || !isBeside && $0.extent.contains(local.x))
        }
        let isInEmptyCell = ![offset - 1, offset].contains {
            layout.holdsCharacter(at: $0, onLinesIn: -.infinity..<(.infinity))
        }
        guard !canMean, isBeside || !isInEmptyCell,
            let character = characters.filter({ Self.shows($0, in: shown) })
                .min(by: { $0.distance(to: local.x) < $1.distance(to: local.x) })
        else {
            return closest
        }
        let ends = [character.textRange.lowerBound, character.textRange.upperBound]
        let distances = ends.map { abs(layout.caretRect(at: $0).minX - local.x) }
        return DocumentTextPosition(
            fragment: fragment.id,
            offset: distances[0] <= distances[1] ? ends[0] : ends[1]
        )
    }

    /// Returns whether a touch can mean the text between two positions.
    ///
    /// - Parameters:
    ///   - start: The start of the text.
    ///   - end: The end of the text.
    ///   - point: A point in points from the top-left corner of the document.
    ///   - offsets: How far in points each card is scrolled to the right, or to the left when the
    ///     distance is negative, by its id.
    /// - Returns: Whether some of the text shows at the point, or 8 points or half of the text or of a
    ///   character at one of its ends show anywhere. A card can hide the rest.
    func shows(
        from start: DocumentTextPosition,
        to end: DocumentTextPosition,
        at point: CGPoint,
        scrolledBy offsets: [CardID: CGFloat]
    ) -> Bool {
        let first = position(start, movedByCharacters: 1) ?? end
        let last = position(end, movedByCharacters: -1) ?? start
        return [(start, end), (start, first), (last, end)].contains { start, end in
            selectionRects(from: start, to: end, scrolledBy: offsets).contains {
                let shown = $0.rect
                let isAtPoint = shown.minX <= point.x && point.x <= shown.maxX
                return shown.width > 0
                    && (isAtPoint || shown.width >= min($0.unscrolledRect.width / 2, 8))
            }
        }
    }

    /// Returns what a closure finds first at the characters that a card shows on the line of a point,
    /// from the closest one on.
    ///
    /// White space does not count.
    ///
    /// - Parameters:
    ///   - point: A point in points from the top-left corner of the document.
    ///   - offsets: How far in points each card is scrolled to the right, or to the left when the
    ///     distance is negative, by its id.
    ///   - find: Takes the start of a character.
    /// - Returns: What the closure found, or `nil` when it found nothing or the line has no card.
    func firstFound<Found>(
        around point: CGPoint,
        scrolledBy offsets: [CardID: CGFloat],
        _ find: (DocumentTextPosition) -> Found?
    ) -> Found? {
        guard let fragment = fragment(nearestTo: point) else {
            return nil
        }
        let local = local(point, in: fragment, scrolledBy: offsets)
        guard let card = card(of: fragment, at: local.y) else {
            return nil
        }
        let shown = shownColumns(of: card, scrolledBy: offsets)
        let text = fragment.layout.text as NSString
        let characters = fragment.layout.characters(in: shown, onLineAt: local.y)
            .filter { character in
                let unit = Unicode.Scalar(text.character(at: character.textRange.lowerBound))
                return unit?.properties.isWhitespace != true && Self.shows(character, in: shown)
            }
            .sorted { $0.distance(to: local.x) < $1.distance(to: local.x) }
        for character in characters {
            let start = DocumentTextPosition(
                fragment: fragment.id,
                offset: character.textRange.lowerBound
            )
            if let found = find(start) {
                return found
            }
        }
        return nil
    }

    /// Returns the character under a point.
    ///
    /// The fragment nearest to the point finds the character, as
    /// ``LayoutFragment/characterRange(at:)`` describes for its layout.
    ///
    /// - Parameters:
    ///   - point: A point in points from the top-left corner of the document.
    ///   - offsets: How far in points each card is scrolled to the right, or to the left when the
    ///     distance is negative, by its id.
    /// - Returns: The start and the end of the character, or `nil` if the nearest fragment has no
    ///   text or no fragment is laid out.
    package func character(
        at point: CGPoint,
        scrolledBy offsets: [CardID: CGFloat] = [:]
    ) -> (start: DocumentTextPosition, end: DocumentTextPosition)? {
        guard let fragment = fragment(nearestTo: point) else {
            return nil
        }
        let local = local(point, in: fragment, scrolledBy: offsets)
        guard let range = fragment.layout.characterRange(at: local) else {
            return nil
        }
        return (
            DocumentTextPosition(fragment: fragment.id, offset: range.lowerBound),
            DocumentTextPosition(fragment: fragment.id, offset: range.upperBound)
        )
    }

    /// Returns the formula that a position lies in, or that starts or ends there.
    ///
    /// - Parameters:
    ///   - position: A position.
    ///   - isForward: Whether a formula that starts at the position counts, and not one that ends
    ///     there.
    /// - Returns: The start and the end of the formula, or `nil` without one and once the document
    ///   removed or replaced the fragment's block.
    package func formula(
        at position: DocumentTextPosition,
        isForward: Bool
    ) -> (start: DocumentTextPosition, end: DocumentTextPosition)? {
        guard let (fragment, offset) = resolve(position) else {
            return nil
        }
        let start = isForward ? offset : offset - 1
        guard let range = fragment.layout.formulas(in: start..<(start + 1)).first?.range else {
            return nil
        }
        return (
            DocumentTextPosition(fragment: fragment.id, offset: range.lowerBound),
            DocumentTextPosition(fragment: fragment.id, offset: range.upperBound)
        )
    }

    /// Returns the edge of the first formula that a move through the text comes to.
    ///
    /// - Parameters:
    ///   - position: The position that the move starts from, outside the formulas.
    ///   - limit: The position where the move ends, or `nil` for a move to the end of the document
    ///     or back to its start.
    ///   - isForward: Whether the move goes forward.
    /// - Returns: The start of a formula in a move forward and the end of one in a move backward,
    ///   which can be `position` itself, or `nil` if the move passes no formula.
    package func formulaEdge(
        from position: DocumentTextPosition,
        to limit: DocumentTextPosition?,
        isForward: Bool
    ) -> DocumentTextPosition? {
        guard var (fragment, offset) = resolve(position) else {
            return nil
        }
        while true {
            let formulas = fragment.layout.formulas
            let next = formulas.partitioningIndex {
                isForward ? $0.range.lowerBound >= offset : $0.range.upperBound > offset
            }
            if isForward ? next < formulas.count : next > 0 {
                let edge = DocumentTextPosition(
                    fragment: fragment.id,
                    offset: isForward
                        ? formulas[next].range.lowerBound : formulas[next - 1].range.upperBound
                )
                let past: ComparisonResult = isForward ? .orderedDescending : .orderedAscending
                return limit.map { compare(edge, $0) == past } == true ? nil : edge
            }
            guard fragment.id != limit?.fragment,
                let neighbor = isForward
                    ? self.fragment(after: fragment.id) : self.fragment(before: fragment.id)
            else {
                return nil
            }
            fragment = neighbor
            offset = isForward ? 0 : fragment.layout.textLength
        }
    }

    /// Returns a range whose ends lie between characters.
    ///
    /// A start inside a character moves to the character's start, and an end inside one moves
    /// to its end. An empty range stays empty at the start of its character.
    ///
    /// - Returns: The range, or `nil` once the document removed or replaced the block of either
    ///   position.
    package func characterAlignedRange(
        from start: DocumentTextPosition,
        to end: DocumentTextPosition
    ) -> (start: DocumentTextPosition, end: DocumentTextPosition)? {
        guard let first = resolve(start), let last = resolve(end) else {
            return nil
        }
        var startOffset = first.offset
        if startOffset < first.fragment.layout.textLength {
            startOffset = first.fragment.layout.characterRange(containing: startOffset).lowerBound
        }
        let alignedStart = DocumentTextPosition(fragment: first.fragment.id, offset: startOffset)
        guard first.fragment.id != last.fragment.id || first.offset != last.offset else {
            return (alignedStart, alignedStart)
        }
        var endOffset = last.offset
        if endOffset > 0 {
            endOffset = last.fragment.layout.characterRange(containing: endOffset - 1).upperBound
        }
        return (alignedStart, DocumentTextPosition(fragment: last.fragment.id, offset: endOffset))
    }

    /// Returns the caret at a position.
    ///
    /// A caret on a card stays inside the card, at its edge when the content is scrolled past it.
    ///
    /// - Parameters:
    ///   - position: The position of the caret.
    ///   - offsets: How far in points each card is scrolled to the right, or to the left when the
    ///     distance is negative, by its id.
    /// - Returns: A rectangle in points from the top-left corner of the document, or `nil` once the
    ///   document removed or replaced the block of `position`.
    package func caretRect(
        at position: DocumentTextPosition,
        scrolledBy offsets: [CardID: CGFloat] = [:]
    ) -> CGRect? {
        guard let resolved = resolve(position) else {
            return nil
        }
        let fragment = resolved.fragment
        let formulaCard =
            fragment.layout.formulaCards.isEmpty
            ? nil
            : fragment.layout.line(ofCaretAt: resolved.offset)
                .flatMap(fragment.layout.formulaCard(onLine:))
        return visibleRect(
            fragment.layout.caretRect(at: resolved.offset).offsetBy(dx: 0, dy: fragment.top),
            on: card(of: fragment, formulaCard: formulaCard),
            scrolledBy: offsets
        )
    }

    /// Returns whether the paragraph that holds a position runs right to left.
    package func isRightToLeft(at position: DocumentTextPosition) -> Bool {
        guard let resolved = resolve(position) else {
            return false
        }
        return resolved.fragment.layout.isRightToLeft(at: resolved.offset)
    }

    /// Returns the rectangles that a selection from one position to another covers.
    ///
    /// A rectangle on a card stays inside the card. The part that the content is scrolled past is
    /// cut off, down to no width at the card's edge.
    ///
    /// - Parameters:
    ///   - start: The start of the selection.
    ///   - end: The end of the selection.
    ///   - offsets: How far in points each card is scrolled to the right, or to the left when the
    ///     distance is negative, by its id.
    /// - Returns: The rectangles in the order of the text, or none if `end` does not come after
    ///   `start`.
    package func selectionRects(
        from start: DocumentTextPosition,
        to end: DocumentTextPosition,
        scrolledBy offsets: [CardID: CGFloat] = [:]
    ) -> [DocumentSelectionRect] {
        var rects: [DocumentSelectionRect] = []
        forEachFragment(from: start, to: end) { fragment, range, _ in
            append(
                fragment.layout.selectionRects(in: range),
                of: fragment,
                scrolledBy: offsets,
                to: &rects
            )
            return true
        }
        return rects
    }

    /// Returns the rectangles that a selection from one position to another covers on the lines
    /// whose ``LayoutFragment/heights(ofLine:)`` overlap an area of the document, with the
    /// selection's ends.
    ///
    /// The work grows with the lines in the area, not with the selection, so a view can show a
    /// long selection near its visible part at the cost of that part. Each rectangle in the area
    /// is one that ``selectionRects(from:to:scrolledBy:)`` returns, so a rectangle on a card stays
    /// inside the card.
    ///
    /// UIKit puts the handles of a selection at its first and last rectangles. When the area
    /// leaves out an end of the selection, a rectangle of no width at the caret of that end stands
    /// first or last in its place, so that the handle stays at the end and no highlight shows
    /// there.
    ///
    /// - Parameters:
    ///   - start: The start of the selection.
    ///   - end: The end of the selection.
    ///   - area: The part of the document in points from its top-left corner.
    ///   - offsets: How far in points each card is scrolled to the right, or to the left when the
    ///     distance is negative, by its id.
    /// - Returns: The rectangles in the order of the text, or an empty array when `end` does not
    ///   come after `start` or the document no longer holds them.
    package func selectionRects(
        from start: DocumentTextPosition,
        to end: DocumentTextPosition,
        in area: CGRect,
        scrolledBy offsets: [CardID: CGFloat] = [:]
    ) -> [DocumentSelectionRect] {
        var known = KnownSelectionRects(isKept: false)
        return selectionRects(from: start, to: end, in: area, scrolledBy: offsets, known: &known)
    }

    /// Returns the rectangles of ``selectionRects(from:to:in:scrolledBy:)``, and finds only those of
    /// fragments that changed since an earlier call with the same known ones.
    func selectionRects(
        from start: DocumentTextPosition,
        to end: DocumentTextPosition,
        in area: CGRect,
        scrolledBy offsets: [CardID: CGFloat],
        known: inout KnownSelectionRects
    ) -> [DocumentSelectionRect] {
        guard compare(start, end) == .orderedAscending, let first = resolve(start),
            let last = resolve(end)
        else {
            return []
        }
        var rects: [DocumentSelectionRect] = []
        var holdsStart = false
        var holdsEnd = false
        let fragments = fragments(drawingIn: area)
        known.startCall(with: fragments, scrolledBy: offsets)
        let from = fragments.partitioningIndex {
            compare($0.id, first.fragment.id) != .orderedAscending
        }
        let through = fragments.partitioningIndex {
            compare($0.id, last.fragment.id) == .orderedDescending
        }
        for fragment in fragments[from..<max(from, through)] {
            let lower = fragment.id == first.fragment.id ? first.offset : 0
            let upper =
                fragment.id == last.fragment.id
                ? max(lower, last.offset) : fragment.layout.textLength
            if let part = known.rects(in: lower..<upper, of: fragment) {
                rects += part
                holdsStart = holdsStart || fragment.id == first.fragment.id && !part.isEmpty
                holdsEnd = holdsEnd || fragment.id == last.fragment.id && !part.isEmpty
                continue
            }
            let band = (area.minY - fragment.top)..<(area.maxY - fragment.top)
            let parts = fragment.layout.selectionRects(in: lower..<upper, onLinesIn: band)
            if !parts.isEmpty {
                if fragment.id == first.fragment.id {
                    holdsStart = fragment.layout.holdsCharacter(at: lower, onLinesIn: band)
                }
                if fragment.id == last.fragment.id {
                    holdsEnd = fragment.layout.holdsCharacter(at: upper - 1, onLinesIn: band)
                }
            }
            let count = rects.count
            append(parts, of: fragment, scrolledBy: offsets, to: &rects)
            if band.lowerBound <= 0, band.upperBound >= fragment.layout.height {
                known.keep(Array(rects[count...]), in: lower..<upper, of: fragment)
            }
        }
        if !holdsStart, let caret = caretRect(at: start, scrolledBy: offsets) {
            rects.insert(endRect(at: caret, isRightToLeft: isRightToLeft(at: start)), at: 0)
        }
        if !holdsEnd, let caret = caretRect(at: end, scrolledBy: offsets) {
            rects.append(endRect(at: caret, isRightToLeft: isRightToLeft(at: end)))
        }
        return rects
    }

    /// Returns whether an area has other fragments than it had in the latest call of
    /// ``selectionRects(from:to:in:scrolledBy:known:)`` with some known rectangles.
    func hasOtherFragments(than known: KnownSelectionRects, in area: CGRect) -> Bool {
        fragments(drawingIn: area).map(KnownSelectionRects.FragmentPlace.init) != known.places
    }

    /// Returns a selection rectangle of no width at a caret, which marks an end of a selection
    /// without a highlight.
    private func endRect(at caret: CGRect, isRightToLeft: Bool) -> DocumentSelectionRect {
        DocumentSelectionRect(
            rect: CGRect(x: caret.minX, y: caret.minY, width: 0, height: caret.height),
            isRightToLeft: isRightToLeft
        )
    }

    /// Appends selection rectangles in a fragment's coordinates to rectangles in the document's.
    private func append(
        _ parts: [FragmentSelectionRect],
        of fragment: PlacedFragment,
        scrolledBy offsets: [CardID: CGFloat],
        to rects: inout [DocumentSelectionRect]
    ) {
        let cardOfFragment = parts.isEmpty ? nil : card(of: fragment, formulaCard: nil)
        for part in parts {
            let cardOfFormula = part.formulaCard.flatMap { card(of: fragment, formulaCard: $0) }
            let interior = cardOfFormula ?? cardOfFragment
            let rect = part.rect.offsetBy(dx: 0, dy: fragment.top)
            rects.append(
                DocumentSelectionRect(
                    rect: visibleRect(rect, on: interior, scrolledBy: offsets),
                    isRightToLeft: part.isRightToLeft,
                    card: interior?.id,
                    unscrolledRect: rect
                )
            )
        }
    }

    /// Returns the horizontal content offset in points of a card, or 0 without a card.
    func offset(of card: CardID?, in offsets: [CardID: CGFloat]) -> CGFloat {
        card.flatMap { offsets[$0] } ?? 0
    }

    /// Returns the horizontal content offset in points of the card that a line of a fragment lies
    /// on, or 0 for a line without one.
    private func offset(
        ofLine line: Int,
        in fragment: PlacedFragment,
        scrolledBy offsets: [CardID: CGFloat]
    ) -> CGFloat {
        let formulaCard = fragment.layout.formulaCard(onLine: line)
        return offset(of: card(of: fragment, formulaCard: formulaCard)?.id, in: offsets)
    }

    /// Returns the card that a fragment draws on at a height in points from the top of the
    /// fragment.
    private func card(of fragment: PlacedFragment, at y: CGFloat) -> CardInterior? {
        card(of: fragment, formulaCard: fragment.layout.formulaCard(at: y))
    }

    /// Returns a point of the document in a fragment's coordinates, moved by the scroll offset of
    /// the card that the fragment draws on at the height of the point.
    ///
    /// The space beside a card does not scroll, so a point there counts as one at the nearest edge
    /// of the card.
    private func local(
        _ point: CGPoint,
        in fragment: PlacedFragment,
        scrolledBy offsets: [CardID: CGFloat]
    ) -> CGPoint {
        let y = point.y - fragment.top
        guard let card = card(of: fragment, at: y) else {
            return CGPoint(x: point.x, y: y)
        }
        let x = min(max(point.x, card.columns.lowerBound), card.columns.upperBound)
        return CGPoint(x: x + offset(of: card.id, in: offsets), y: y)
    }

    /// Returns the horizontal places in the coordinates of a fragment that a card shows.
    private func shownColumns(
        of card: CardInterior,
        scrolledBy offsets: [CardID: CGFloat]
    ) -> ClosedRange<CGFloat> {
        let offset = offset(of: card.id, in: offsets)
        return (card.columns.lowerBound + offset)...(card.columns.upperBound + offset)
    }

    /// Returns whether a card shows 8 points or half of a character.
    private static func shows(
        _ character: CoreDisplayList.GraphemeEdges,
        in shown: ClosedRange<CGFloat>
    ) -> Bool {
        let extent = character.extent
        let width =
            min(extent.upperBound, shown.upperBound) - max(extent.lowerBound, shown.lowerBound)
        return width > 0 && width >= min((extent.upperBound - extent.lowerBound) / 2, 8)
    }

    /// Moves a rectangle by the scroll offset of its card and cuts it to the inside of the card,
    /// or returns it as it is without a card.
    ///
    /// A rectangle wholly outside the card keeps its height and gets no width at the card's
    /// nearest edge.
    func visibleRect(
        _ rect: CGRect,
        on card: CardInterior?,
        scrolledBy offsets: [CardID: CGFloat]
    ) -> CGRect {
        guard let card else {
            return rect
        }
        let moved = rect.offsetBy(dx: -(offsets[card.id] ?? 0), dy: 0)
        let columns = card.columns
        let minX = min(max(moved.minX, columns.lowerBound), columns.upperBound)
        let maxX = min(max(moved.maxX, columns.lowerBound), columns.upperBound)
        return CGRect(x: minX, y: moved.minY, width: maxX - minX, height: moved.height)
    }

    /// Calls a closure for each laid-out fragment from the fragment of one position to the fragment
    /// of another, with the UTF-16 range of the fragment's text between the positions.
    ///
    /// The closure returns whether to go on to the next fragment. It does not run if `end` does not
    /// come after `start`.
    private func forEachFragment(
        from start: DocumentTextPosition,
        to end: DocumentTextPosition,
        _ body: (_ fragment: PlacedFragment, _ range: Range<Int>, _ isLast: Bool) -> Bool
    ) {
        guard compare(start, end) == .orderedAscending, let first = resolve(start),
            let last = resolve(end)
        else {
            return
        }
        var fragment = first.fragment
        var lower = first.offset
        while fragment.id != last.fragment.id {
            guard body(fragment, lower..<fragment.layout.textLength, false),
                let next = self.fragment(after: fragment.id)
            else {
                return
            }
            fragment = next
            lower = 0
        }
        _ = body(fragment, lower..<max(lower, last.offset), true)
    }

    /// Returns the laid-out fragment nearest to the height of a point in the document.
    ///
    /// A fragment reaches as far as its box and its ink. Of two fragments that both reach the
    /// height, the one that ``PlacedFragment/upperFragmentHolds(_:upper:lower:)`` gives it to wins.
    /// Markers beside a card win over the code only outside the card.
    private func fragment(nearestTo point: CGPoint) -> PlacedFragment? {
        let y = point.y
        var reach: CGFloat = 64
        while true {
            var nearest: PlacedFragment?
            for fragment in fragments(
                drawingIn: CGRect(x: 0, y: y - reach, width: 0, height: 2 * reach)
            )
            where !isOnCard(beside: fragment, at: point.x) {
                guard let best = nearest else {
                    nearest = fragment
                    continue
                }
                let distance = Self.distance(from: y, to: fragment)
                let bestDistance = Self.distance(from: y, to: best)
                if distance < bestDistance
                    || (distance == 0 && bestDistance == 0 && !best.isMarker
                        && !PlacedFragment.upperFragmentHolds(y, upper: best, lower: fragment))
                {
                    nearest = fragment
                }
            }
            if let nearest {
                return nearest
            }
            if y - reach < 0, y + reach > height {
                return nil
            }
            reach *= 4
        }
    }

    private static func distance(from y: CGFloat, to fragment: PlacedFragment) -> CGFloat {
        let extent = fragment.verticalExtent
        return max(0, extent.lowerBound - y, y - extent.upperBound)
    }
}
