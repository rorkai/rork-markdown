import CRorkMarkdown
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

/// A rectangle that a selection covers in a document.
package struct DocumentSelectionRect: Equatable, Sendable {
    /// The rectangle in points from the top-left corner of the document.
    package var rect: CGRect

    /// Whether the text in the rectangle runs right to left.
    ///
    /// A selection that starts in such text starts at the right edge of the rectangle, and one that
    /// ends there ends at the left edge.
    package var isRightToLeft: Bool

    /// The card that the rectangle scrolls with, or `nil` for one outside of cards.
    package var card: CardID?

    /// The rectangle where the text lies before the card scrolls, with the part that the card cuts off.
    ///
    /// It ends at the edges of the content of the card.
    package var unscrolledRect: CGRect

    /// Whether the selection starts at an edge of the rectangle.
    package var containsStart: Bool

    /// Whether the selection ends at an edge of the rectangle.
    package var containsEnd: Bool

    /// Creates a rectangle, which lies outside of cards unless you name one.
    package init(
        rect: CGRect,
        isRightToLeft: Bool,
        card: CardID? = nil,
        unscrolledRect: CGRect? = nil,
        containsStart: Bool = false,
        containsEnd: Bool = false
    ) {
        self.rect = rect
        self.isRightToLeft = isRightToLeft
        self.card = card
        self.unscrolledRect = unscrolledRect ?? rect
        self.containsStart = containsStart
        self.containsEnd = containsEnd
    }

    /// Creates a rectangle of no width at the caret of an end that no highlight shows.
    fileprivate init(endAt caret: CGRect, isStart: Bool) {
        self.init(
            rect: CGRect(x: caret.minX, y: caret.minY, width: 0, height: caret.height),
            isRightToLeft: false,
            containsStart: isStart,
            containsEnd: !isStart
        )
    }
}

