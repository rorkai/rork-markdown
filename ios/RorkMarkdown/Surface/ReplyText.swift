package import UIKit

/// A place between two characters in the text of a reply's laid-out units.
///
/// The text of the reply puts one line break between two units. The position after the last
/// character of a unit and the position before the first character of the next unit are then one
/// step apart. Units that are not laid out have no text.
package struct ReplyTextPosition: Hashable, Sendable {
    /// The unit that holds the position.
    package var unit: ReplyUnitID

    /// The UTF-16 offset in the unit's ``UnitLayout/text``.
    package var offset: Int

    /// Creates a position.
    ///
    /// - Parameters:
    ///   - unit: The unit that holds the position.
    ///   - offset: The UTF-16 offset in the unit's text.
    package init(unit: ReplyUnitID, offset: Int) {
        self.unit = unit
        self.offset = offset
    }
}

/// The text of a unit in one of its layouts, which tells whether a later layout changed the text
/// before a position.
package struct ReplyUnitText: Sendable {
    /// The serial number of the layout, which no other layout of the reply has.
    fileprivate let serial: UInt64

    /// The text as the reader saw it in the layout.
    fileprivate let text: String

    /// The length of ``text`` in UTF-16 code units.
    fileprivate let length: Int
}

/// A rectangle that a selection covers in a reply.
package struct ReplySelectionRect: Equatable, Sendable {
    /// The rectangle in points from the top-left corner of the reply.
    package var rect: CGRect

    /// Whether the paragraph of the rectangle runs right to left.
    package var isRightToLeft: Bool
}

extension ReplyLayout {
    /// The position before the first character of the laid-out units.
    package var textStart: ReplyTextPosition? {
        firstUnit.map { ReplyTextPosition(unit: $0.id, offset: 0) }
    }

    /// The position after the last character of the laid-out units.
    package var textEnd: ReplyTextPosition? {
        lastUnit.map { ReplyTextPosition(unit: $0.id, offset: $0.layout.textLength) }
    }

    /// Returns the unit of a position and the position's offset in the unit's current text.
    ///
    /// - Parameter position: A position.
    /// - Returns: The unit and an offset no larger than the length of its text, or `nil` once the
    ///   reply removed or replaced the unit's block.
    package func resolve(_ position: ReplyTextPosition) -> (unit: PlacedUnit, offset: Int)? {
        guard let unit = unit(position.unit) else {
            return nil
        }
        return (unit, min(max(0, position.offset), unit.layout.textLength))
    }

    /// Returns the text of the unit that holds a position.
    ///
    /// - Parameter position: A position.
    /// - Returns: The text, or `nil` once the reply removed or replaced the unit's block.
    package func unitText(at position: ReplyTextPosition) -> ReplyUnitText? {
        unit(position.unit).map {
            ReplyUnitText(serial: $0.serial, text: $0.layout.text, length: $0.layout.textLength)
        }
    }

    /// Returns whether the text before a position is the same as in an earlier text of its unit.
    ///
    /// New text in a stream usually lands after a position. Inline syntax that resolves can still
    /// change the text before it. For example, an autolink drops its angle brackets once its
    /// closing bracket arrives.
    ///
    /// - Parameters:
    ///   - position: A position.
    ///   - earlier: The text of the position's unit in an earlier layout.
    /// - Returns: `false` if the text before the position changed, or if the reply removed or
    ///   replaced the unit's block.
    package func hasSameText(
        before position: ReplyTextPosition,
        as earlier: ReplyUnitText
    ) -> Bool {
        guard let unit = unit(position.unit) else {
            return false
        }
        if unit.serial == earlier.serial {
            return true
        }
        let offset = position.offset
        guard offset >= 0, offset <= earlier.length, offset <= unit.layout.textLength else {
            return false
        }
        return unit.layout.text.utf16.prefix(offset)
            .elementsEqual(earlier.text.utf16.prefix(offset))
    }

