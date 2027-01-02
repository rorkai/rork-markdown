import UIKit

/// Finds words as UIKit does, and formulas, lines and paragraphs as the core does.
///
/// A double tap selects the word that it selects in other apps, and a long press and the arrow keys find
/// the same words. UIKit reads the source of a formula as text, though, so the core makes each formula
/// a word of its own.
///
/// `UITextInputStringTokenizer` knows only the text and not its layout. It takes each place where a line
/// could break for the end of a line, and a paragraph with its line feed (iOS 27.2 simulator,
/// 2027-01-02).
///
/// It also leaves the directions of the layout to its subclasses. Words follow them here in the order of
/// the text, as ``MarkdownSurfaceView/position(from:in:offset:)`` does.
///
/// UIKit asks for the word at the position closest to a finger (iOS 26.5 and 27.2 simulators,
/// 2026-12-30). At the edge of a card, that word can lie where the card hides it. The answer is then
/// the word of the closest character on the line that shows.
final class SurfaceTokenizer: UITextInputStringTokenizer {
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
        switch granularity {
        case .word:
            return shownWord(around: position, isForward: Self.isForward(direction))
        case .line, .paragraph:
            return text(around: position, granularity)
        default:
            return super.rangeEnclosingPosition(position, with: granularity, inDirection: direction)
        }
    }

    override func isPosition(
        _ position: UITextPosition,
        atBoundary granularity: UITextGranularity,
        inDirection direction: UITextDirection
    ) -> Bool {
        let isForward = Self.isForward(direction)
        let place = (position as? SurfaceTextPosition)?.position
        switch granularity {
        case .word:
            if let formula = formula(at: position, isForward: !isForward) {
                return place == formula.edge(isEnd: isForward)
            }
            return super.isPosition(
                position,
                atBoundary: .word,
                inDirection: Self.direction(isForward: isForward)
            )
        case .line, .paragraph:
            return text(around: position, granularity).map {
                place == $0.edge(isEnd: isForward)
            } ?? false
        default:
            return super.isPosition(position, atBoundary: granularity, inDirection: direction)
        }
    }

    override func isPosition(
        _ position: UITextPosition,
        withinTextUnit granularity: UITextGranularity,
        inDirection direction: UITextDirection
    ) -> Bool {
        let isForward = Self.isForward(direction)
        switch granularity {
        case .word:
            return formula(at: position, isForward: isForward) != nil
                || super.isPosition(
                    position,
                    withinTextUnit: .word,
                    inDirection: Self.direction(isForward: isForward)
                )
        case .line, .paragraph:
            return text(around: position, granularity) != nil
        default:
            return super.isPosition(position, withinTextUnit: granularity, inDirection: direction)
        }
    }

    override func position(
        from position: UITextPosition,
        toBoundary granularity: UITextGranularity,
        inDirection direction: UITextDirection
    ) -> UITextPosition? {
        let isForward = Self.isForward(direction)
        switch granularity {
        case .word:
            let boundary = super.position(
                from: position,
                toBoundary: .word,
                inDirection: Self.direction(isForward: isForward)
            )
            guard let place = (position as? SurfaceTextPosition)?.position else {
                return boundary
            }
            let edge = (boundary as? SurfaceTextPosition)?.position
            let passed = word(
                from: isForward ? place : edge,
                to: isForward ? edge : place,
                around: place,
                isForward: isForward
            )
            return (isForward ? passed?.end : passed?.start).map { SurfaceTextPosition($0) }
        case .line, .paragraph:
            let range = text(around: position, granularity)
            return isForward ? range?.end : range?.start
        default:
            return super.position(from: position, toBoundary: granularity, inDirection: direction)
        }
    }

    /// Returns the word around a position, or the closest one that shows when a card hides the word that
    /// a finger found.
    private func shownWord(around position: UITextPosition, isForward: Bool) -> UITextRange? {
        let found = word(around: position, isForward: isForward)
        guard let touch = (position as? SurfaceTextPosition)?.touch, let surface,
            let selected = found ?? (isForward ? nil : textFromWord(before: position)),
            let start = selected.startPosition.position, let end = selected.endPosition.position,
            let shown = surface.layout?.shownCharacter(
                at: touch,
                insteadOf: (start, end),
                scrolledBy: surface.cardOffsets,
                keeping: surface.selectedTexts
            )
        else {
            return found
        }
        return word(around: SurfaceTextPosition(shown.start), isForward: true)
            ?? SurfaceTextRange(start: shown.start, end: shown.end)
    }

    /// Returns the text from the start of the word before a position to the position.
    ///
    /// UIKit selects it for a long press at a position without a word around it, such as one between a
    /// bracket and a space (iOS 27.2 simulator, 2026-12-30).
    private func textFromWord(before position: UITextPosition) -> SurfaceTextRange? {
        let backward = Self.direction(isForward: false)
        guard
            let end = self.position(from: position, toBoundary: .word, inDirection: backward)
        else {
            return nil
        }
        let start = word(around: end, isForward: false)?.start ?? end
        return surface?.textRange(from: start, to: position) as? SurfaceTextRange
    }

    /// Returns the word around a position as UIKit finds it, or the formula there, also when a card hides
    /// it.
    private func word(around position: UITextPosition, isForward: Bool) -> SurfaceTextRange? {
        let found = super.rangeEnclosingPosition(
            position,
            with: .word,
            inDirection: Self.direction(isForward: isForward)
        )
        guard let found = found as? SurfaceTextRange,
            let place = (position as? SurfaceTextPosition)?.position
        else {
            return formula(at: position, isForward: isForward)
        }
        let word = word(
            from: found.startPosition.position,
            to: found.endPosition.position,
            around: place,
            isForward: isForward
        )
        guard let start = word?.start, let end = word?.end else {
            return found
        }
        return SurfaceTextRange(start: start, end: end)
    }

    /// Returns the formula that a position lies in, or that starts there in a direction.
    private func formula(at position: UITextPosition, isForward: Bool) -> SurfaceTextRange? {
        guard let place = (position as? SurfaceTextPosition)?.position,
            let word = word(from: place, to: place, around: place, isForward: isForward),
            let start = word.start, let end = word.end, start != end
        else {
            return nil
        }
        return SurfaceTextRange(start: start, end: end)
    }

    private func word(
        from start: DocumentTextPosition?,
        to end: DocumentTextPosition?,
        around place: DocumentTextPosition,
        isForward: Bool
    ) -> (start: DocumentTextPosition?, end: DocumentTextPosition?)? {
        surface?.layout?.word(
            from: start,
            to: end,
            around: place,
            isForward: isForward,
            keeping: surface?.selectedTexts
        )
    }

    /// Returns the line or the paragraph that a position lies in.
    ///
    /// A `UITextView` gives the same one for both directions, also at its edges (iOS 27.2 simulator,
    /// 2027-01-02).
    private func text(
        around position: UITextPosition,
        _ granularity: UITextGranularity
    ) -> SurfaceTextRange? {
        guard let surface, let caret = (position as? SurfaceTextPosition)?.caret,
            let range = surface.layout?.text(
                around: caret,
                isLine: granularity == .line,
                keeping: surface.selectedTexts
            )
        else {
            return nil
        }
        return SurfaceTextRange(start: range.start, end: range.end)
    }

    private static func isForward(_ direction: UITextDirection) -> Bool {
        direction == .storage(.forward) || direction == .layout(.right)
            || direction == .layout(.down)
    }

    private static func direction(isForward: Bool) -> UITextDirection {
        .storage(isForward ? .forward : .backward)
    }
}

extension SurfaceTextRange {
    fileprivate func edge(isEnd: Bool) -> DocumentTextPosition? {
        isEnd ? endPosition.position : startPosition.position
    }
}
