import UIKit

/// A place in the text of a ``MarkdownScrollView``.
final class CollectionTextPosition: UITextPosition {
    let position: CoreCollectionLayout.Position

    init(_ position: CoreCollectionLayout.Position) {
        self.position = position
    }
}

/// A range of the text of a ``MarkdownScrollView``.
final class CollectionTextRange: UITextRange {
    let startPosition: CollectionTextPosition
    let endPosition: CollectionTextPosition

    init(_ start: CoreCollectionLayout.Position, _ end: CoreCollectionLayout.Position) {
        startPosition = CollectionTextPosition(start)
        endPosition = CollectionTextPosition(end)
    }

    convenience init(_ selection: CoreCollectionLayout.Selection) {
        self.init(selection.start, selection.end)
    }

    override var start: UITextPosition {
        startPosition
    }

    override var end: UITextPosition {
        endPosition
    }

    override var isEmpty: Bool {
        startPosition.position == endPosition.position
    }
}

/// A rectangle that a selection covers in a ``MarkdownScrollView``.
final class CollectionSelectionRect: UITextSelectionRect {
    /// The number of the item that the rectangle lies in.
    let item: UInt64
    var isStart: Bool
    var isEnd: Bool

    /// The color of the highlight there, or `nil` for the one of the view.
    let color: UIColor?
    private let frame: CGRect
    private let isRightToLeft: Bool

    init(
        _ item: UInt64,
        _ frame: CGRect,
        color: UIColor? = nil,
        isRightToLeft: Bool = false,
        isStart: Bool = false,
        isEnd: Bool = false
    ) {
        self.item = item
        self.frame = frame
        self.color = color
        self.isRightToLeft = isRightToLeft
        self.isStart = isStart
        self.isEnd = isEnd
    }

    override var rect: CGRect {
        frame
    }

    /// Returns the edge where the selection starts or ends, which has no width.
    func edge(ofStart isStart: Bool) -> CollectionSelectionRect {
        let x = isStart == isRightToLeft ? frame.maxX : frame.minX
        return CollectionSelectionRect(
            item,
            CGRect(x: x, y: frame.minY, width: 0, height: frame.height),
            isRightToLeft: isRightToLeft,
            isStart: isStart,
            isEnd: !isStart
        )
    }

    /// Returns one rectangle for this one and the next, or `nil` if the two are not one block or hold
    /// an end of the selection.
    func joined(with next: CollectionSelectionRect) -> CollectionSelectionRect? {
        let isBlock =
            item == next.item && frame.minX == next.frame.minX && frame.width == next.frame.width
            && abs(frame.maxY - next.frame.minY) < 0.01
        guard isBlock, !isStart, !isEnd, !next.isStart, !next.isEnd else {
            return nil
        }
        return CollectionSelectionRect(
            item,
            CGRect(
                x: frame.minX,
                y: frame.minY,
                width: frame.width,
                height: next.frame.maxY - frame.minY
            ),
            color: color,
            isRightToLeft: isRightToLeft
        )
    }

    /// Returns whether two rectangles look the same.
    func isSame(as other: CollectionSelectionRect) -> Bool {
        frame == other.frame && color == other.color && isRightToLeft == other.isRightToLeft
            && isStart == other.isStart && isEnd == other.isEnd
    }

    override var writingDirection: NSWritingDirection {
        isRightToLeft ? .rightToLeft : .leftToRight
    }

    override var containsStart: Bool {
        isStart
    }

    override var containsEnd: Bool {
        isEnd
    }

    override var isVertical: Bool {
        false
    }
}

/// Finds words, sentences and paragraphs in the document that a position lies in.
///
/// The view of the document finds them, because it takes a formula as one word. No unit goes from one
/// item into the next, and none is found in a document without a view.
final class CollectionTokenizer: NSObject, UITextInputTokenizer {
    private weak var scrollView: MarkdownScrollView?

    init(_ scrollView: MarkdownScrollView) {
        self.scrollView = scrollView
    }

    func rangeEnclosingPosition(
        _ position: UITextPosition,
        with granularity: UITextGranularity,
        inDirection direction: UITextDirection
    ) -> UITextRange? {
        ask(position) { item, tokenizer, position in
            let range = tokenizer.rangeEnclosingPosition(
                position,
                with: granularity,
                inDirection: direction
            )
            guard let range = range as? SurfaceTextRange, let start = range.startPosition.position,
                let end = range.endPosition.position
            else {
                return nil
            }
            return CollectionTextRange(
                .init(item: item, position: .text(start)),
                .init(item: item, position: .text(end))
            )
        }
    }

    func isPosition(
        _ position: UITextPosition,
        atBoundary granularity: UITextGranularity,
        inDirection direction: UITextDirection
    ) -> Bool {
        ask(position) { _, tokenizer, position in
            tokenizer.isPosition(position, atBoundary: granularity, inDirection: direction)
        } ?? false
    }

    func isPosition(
        _ position: UITextPosition,
        withinTextUnit granularity: UITextGranularity,
        inDirection direction: UITextDirection
    ) -> Bool {
        ask(position) { _, tokenizer, position in
            tokenizer.isPosition(position, withinTextUnit: granularity, inDirection: direction)
        } ?? false
    }

    func position(
        from position: UITextPosition,
        toBoundary granularity: UITextGranularity,
        inDirection direction: UITextDirection
    ) -> UITextPosition? {
        ask(position) { item, tokenizer, position in
            let boundary = tokenizer.position(
                from: position,
                toBoundary: granularity,
                inDirection: direction
            )
            return (boundary as? SurfaceTextPosition)?.position.map {
                CollectionTextPosition(.init(item: item, position: .text($0)))
            }
        }
    }

    private func ask<Answer>(
        _ position: UITextPosition,
        _ question: (UInt64, any UITextInputTokenizer, UITextPosition) -> Answer?
    ) -> Answer? {
        guard let scrollView, let position = (position as? CollectionTextPosition)?.position,
            let view = scrollView.documentViews[position.item], let document = view.layout,
            let place = scrollView.place(of: position, in: document)
        else {
            return nil
        }
        return question(position.item, view.tokenizer, SurfaceTextPosition(place))
    }
}
