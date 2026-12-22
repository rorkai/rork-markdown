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
        return super.rangeEnclosingPosition(
            position,
            with: .word,
            inDirection: .storage(isForward ? .forward : .backward)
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
        if let boundary, let formula = formula(at: boundary, isForward: !isForward) {
            return SurfaceTextPosition(isForward ? formula.start : formula.end)
        }
        return boundary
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
