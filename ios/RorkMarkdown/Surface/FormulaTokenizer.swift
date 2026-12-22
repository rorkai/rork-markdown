import UIKit

/// Finds words, sentences and paragraphs as UIKit does, but takes a formula as one word.
///
/// UIKit reads the text of a formula as TeX. A double tap near the start of a formula would then
/// select the word before it, because no word starts at the U+2066 there.
///
/// `UITextInputStringTokenizer` leaves the directions of the layout to its subclasses. Words follow
/// them here in the order of the text, as ``MarkdownSurfaceView/position(from:in:offset:)`` does.
final class FormulaTokenizer: UITextInputStringTokenizer {
    private weak var surface: MarkdownSurfaceView?

    init(surface: MarkdownSurfaceView) {
        self.surface = surface
        super.init(textInput: surface)
    }

    override func rangeEnclosingPosition(
        _ position: UITextPosition,
        with granularity: UITextGranularity,
        inDirection direction: UITextDirection
    ) -> UITextRange? {
        guard granularity == .word else {
            return super.rangeEnclosingPosition(position, with: granularity, inDirection: direction)
        }
        let isForward = Self.isForward(direction)
        if let formula = formula(at: position, isForward: isForward) {
            return SurfaceTextRange(start: formula.start, end: formula.end)
        }
        let word = super.rangeEnclosingPosition(
            position,
            with: .word,
            inDirection: .storage(isForward ? .forward : .backward)
        )
        guard let word = word as? SurfaceTextRange, let start = word.startPosition.position,
            let end = word.endPosition.position
        else {
            return word
        }
        let edges = formulaEdges(around: position, isForward: isForward)
        return SurfaceTextRange(
            start: nearer(edges.before, than: start, isForward: false),
            end: nearer(edges.after, than: end, isForward: true)
        )
    }

    override func isPosition(
        _ position: UITextPosition,
        atBoundary granularity: UITextGranularity,
        inDirection direction: UITextDirection
    ) -> Bool {
        guard granularity == .word else {
            return super.isPosition(position, atBoundary: granularity, inDirection: direction)
        }
        let isForward = Self.isForward(direction)
        if let place = (position as? SurfaceTextPosition)?.position,
            let formula = formula(at: position, isForward: !isForward)
        {
            return place == (isForward ? formula.end : formula.start)
        }
        return super.isPosition(
            position,
            atBoundary: .word,
            inDirection: .storage(isForward ? .forward : .backward)
        )
    }

    override func isPosition(
        _ position: UITextPosition,
        withinTextUnit granularity: UITextGranularity,
        inDirection direction: UITextDirection
    ) -> Bool {
        guard granularity == .word else {
            return super.isPosition(position, withinTextUnit: granularity, inDirection: direction)
        }
        let isForward = Self.isForward(direction)
        return formula(at: position, isForward: isForward) != nil
            || super.isPosition(
                position,
                withinTextUnit: .word,
                inDirection: .storage(isForward ? .forward : .backward)
            )
    }

    override func position(
        from position: UITextPosition,
        toBoundary granularity: UITextGranularity,
        inDirection direction: UITextDirection
    ) -> UITextPosition? {
        guard granularity == .word else {
            return super.position(from: position, toBoundary: granularity, inDirection: direction)
        }
        let isForward = Self.isForward(direction)
        if let formula = formula(at: position, isForward: isForward) {
            return SurfaceTextPosition(isForward ? formula.end : formula.start)
        }
        let boundary = super.position(
            from: position,
            toBoundary: .word,
            inDirection: .storage(isForward ? .forward : .backward)
        )
        let edges = formulaEdges(around: position, isForward: isForward)
        let edge = isForward ? edges.after : edges.before
        guard let boundary, let target = (boundary as? SurfaceTextPosition)?.position else {
            return edge.map { SurfaceTextPosition($0) } ?? boundary
        }
        if let edge {
            return SurfaceTextPosition(nearer(edge, than: target, isForward: isForward))
        }
        guard let formula = formula(at: boundary, isForward: !isForward) else {
            return boundary
        }
        return SurfaceTextPosition(isForward ? formula.start : formula.end)
    }

    /// Returns the edge of a formula if a move in a direction reaches it before a position, and
    /// otherwise the position.
    ///
    /// UIKit finds one word in a formula and the punctuation around it, as in `($+$)`.
    private func nearer(
        _ edge: ReplyTextPosition?,
        than position: ReplyTextPosition,
        isForward: Bool
    ) -> ReplyTextPosition {
        guard let edge, let order = surface?.reply?.compare(edge, position) else {
            return position
        }
        return order == (isForward ? .orderedAscending : .orderedDescending) ? edge : position
    }

    /// Returns the ends of the formulas around the text that a position lies in.
    private func formulaEdges(
        around position: UITextPosition,
        isForward: Bool
    ) -> (before: ReplyTextPosition?, after: ReplyTextPosition?) {
        guard let position = (position as? SurfaceTextPosition)?.position,
            let reply = surface?.reply
        else {
            return (nil, nil)
        }
        return reply.formulaEdges(around: position, isForward: isForward)
    }

    /// Returns the formula that a position lies in, or that starts or ends there in a direction.
    private func formula(
        at position: UITextPosition,
        isForward: Bool
    ) -> (start: ReplyTextPosition, end: ReplyTextPosition)? {
        guard let position = (position as? SurfaceTextPosition)?.position else {
            return nil
        }
        return surface?.reply?.formula(at: position, isForward: isForward)
    }

    private static func isForward(_ direction: UITextDirection) -> Bool {
        direction == .storage(.forward) || direction == .layout(.right)
            || direction == .layout(.down)
    }
}