    /// Returns the order of two positions in the text.
    ///
    /// - Returns: The order, or `nil` once the reply removed or replaced the block of either
    ///   position.
    package func compare(
        _ first: ReplyTextPosition,
        _ second: ReplyTextPosition
    ) -> ComparisonResult? {
        guard let order = compare(first.unit, second.unit) else {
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
    ///     break between two units counts as one.
    /// - Returns: The position, or `nil` if it lies outside the text or the reply removed or
    ///   replaced the block of `position`.
    package func position(
        _ position: ReplyTextPosition,
        movedBy distance: Int
    ) -> ReplyTextPosition? {
        guard let start = resolve(position) else {
            return nil
        }
        var unit = start.unit
        var offset = start.offset
        var remaining = distance
        while true {
            let target = offset + remaining
            if target >= 0, target <= unit.layout.textLength {
                return ReplyTextPosition(unit: unit.id, offset: target)
            }
            if remaining > 0 {
                guard let next = self.unit(after: unit.id) else {
                    return nil
                }
                remaining -= unit.layout.textLength - offset + 1
                unit = next
                offset = 0
            } else {
                guard let previous = self.unit(before: unit.id) else {
                    return nil
                }
                remaining += offset + 1
                unit = previous
                offset = previous.layout.textLength
            }
        }
    }

    /// Returns the position a number of characters away from another.
    ///
    /// A character is a grapheme cluster, as in
    /// ``UnitLayout/characterRange(containing:)``.
    ///
    /// - Parameters:
    ///   - position: The position to start from.
    ///   - count: The number of characters to move, which is negative to move back. The line
    ///     break between two units counts as one.
    /// - Returns: The position, or `nil` if it lies outside the text or the reply removed or
    ///   replaced the block of `position`.
    package func position(
        _ position: ReplyTextPosition,
        movedByCharacters count: Int
    ) -> ReplyTextPosition? {
        guard let start = resolve(position) else {
            return nil
        }
        var unit = start.unit
        var offset = start.offset
        for _ in 0..<count.magnitude {
            if count > 0 {
                if offset < unit.layout.textLength {
                    offset = unit.layout.characterRange(containing: offset).upperBound
                } else {
                    guard let next = self.unit(after: unit.id) else {
                        return nil
                    }
                    unit = next
                    offset = 0
                }
            } else if offset > 0 {
                offset = unit.layout.characterRange(containing: offset - 1).lowerBound
            } else {
                guard let previous = self.unit(before: unit.id) else {
                    return nil
                }
                unit = previous
                offset = previous.layout.textLength
            }
        }
        return ReplyTextPosition(unit: unit.id, offset: offset)
    }

    /// Returns the position a number of lines above or below another, nearest to the horizontal
    /// place of its caret.
    ///
    /// The move counts the laid-out lines from the caret's line and lands on the last one, as
    /// ``UnitLayout/offset(closestTo:onLine:)`` finds the caret on it. A line that holds only part
    /// of a character has no caret of its own, so a move down onto it lands after the character and
    /// a move up lands before it. A caret on a card keeps its place past the edge of the card, so a
    /// move from a part of a line that the card hides keeps its column.
    ///
    /// - Parameters:
    ///   - position: The position to start from.
    ///   - lines: The number of lines to move, which is negative to move up.
    ///   - offsets: How far in points each card is scrolled to the right, or to the left when the
    ///     distance is negative, by its id.
    /// - Returns: The position, or `nil` if no line lies that far away or the reply removed or
    ///   replaced the block of `position`.
    package func position(
        _ position: ReplyTextPosition,
        movedByLines lines: Int,
        scrolledBy offsets: [CardID: CGFloat] = [:]
    ) -> ReplyTextPosition? {
        guard let start = resolve(position) else {
            return nil
        }
        guard lines != 0 else {
            return position
        }
        let caret = start.unit.layout.caretRect(at: start.offset)
        var unit = start.unit
        var line = start.unit.layout.line(ofCaretAt: start.offset) ?? -1
        let place = caret.midX - offset(ofLine: line, in: unit, scrolledBy: offsets)
        for _ in 0..<lines.magnitude {
            let next = self.line(besideLine: line, of: unit, below: lines > 0) {
                place + offset(of: $0.card, in: offsets)
            }
            guard let next else {
                return nil
            }
            (unit, line) = next
        }
        guard unit.layout.lines.indices.contains(line) else {
            return nil
        }
        let x = place + offset(ofLine: line, in: unit, scrolledBy: offsets)
        let layout = unit.layout
        var found = layout.offset(closestTo: x, onLine: line)
        if lines < 0, found > 0,
            layout.caretRect(at: found).minY >= layout.heights(ofLine: line).upperBound
        {
            found = layout.characterRange(containing: found - 1).lowerBound
        }
        return ReplyTextPosition(unit: unit.id, offset: found)
    }

    /// Returns the unit and the index of the laid-out line above or below a line of a unit.
    ///
    /// The result is `nil` if no line is there. The closure gives the horizontal place of the caret
    /// in a unit. Markers beside a card are not a line of their own.
    private func line(
        besideLine line: Int,
        of unit: PlacedUnit,
        below: Bool,
        x: (PlacedUnit) -> CGFloat
    ) -> (unit: PlacedUnit, line: Int)? {
        if let target = unit.layout.line(besideLine: line, below: below) {
            return (unit, target)
        }
        var neighbor = below ? self.unit(after: unit.id) : self.unit(before: unit.id)
        while let candidate = neighbor {
            if !candidate.isMarker,
                let line = candidate.layout.line(enteredFromAbove: below, at: x(candidate))
            {
                return (candidate, line)
            }
            neighbor = below ? self.unit(after: candidate.id) : self.unit(before: candidate.id)
        }
        return nil
    }

    /// Returns the number of UTF-16 code units from one position to another, with the line break
    /// between two units counted as one.
    ///
    /// - Returns: The distance, which is negative if `end` comes before `start`, or 0 once the
    ///   reply removed or replaced the block of either position.
    package func distance(from start: ReplyTextPosition, to end: ReplyTextPosition) -> Int {
        guard let order = compare(start, end), order != .orderedSame else {
            return 0
        }
        guard order == .orderedAscending else {
            return -distance(from: end, to: start)
        }
        var total = 0
        forEachUnit(from: start, to: end) { unit, range, isLast in
            total += range.count + (isLast ? 0 : 1)
            return true
        }
        return total
    }

    /// Returns the text between two positions, with a line break between two units.
    ///
    /// - Returns: The text, which is empty if `end` does not come after `start`.
    package func text(from start: ReplyTextPosition, to end: ReplyTextPosition) -> String {
        var parts: [String] = []
        forEachUnit(from: start, to: end) { unit, range, _ in
            parts.append((unit.layout.text as NSString).substring(with: NSRange(range)))
            return true
        }
        return parts.joined(separator: "\n")
    }

    /// Returns whether ``copiedText(from:to:)`` finds text between two positions, which a selection
    /// of thematic breaks alone does not hold.
    ///
    /// The search stops at the first text it finds, so the text after it adds no cost.
    package func hasTextToCopy(from start: ReplyTextPosition, to end: ReplyTextPosition) -> Bool {
        var hasText = false
        forEachUnit(from: start, to: end) { unit, range, _ in
            hasText = unit.layout.hasTextBesideThematicBreaks(in: range)
            return !hasText
        }
        return hasText
    }

    /// Returns the text between two positions in the form that a reader copies.
    ///
    /// Units of one block are joined by a line break and blocks by an empty line. Markers beside a
    /// card share a line with the start of the code, as in the text of any other item. A line break
    /// inside a paragraph becomes a line feed, and zero-width spaces are left out. A formula gives
    /// its TeX with the delimiters of the source. A unit that the range only touches at its edge
    /// adds nothing, and neither does a thematic break.
    ///
    /// The cells of a table row are joined by tabs. In a table outside lists and quotes, a line break
    /// inside a cell becomes a space when the range holds more than that cell, because a spreadsheet
    /// starts a new row at each line break.
    ///
    /// - Returns: The text, which is empty if `end` does not come after `start`.
    package func copiedText(from start: ReplyTextPosition, to end: ReplyTextPosition) -> String {
        var parts: [(unit: PlacedUnit, range: Range<Int>, text: String)] = []
        forEachUnit(from: start, to: end) { unit, range, _ in
            if let text = unit.layout.copiedText(in: range) {
                parts.append((unit, range, text))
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
                let above = parts[index - 1].unit
                if !above.id.isInSameBlock(as: part.unit.id) {
                    text += "\n\n"
                } else if !above.isMarker
                    || !ReplyBlocks.isPart(part.unit.id.block, rightAfter: above.id.block)
                {
                    text += "\n"
                }
            }
            if let row = part.unit.layout as? TableRowLayout,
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
        guard text.unicodeScalars.contains(where: { $0 == "\u{200B}" || $0 == "\u{2028}" }) else {
            return text
        }
        return String(
            String.UnicodeScalarView(
                text.unicodeScalars.lazy.filter { $0 != "\u{200B}" }.map {
                    $0 == "\u{2028}" ? "\n" : $0
                }
            )
        )
    }

    /// Returns the HTML of the text between two positions, as ``HTMLExcerpt`` describes.
    ///
    /// - Returns: `nil` if `end` does not come after `start`, when the text has no formatting, and
    ///   while a new style or image renderer waits for the layout.
    package func copiedHTML(from start: ReplyTextPosition, to end: ReplyTextPosition) -> String? {
        var blocks: [HTMLExcerpt] = []
        var last: ReplyUnitID?
        var isComplete = true
        forEachUnit(from: start, to: end) { unit, range, _ in
            guard !range.isEmpty else {
                return true
            }
            guard let excerpt = htmlExcerpt(range, of: unit) else {
                isComplete = false
                return false
            }
            if let last, last.isInSameBlock(as: unit.id) {
                blocks[blocks.count - 1].append(excerpt)
            } else {
                blocks.append(HTMLExcerpt(excerpt))
            }
            last = unit.id
            return true
        }
        return isComplete ? HTMLExcerpt.html(of: blocks) : nil
    }

    /// Finds the records behind a range of a unit's text, or returns `nil` when a new style or image
    /// renderer waits for the layout and gives another text.
    private func htmlExcerpt(_ selection: Range<Int>, of unit: PlacedUnit) -> HTMLExcerpt.Unit? {
        guard let (shown, style) = shownUnit(unit.id) else {
            return nil
        }
        let row = unit.layout as? TableRowLayout
        let isRow = row != nil
        let blocks = isRow ? TableRow.cellBlocks(of: shown) : [shown.block]
        let texts = zip(blocks, row?.cellLayouts ?? [unit.layout]).map { block, layout in
            BlockText(
                block: block,
                source: shown.source,
                style: style,
                width: width,
                children: isRow ? nil : shown.children,
                cuts: shown.cuts,
                fonts: layout is CoreBlockLayout ? .shared : nil,
                imageRenderer: imageRenderer,
                locatesRecords: true
            )
        }
        var text = ""
        var length = 0
        var ranges: [Range<Int>?] = isRow ? [nil, nil] : []
        for (index, part) in texts.enumerated() {
            if index > 0 {
                text += "\t"
                length += 1
            }
            let shown =
                texts.count > 1
                ? TableRowLayout.shownText(of: part.string.string) : part.string.string
            let start = length
            text += shown
            length += shown.utf16.count
            ranges += part.recordRanges.dropFirst(isRow ? 1 : 0).map { range in
                range.map { (start + $0.lowerBound)..<(start + $0.upperBound) }?
                    .clamped(to: start..<length)
            }
        }
        guard text.utf16.elementsEqual(unit.layout.text.utf16) else {
            return nil
        }
        if isRow {
            ranges.replaceSubrange(0..<2, with: [0..<length, 0..<length])
        }
        let outer = [Range<Int>?](repeating: 0..<length, count: shown.cardContainers.count)
        return HTMLExcerpt.Unit(
            containers: shown.containers,
            records: shown.cardContainers + shown.block.records,
            ranges: outer + ranges,
            firstRecord: shown.firstRecord,
            layout: unit.layout,
            selection: selection
        )
    }

    /// Returns the position nearest to a point.
    ///
    /// - Parameters:
    ///   - point: A point in points from the top-left corner of the reply.
    ///   - offsets: How far in points each card is scrolled to the right, or to the left when the
    ///     distance is negative, by its id. A missing block has an offset of 0.
    /// - Returns: The position in the laid-out unit nearest to the point, or `nil` if no unit is
    ///   laid out.
    package func closestPosition(
        to point: CGPoint,
        scrolledBy offsets: [CardID: CGFloat] = [:]
    ) -> ReplyTextPosition? {
        guard let unit = unit(nearestTo: point) else {
            return nil
        }
        let local = local(point, in: unit, scrolledBy: offsets)
        return ReplyTextPosition(unit: unit.id, offset: unit.layout.offset(closestTo: local))
    }

    /// Returns the character under a point.
    ///
    /// The unit nearest to the point finds the character, as ``UnitLayout/characterRange(at:)``
    /// describes for its layout.
    ///
    /// - Parameters:
    ///   - point: A point in points from the top-left corner of the reply.
    ///   - offsets: How far in points each card is scrolled to the right, or to the left when the
    ///     distance is negative, by its id.
    /// - Returns: The start and the end of the character, or `nil` if the nearest unit has no
    ///   text or no unit is laid out.
    package func character(
        at point: CGPoint,
        scrolledBy offsets: [CardID: CGFloat] = [:]
    ) -> (start: ReplyTextPosition, end: ReplyTextPosition)? {
        guard let unit = unit(nearestTo: point) else {
            return nil
        }
        let local = local(point, in: unit, scrolledBy: offsets)
        guard let range = unit.layout.characterRange(at: local) else {
            return nil
        }
        return (
            ReplyTextPosition(unit: unit.id, offset: range.lowerBound),
            ReplyTextPosition(unit: unit.id, offset: range.upperBound)
        )
    }

    /// Returns the formula that a position lies in, or that starts or ends there.
    ///
    /// - Parameters:
    ///   - position: A position.
    ///   - isForward: Whether a formula that starts at the position counts, and not one that ends
    ///     there.
    /// - Returns: The start and the end of the formula, or `nil` without one and once the reply
    ///   removed or replaced the unit's block.
    package func formula(
        at position: ReplyTextPosition,
        isForward: Bool
    ) -> (start: ReplyTextPosition, end: ReplyTextPosition)? {
        guard let (unit, offset) = resolve(position) else {
            return nil
        }
        let start = isForward ? offset : offset - 1
        guard let range = unit.layout.formulas(in: start..<(start + 1)).first?.range else {
            return nil
        }
        return (
            ReplyTextPosition(unit: unit.id, offset: range.lowerBound),
            ReplyTextPosition(unit: unit.id, offset: range.upperBound)
        )
    }

    /// Returns the edge of the first formula that a move through the text comes to.
    ///
    /// - Parameters:
    ///   - position: The position that the move starts from, outside the formulas.
    ///   - limit: The position where the move ends, or `nil` for a move to the end of the reply or
    ///     back to its start.
    ///   - isForward: Whether the move goes forward.
    /// - Returns: The start of a formula in a move forward and the end of one in a move backward,
    ///   which can be `position` itself, or `nil` if the move passes no formula.
    package func formulaEdge(
        from position: ReplyTextPosition,
        to limit: ReplyTextPosition?,
        isForward: Bool
    ) -> ReplyTextPosition? {
        guard var (unit, offset) = resolve(position) else {
            return nil
        }
        while true {
            let formulas = unit.layout.formulas
            let next = formulas.partitioningIndex {
                isForward ? $0.range.lowerBound >= offset : $0.range.upperBound > offset
            }
            if isForward ? next < formulas.count : next > 0 {
                let edge = ReplyTextPosition(
                    unit: unit.id,
                    offset: isForward
                        ? formulas[next].range.lowerBound : formulas[next - 1].range.upperBound
                )
                let past: ComparisonResult = isForward ? .orderedDescending : .orderedAscending
                return limit.map { compare(edge, $0) == past } == true ? nil : edge
            }
            guard unit.id != limit?.unit,
                let neighbor = isForward ? self.unit(after: unit.id) : self.unit(before: unit.id)
            else {
                return nil
            }
            unit = neighbor
            offset = isForward ? 0 : unit.layout.textLength
        }
    }

    /// Returns a range whose ends lie between characters.
    ///
    /// A start inside a character moves to the character's start, and an end inside one moves
    /// to its end. An empty range stays empty at the start of its character.
    ///
    /// - Returns: The range, or `nil` once the reply removed or replaced the block of either
    ///   position.
    package func characterAlignedRange(
        from start: ReplyTextPosition,
        to end: ReplyTextPosition
    ) -> (start: ReplyTextPosition, end: ReplyTextPosition)? {
        guard let first = resolve(start), let last = resolve(end) else {
            return nil
        }
        var startOffset = first.offset
        if startOffset < first.unit.layout.textLength {
            startOffset = first.unit.layout.characterRange(containing: startOffset).lowerBound
        }
        let alignedStart = ReplyTextPosition(unit: first.unit.id, offset: startOffset)
        guard first.unit.id != last.unit.id || first.offset != last.offset else {
            return (alignedStart, alignedStart)
        }
        var endOffset = last.offset
        if endOffset > 0 {
            endOffset = last.unit.layout.characterRange(containing: endOffset - 1).upperBound
        }
        return (alignedStart, ReplyTextPosition(unit: last.unit.id, offset: endOffset))
    }

    /// Returns the caret at a position.
    ///
    /// A caret on a card stays inside the card, at its edge when the content is scrolled past it.
    ///
    /// - Parameters:
    ///   - position: The position of the caret.
    ///   - offsets: How far in points each card is scrolled to the right, or to the left when the
    ///     distance is negative, by its id.
    /// - Returns: A rectangle in points from the top-left corner of the reply, or `nil` once the
    ///   reply removed or replaced the block of `position`.
    package func caretRect(
        at position: ReplyTextPosition,
        scrolledBy offsets: [CardID: CGFloat] = [:]
    ) -> CGRect? {
        guard let resolved = resolve(position) else {
            return nil
        }
        let unit = resolved.unit
        let formulaCard =
            unit.layout.formulaCards.isEmpty
            ? nil
            : unit.layout.line(ofCaretAt: resolved.offset)
                .flatMap(unit.layout.formulaCard(onLine:))
        return visibleRect(
            unit.layout.caretRect(at: resolved.offset).offsetBy(dx: 0, dy: unit.top),
            on: card(of: unit, formulaCard: formulaCard),
            scrolledBy: offsets
        )
    }

    /// Returns whether the paragraph that holds a position runs right to left.
    package func isRightToLeft(at position: ReplyTextPosition) -> Bool {
        guard let resolved = resolve(position) else {
            return false
        }
        return resolved.unit.layout.isRightToLeft(at: resolved.offset)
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
        from start: ReplyTextPosition,
        to end: ReplyTextPosition,
        scrolledBy offsets: [CardID: CGFloat] = [:]
    ) -> [ReplySelectionRect] {
        var rects: [ReplySelectionRect] = []
        forEachUnit(from: start, to: end) { unit, range, _ in
            append(unit.layout.selectionRects(in: range), of: unit, scrolledBy: offsets, to: &rects)
            return true
        }
        return rects
    }

    /// Returns the rectangles that a selection from one position to another covers on the lines
    /// whose ``UnitLayout/heights(ofLine:)`` overlap an area of the reply, with the selection's
    /// ends.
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
    ///   - area: The part of the reply in points from its top-left corner.
    ///   - offsets: How far in points each card is scrolled to the right, or to the left when the
    ///     distance is negative, by its id.
    /// - Returns: The rectangles in the order of the text, or an empty array when `end` does not
    ///   come after `start` or the reply no longer holds them.
    package func selectionRects(
        from start: ReplyTextPosition,
        to end: ReplyTextPosition,
        in area: CGRect,
        scrolledBy offsets: [CardID: CGFloat] = [:]
    ) -> [ReplySelectionRect] {
        guard compare(start, end) == .orderedAscending, let first = resolve(start),
            let last = resolve(end)
        else {
            return []
        }
        var rects: [ReplySelectionRect] = []
        var holdsStart = false
        var holdsEnd = false
        for unit in units(drawingIn: area) {
            if compare(unit.id, first.unit.id) == .orderedAscending {
                continue
            }
            if compare(unit.id, last.unit.id) == .orderedDescending {
                break
            }
            let lower = unit.id == first.unit.id ? first.offset : 0
            let upper = unit.id == last.unit.id ? max(lower, last.offset) : unit.layout.textLength
            let band = (area.minY - unit.top)..<(area.maxY - unit.top)
            let parts = unit.layout.selectionRects(in: lower..<upper, onLinesIn: band)
            if !parts.isEmpty {
                if unit.id == first.unit.id {
                    holdsStart = unit.layout.holdsCharacter(at: lower, onLinesIn: band)
                }
                if unit.id == last.unit.id {
                    holdsEnd = unit.layout.holdsCharacter(at: upper - 1, onLinesIn: band)
                }
            }
            append(parts, of: unit, scrolledBy: offsets, to: &rects)
        }
        if !holdsStart, let caret = caretRect(at: start, scrolledBy: offsets) {
            rects.insert(endRect(at: caret, isRightToLeft: isRightToLeft(at: start)), at: 0)
        }
        if !holdsEnd, let caret = caretRect(at: end, scrolledBy: offsets) {
            rects.append(endRect(at: caret, isRightToLeft: isRightToLeft(at: end)))
        }
        return rects
    }

    /// Returns a selection rectangle of no width at a caret, which marks an end of a selection
    /// without a highlight.
    private func endRect(at caret: CGRect, isRightToLeft: Bool) -> ReplySelectionRect {
        ReplySelectionRect(
            rect: CGRect(x: caret.minX, y: caret.minY, width: 0, height: caret.height),
            isRightToLeft: isRightToLeft
        )
    }

    /// Appends selection rectangles in a unit's coordinates to rectangles in the reply's.
    private func append(
        _ parts: [UnitSelectionRect],
        of unit: PlacedUnit,
        scrolledBy offsets: [CardID: CGFloat],
        to rects: inout [ReplySelectionRect]
    ) {
        for part in parts {
            rects.append(
                ReplySelectionRect(
                    rect: visibleRect(
                        part.rect.offsetBy(dx: 0, dy: unit.top),
                        on: card(of: unit, formulaCard: part.formulaCard),
                        scrolledBy: offsets
                    ),
                    isRightToLeft: part.isRightToLeft
                )
            )
        }
    }

    /// Returns the horizontal content offset in points of a card, or 0 without a card.
    func offset(of card: CardID?, in offsets: [CardID: CGFloat]) -> CGFloat {
        card.flatMap { offsets[$0] } ?? 0
    }

    /// Returns the horizontal content offset in points of the card that a line of a unit lies on,
    /// or 0 for a line without one.
    private func offset(
        ofLine line: Int,
        in unit: PlacedUnit,
        scrolledBy offsets: [CardID: CGFloat]
    ) -> CGFloat {
        let formulaCard = unit.layout.formulaCard(onLine: line)
        return offset(of: card(of: unit, formulaCard: formulaCard)?.id, in: offsets)
    }

    /// Returns a point of the reply in a unit's coordinates, moved by the scroll offset of the card
    /// that it falls on.
    private func local(
        _ point: CGPoint,
        in unit: PlacedUnit,
        scrolledBy offsets: [CardID: CGFloat]
    ) -> CGPoint {
        let y = point.y - unit.top
        let card = card(of: unit, formulaCard: unit.layout.formulaCard(at: y))
        return CGPoint(x: point.x + offset(of: card?.id, in: offsets), y: y)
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

    /// Calls a closure for each laid-out unit from the unit of one position to the unit of
    /// another, with the UTF-16 range of the unit's text between the positions.
    ///
    /// The closure returns whether to go on to the next unit. It does not run if `end` does not
    /// come after `start`.
    private func forEachUnit(
        from start: ReplyTextPosition,
        to end: ReplyTextPosition,
        _ body: (_ unit: PlacedUnit, _ range: Range<Int>, _ isLast: Bool) -> Bool
    ) {
        guard compare(start, end) == .orderedAscending, let first = resolve(start),
            let last = resolve(end)
        else {
            return
        }
        var unit = first.unit
        var lower = first.offset
        while unit.id != last.unit.id {
            guard body(unit, lower..<unit.layout.textLength, false),
                let next = self.unit(after: unit.id)
            else {
                return
            }
            unit = next
            lower = 0
        }
        _ = body(unit, lower..<max(lower, last.offset), true)
    }

    /// Returns the laid-out unit nearest to the height of a point in the reply.
    ///
    /// A unit reaches as far as its box and its ink. Of two units that both reach the height, the
    /// one that ``PlacedUnit/upperUnitHolds(_:upper:lower:)`` gives it to wins. Markers beside a
    /// card win over the code only outside the card.
    private func unit(nearestTo point: CGPoint) -> PlacedUnit? {
        let y = point.y
        var reach: CGFloat = 64
        while true {
            var nearest: PlacedUnit?
            for unit in units(drawingIn: CGRect(x: 0, y: y - reach, width: 0, height: 2 * reach))
            where !isOnCard(beside: unit, at: point.x) {
                guard let best = nearest else {
                    nearest = unit
                    continue
                }
                let distance = Self.distance(from: y, to: unit)
                let bestDistance = Self.distance(from: y, to: best)
                if distance < bestDistance
                    || (distance == 0 && bestDistance == 0 && !best.isMarker
                        && !PlacedUnit.upperUnitHolds(y, upper: best, lower: unit))
                {
                    nearest = unit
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

    private static func distance(from y: CGFloat, to unit: PlacedUnit) -> CGFloat {
        let extent = unit.verticalExtent
        return max(0, extent.lowerBound - y, y - extent.upperBound)
    }
}
