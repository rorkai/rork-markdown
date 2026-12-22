import UIKit

/// Finds words, sentences and paragraphs as UIKit does, but takes a formula as one word.
///
/// UIKit reads the text of a formula as TeX. A double tap near the start of a formula would then
/// select the word before it, because no word starts at the U+2066 there.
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
        if granularity == .word,
            let formula = formula(at: position, isForward: Self.isForward(direction))
        {
            return SurfaceTextRange(start: formula.start, end: formula.end)
        }
        return super.rangeEnclosingPosition(position, with: granularity, inDirection: direction)
    }

    override func isPosition(
        _ position: UITextPosition,
        atBoundary granularity: UITextGranularity,
        inDirection direction: UITextDirection
    ) -> Bool {
        let isForward = Self.isForward(direction)
        if granularity == .word, let place = (position as? SurfaceTextPosition)?.position,
            let formula = formula(at: position, isForward: !isForward)
        {
            return place == (isForward ? formula.end : formula.start)
        }
        return super.isPosition(position, atBoundary: granularity, inDirection: direction)
    }

    override func isPosition(
        _ position: UITextPosition,
        withinTextUnit granularity: UITextGranularity,
        inDirection direction: UITextDirection
    ) -> Bool {
        if granularity == .word,
            formula(at: position, isForward: Self.isForward(direction)) != nil
        {
            return true
        }
        return super.isPosition(position, withinTextUnit: granularity, inDirection: direction)
    }

    override func position(
        from position: UITextPosition,
        toBoundary granularity: UITextGranularity,
        inDirection direction: UITextDirection
    ) -> UITextPosition? {
        let isForward = Self.isForward(direction)
        if granularity == .word, let formula = formula(at: position, isForward: isForward) {
            return SurfaceTextPosition(isForward ? formula.end : formula.start)
        }
        let boundary = super.position(
            from: position,
            toBoundary: granularity,
            inDirection: direction
        )
        if granularity == .word, let boundary,
            let formula = formula(at: boundary, isForward: !isForward)
        {
            return SurfaceTextPosition(isForward ? formula.end : formula.start)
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