/// The latest rectangles of a selection in a document near the screen.
///
/// A view asks for them in every frame that lays it out, and most of these frames change nothing in
/// the document.
package struct KnownSelectionRects {
    /// What the rectangles depend on besides the text of the fragments.
    fileprivate struct Question: Equatable {
        let start: DocumentTextPosition?
        let end: DocumentTextPosition?
        let area: CGRect
        let offsets: [CardID: CGFloat]
        let places: [FragmentPlace]
    }

    fileprivate struct FragmentPlace: Equatable {
        let serial: UInt64
        let top: CGFloat

        init(_ fragment: PlacedFragment) {
            serial = fragment.serial
            top = fragment.top
        }
    }

    fileprivate var question: Question?
    fileprivate var rects: [DocumentSelectionRect] = []

    package init() {}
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

    /// Returns the order of two positions in the text.
    ///
    /// - Returns: The order, or `nil` once the document removed or replaced the block of either
    ///   position.
    package func compare(
        _ first: DocumentTextPosition,
        _ second: DocumentTextPosition
    ) -> ComparisonResult? {
        core.compare(first, second)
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
    /// A character is a grapheme cluster or a formula, as the core finds it.
    ///
    /// - Parameters:
    ///   - position: The position to start from.
    ///   - count: The number of characters to move, which is negative to move back. The line
    ///     break between two fragments counts as one.
    ///   - texts: The texts of the selection, which keep what the core lays out again.
    /// - Returns: The position, or `nil` if it lies outside the laid-out text or the document removed
    ///   or replaced the block of `position`.
    package func position(
        _ position: DocumentTextPosition,
        movedByCharacters count: Int,
        keeping texts: SelectedTexts? = nil
    ) -> DocumentTextPosition? {
        guard let start = laidOut(position) else {
            return nil
        }
        let moved = core.caret(
            DocumentCaret(start),
            movedBy: count,
            isByLines: false,
            cards: [],
            keeping: texts
        )
        return moved.flatMap { laidOut($0.position) }
    }

    /// Returns the caret a number of lines above or below another, nearest to its horizontal place.
    ///
    /// A caret on a card keeps its place past the edge of the card, so a move from a part of a line
    /// that the card hides keeps its column. Markers beside a card are not a line of their own.
    ///
    /// A move that ends too early is tried again with every card on the way, because a scrolled table
    /// can have a column with more lines at the place of the caret.
    ///
    /// - Parameters:
    ///   - caret: The caret to start from.
    ///   - lines: The number of lines to move, which is negative to move up.
    ///   - offsets: How far in points each card is scrolled to the right, or to the left when the
    ///     distance is negative, by its id.
    ///   - texts: The texts of the selection, which keep what the core lays out again.
    /// - Returns: The caret, or `nil` if no line lies that far away or the document removed or
    ///   replaced the block of the caret.
    package func caret(
        _ caret: DocumentCaret,
        movedByLines lines: Int,
        scrolledBy offsets: [CardID: CGFloat] = [:],
        keeping texts: SelectedTexts? = nil
    ) -> DocumentCaret? {
        guard let (fragment, offset) = resolve(caret.position) else {
            return nil
        }
        let start = DocumentCaret(
            DocumentTextPosition(fragment: fragment.id, offset: offset),
            isUpstream: caret.isUpstream
        )
        func move(from top: CGFloat, to bottom: CGFloat) -> DocumentCaret? {
            findCaret(from: top, to: bottom, scrolledBy: offsets) {
                core.caret(start, movedBy: lines, isByLines: true, cards: $0, keeping: texts)
            }?.caret
        }
        if let moved = move(from: fragment.top, to: fragment.bottom) {
            return moved
        }
        guard lines.magnitude > 1 else {
            return nil
        }
        return lines > 0 ? move(from: fragment.top, to: height) : move(from: 0, to: fragment.bottom)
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

    /// Returns the caret nearest to a point.
    ///
    /// Beside a card, that is the closest text that the card shows. At the edge, a table can show only
    /// the space around a cell and hide the text of the cell. The caret is then at the nearest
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
    ///   - texts: The texts of the selection, which keep what the core lays out again.
    /// - Returns: The caret in the laid-out fragment nearest to the point, or `nil` if no fragment is
    ///   laid out.
    package func caret(
        closestTo point: CGPoint,
        scrolledBy offsets: [CardID: CGFloat] = [:],
        keeping texts: SelectedTexts? = nil
    ) -> DocumentCaret? {
        findCaret(closestTo: point, scrolledBy: offsets, keeping: texts)?.caret
    }

    /// Returns the position of the caret nearest to a point, as
    /// ``caret(closestTo:scrolledBy:keeping:)`` finds it.
    package func closestPosition(
        to point: CGPoint,
        scrolledBy offsets: [CardID: CGFloat] = [:]
    ) -> DocumentTextPosition? {
        caret(closestTo: point, scrolledBy: offsets)?.position
    }

    /// Returns the caret that the core finds with the cards between two heights, and the cards that it
    /// needed for that.
    ///
    /// The answer can lie further away, such as on a card below the last line that the heights reach.
    /// The core then needs that card too and gets the question again.
    private func findCaret(
        from top: CGFloat,
        to bottom: CGFloat,
        scrolledBy offsets: [CardID: CGFloat],
        _ ask: ([RmdTouchCard]) -> DocumentCaret?
    ) -> (caret: DocumentCaret, cards: [RmdTouchCard])? {
        var (top, bottom) = (top, bottom)
        while true {
            let cards = touchCards(from: top, to: bottom, scrolledBy: offsets)
            guard let caret = ask(cards), let fragment = fragment(caret.position.fragment) else {
                return nil
            }
            if fragment.top <= bottom, top <= fragment.bottom {
                return (caret, cards)
            }
            top = min(top, fragment.top)
            bottom = max(bottom, fragment.bottom)
        }
    }

    /// Returns the caret nearest to a point with the cards that it depends on.
    private func findCaret(
        closestTo point: CGPoint,
        scrolledBy offsets: [CardID: CGFloat],
        keeping texts: SelectedTexts?
    ) -> (caret: DocumentCaret, cards: [RmdTouchCard])? {
        findCaret(from: point.y, to: point.y, scrolledBy: offsets) {
            core.caret(closestTo: point, cards: $0, keeping: texts)
        }
    }

    /// Returns a position with an offset in the current text of its fragment, or `nil` if the fragment
    /// is not laid out.
    private func laidOut(_ position: DocumentTextPosition) -> DocumentTextPosition? {
        resolve(position).map { DocumentTextPosition(fragment: $0.fragment.id, offset: $0.offset) }
    }

    /// Notes the text that a finger lands on, or returns `nil` if no fragment is laid out.
    ///
    /// Every scroll and every tap starts with a finger that lands, so this searches for no character.
    /// ``point(on:keeping:)`` does, once the text changed.
    package func touchedText(
        at point: CGPoint,
        scrolledBy offsets: [CardID: CGFloat],
        item: UInt64 = 0
    ) -> TouchedText? {
        let reach: CGFloat = 64
        let cards = touchCards(from: point.y - reach, to: point.y + reach, scrolledBy: offsets)
        return core.touchedText(at: point, cards: cards).map {
            TouchedText(item: item, document: self, touched: $0)
        }
    }

    /// Returns where a finger would be if it had moved along with the character that it landed on.
    ///
    /// - Parameters:
    ///   - text: The text that the finger landed on.
    ///   - texts: The texts of the selection, which keep what the core lays out again.
    /// - Returns: A point in points from the top-left corner of the document, or `nil` for text of
    ///   another document and once this one changed the text before the character or removed its
    ///   block.
    package func point(on text: TouchedText, keeping texts: SelectedTexts? = nil) -> CGPoint? {
        text.document === self ? core.point(on: text, keeping: texts) : nil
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

    /// Returns the character nearest to a point.
    ///
    /// A formula counts as one character. At the edge of a card, this is the closest character that
    /// shows at least half or 8 points of its width.
    ///
    /// - Parameters:
    ///   - point: A point in points from the top-left corner of the document.
    ///   - offsets: How far in points each card is scrolled to the right, or to the left when the
    ///     distance is negative, by its id.
    ///   - texts: The texts of the selection, which keep what the core lays out again.
    /// - Returns: The start and the end of the character, or `nil` if the nearest fragment has no
    ///   text or no fragment is laid out.
    package func character(
        at point: CGPoint,
        scrolledBy offsets: [CardID: CGFloat] = [:],
        keeping texts: SelectedTexts? = nil
    ) -> (start: DocumentTextPosition, end: DocumentTextPosition)? {
        findCaret(closestTo: point, scrolledBy: offsets, keeping: texts).flatMap {
            core.character(closestTo: point, cards: $0.cards, keeping: texts)
        }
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
    /// A start inside a character or a formula moves to its start, and an end inside one moves to its
    /// end. An empty range stays empty at the start of its character.
    ///
    /// - Returns: The range, or `nil` once the document removed or replaced the block of either
    ///   position.
    package func characterAlignedRange(
        from start: DocumentTextPosition,
        to end: DocumentTextPosition,
        keeping texts: SelectedTexts? = nil
    ) -> (start: DocumentTextPosition, end: DocumentTextPosition)? {
        guard let start = laidOut(start), let end = laidOut(end) else {
            return nil
        }
        return core.wholeCharacters(of: (start, end), keeping: texts)
    }

    /// Remembers the texts of the fragments that hold the ends of a selection.
    ///
    /// - Parameters:
    ///   - start: The start, or `nil` for a selection that starts in another document.
    ///   - end: The end, or `nil` for a selection that ends in another document.
    ///   - texts: The texts of the selection.
    package func holdSelection(
        from start: DocumentTextPosition?,
        to end: DocumentTextPosition?,
        in texts: SelectedTexts
    ) {
        core.hold(from: start, to: end, in: texts)
    }

    /// Returns a selection after the text changed.
    ///
    /// New text in a stream usually lands after a selection. Inline syntax that resolves can still
    /// change the text before its end, which ends the selection. For example, an autolink drops its
    /// angle brackets once its closing bracket arrives. When new text joins the last selected
    /// character, such as a skin tone after an emoji, the selection grows to hold all of it.
    ///
    /// - Parameters:
    ///   - start: The start, or `nil` for a selection that starts in another document.
    ///   - end: The end, or `nil` for a selection that ends in another document.
    ///   - texts: The texts that ``holdSelection(from:to:in:)`` remembered.
    /// - Returns: The same ends on the same text, or `nil` once the document removed that text or
    ///   changed the text before an end.
    package func keptSelection(
        from start: DocumentTextPosition?,
        to end: DocumentTextPosition?,
        in texts: SelectedTexts
    ) -> (start: DocumentTextPosition?, end: DocumentTextPosition?)? {
        core.kept(from: start, to: end, in: texts)
    }

    /// Returns where the caret of a position lies, 2 points wide and as tall as its line.
    ///
    /// A caret on a card stays inside the card, at its edge when the content is scrolled past it.
    ///
    /// - Parameters:
    ///   - position: The position of the caret.
    ///   - isUpstream: Whether the caret belongs to the text before the position, as in
    ///     ``DocumentCaret/isUpstream``.
    ///   - offsets: How far in points each card is scrolled to the right, or to the left when the
    ///     distance is negative, by its id.
    ///   - texts: The texts of the selection, which keep what the core lays out again.
    /// - Returns: A rectangle in points from the top-left corner of the document, or `nil` once the
    ///   document removed or replaced the block of `position`.
    package func caretRect(
        at position: DocumentTextPosition,
        isUpstream: Bool = false,
        scrolledBy offsets: [CardID: CGFloat] = [:],
        keeping texts: SelectedTexts? = nil
    ) -> CGRect? {
        guard let (fragment, offset) = resolve(position) else {
            return nil
        }
        let position = DocumentTextPosition(fragment: fragment.id, offset: offset)
        return core.rect(
            of: DocumentCaret(position, isUpstream: isUpstream),
            cards: touchCards(from: fragment.top, to: fragment.bottom, scrolledBy: offsets),
            keeping: texts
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
    /// The result is that of ``selectionRects(from:to:in:scrolledBy:keeping:)`` for an area that holds
    /// all of the selection.
    package func selectionRects(
        from start: DocumentTextPosition,
        to end: DocumentTextPosition,
        scrolledBy offsets: [CardID: CGFloat] = [:]
    ) -> [DocumentSelectionRect] {
        guard let first = fragment(start.fragment), let last = fragment(end.fragment) else {
            return []
        }
        let top = first.verticalExtent.lowerBound
        let bottom = max(top, last.verticalExtent.upperBound)
        let area = CGRect(x: 0, y: top, width: width, height: bottom - top)
        return selectionRects(from: start, to: end, in: area, scrolledBy: offsets)
    }

    /// Returns the rectangles that a selection covers on the lines in an area of the document, with the
    /// selection's ends.
    ///
    /// The work grows with the lines in the area and not with the selection, so a view can show a long
    /// selection near its visible part at the cost of that part. A rectangle on a card stays inside the
    /// card, and it has no width when the card hides its text.
    ///
    /// UIKit puts the handles at the rectangles that hold the ends. When no rectangle shows an end, one
    /// of no width at the caret of that end stands first or last in the array, so that the handle stays
    /// at the end and no highlight shows there.
    ///
    /// - Parameters:
    ///   - start: The start of the selection, or `nil` for one that starts above the document.
    ///   - end: The end of the selection, or `nil` for one that ends below the document.
    ///   - area: The part of the document in points from its top-left corner.
    ///   - offsets: How far in points each card is scrolled to the right, or to the left when the
    ///     distance is negative, by its id.
    ///   - texts: The texts of the selection, which keep what the core lays out again.
    /// - Returns: The rectangles from top to bottom, or an empty array when `end` does not come after
    ///   `start` or the document no longer holds them.
    package func selectionRects(
        from start: DocumentTextPosition?,
        to end: DocumentTextPosition?,
        in area: CGRect,
        scrolledBy offsets: [CardID: CGFloat] = [:],
        keeping texts: SelectedTexts? = nil
    ) -> [DocumentSelectionRect] {
        if let start, let end, compare(start, end) != .orderedAscending {
            return []
        }
        let cards = placedTouchCards(from: area.minY, to: area.maxY, scrolledBy: offsets)
        var rects = core.selectedAreas(
            from: start,
            to: end,
            in: area.minY..<max(area.minY, area.maxY),
            cards: cards.map(\.card),
            keeping: texts
        ).map { area in
            let card = area.card < cards.count ? cards[area.card] : nil
            var uncut = CGRect(area.uncut)
            if let content = card?.content {
                let left = max(uncut.minX, content.lowerBound)
                uncut.size.width = max(0, min(uncut.maxX, content.upperBound) - left)
                uncut.origin.x = left
            }
            return DocumentSelectionRect(
                rect: CGRect(area.frame),
                isRightToLeft: area.is_right_to_left,
                card: card?.id,
                unscrolledRect: uncut,
                containsStart: area.contains_start,
                containsEnd: area.contains_end
            )
        }
        if let start, !rects.contains(where: \.containsStart),
            let caret = caretRect(at: start, scrolledBy: offsets, keeping: texts)
        {
            rects.insert(DocumentSelectionRect(endAt: caret, isStart: true), at: 0)
        }
        if let end, !rects.contains(where: \.containsEnd),
            let caret = caretRect(at: end, isUpstream: true, scrolledBy: offsets, keeping: texts)
        {
            rects.append(DocumentSelectionRect(endAt: caret, isStart: false))
        }
        return rects
    }

    /// Returns the rectangles of ``selectionRects(from:to:in:scrolledBy:keeping:)``, which are the known
    /// ones while nothing that they depend on changed.
    package func selectionRects(
        from start: DocumentTextPosition?,
        to end: DocumentTextPosition?,
        in area: CGRect,
        scrolledBy offsets: [CardID: CGFloat],
        keeping texts: SelectedTexts?,
        known: inout KnownSelectionRects
    ) -> [DocumentSelectionRect] {
        let question = KnownSelectionRects.Question(
            start: start,
            end: end,
            area: area,
            offsets: offsets,
            places: fragments(drawingIn: area).map(KnownSelectionRects.FragmentPlace.init)
        )
        if question != known.question {
            known.question = question
            known.rects = selectionRects(
                from: start,
                to: end,
                in: area,
                scrolledBy: offsets,
                keeping: texts
            )
        }
        return known.rects
    }

    /// Returns whether an area has other fragments than it had in the latest call of
    /// ``selectionRects(from:to:in:scrolledBy:keeping:known:)`` with some known rectangles.
    package func hasOtherFragments(than known: KnownSelectionRects, in area: CGRect) -> Bool {
        let places = fragments(drawingIn: area).map(KnownSelectionRects.FragmentPlace.init)
        return places != known.question?.places
    }

    /// Returns the horizontal content offset in points of a card, or 0 without a card.
    func offset(of card: CardID?, in offsets: [CardID: CGFloat]) -> CGFloat {
        card.flatMap { offsets[$0] } ?? 0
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
