import RorkMarkdown
import UIKit

/// A place in the text of a ``MarkdownScrollView``.
final class CollectionTextPosition: UITextPosition {
    let position: CoreCollectionLayout.Position

    /// Whether the caret belongs to the text before the position, as in ``DocumentCaret/isUpstream``.
    let isUpstream: Bool

    /// The point in the document that UIKit found the position for, or `nil` for one that it found in
    /// the text.
    let touch: CGPoint?

    init(
        _ position: CoreCollectionLayout.Position,
        isUpstream: Bool = false,
        touch: CGPoint? = nil
    ) {
        self.position = position
        self.isUpstream = isUpstream
        self.touch = touch
    }
}

/// A range of the text of a ``MarkdownScrollView``.
final class CollectionTextRange: UITextRange {
    let startPosition: CollectionTextPosition
    let endPosition: CollectionTextPosition

    init(_ start: CoreCollectionLayout.Position, _ end: CoreCollectionLayout.Position) {
        startPosition = CollectionTextPosition(start)
        endPosition = CollectionTextPosition(end, isUpstream: start != end)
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

    /// The rectangle in its document, or `nil` for a view of the app and for an end of the selection far
    /// from the screen.
    let part: DocumentSelectionRect?
    private let frame: CGRect
    private let isRightToLeft: Bool

    init(
        _ item: UInt64,
        _ frame: CGRect,
        color: UIColor? = nil,
        part: DocumentSelectionRect? = nil,
        isRightToLeft: Bool = false,
        isStart: Bool = false,
        isEnd: Bool = false
    ) {
        self.item = item
        self.frame = frame
        self.color = color
        self.part = part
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

    /// Returns whether two rectangles lie in the same item and look the same.
    func isSame(as other: CollectionSelectionRect) -> Bool {
        item == other.item && frame == other.frame && color == other.color && part == other.part
            && isRightToLeft == other.isRightToLeft && isStart == other.isStart
            && isEnd == other.isEnd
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
///
/// A move that finds no further word or paragraph in an item ends at the closest edge of one in the
/// next items. Without a position there, UIKit selects everything up to the end of the last item. It asks
/// twice for each press of a key and then finds the whole word (iOS 26.5 and 27.2 simulators, 2027-01-02).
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
        if let boundary = boundary(from: position, granularity, direction) {
            return boundary
        }
        guard granularity != .line, granularity != .document, let scrollView else {
            return nil
        }
        let isForward = [.storage(.forward), .layout(.right), .layout(.down)].contains(direction)
        let back = UITextDirection.storage(isForward ? .backward : .forward)
        var last = position as? CollectionTextPosition
        while let asked = last,
            let edge = scrollView.edge(ofItemBeside: asked, isForward: isForward)
        {
            if scrollView.waitsForView(edge.position.item)
                || isPosition(edge, atBoundary: granularity, inDirection: back)
            {
                return edge
            }
            if let boundary = boundary(from: edge, granularity, direction) {
                return boundary
            }
            last = edge
        }
        return nil
    }

    private func boundary(
        from position: UITextPosition,
        _ granularity: UITextGranularity,
        _ direction: UITextDirection
    ) -> CollectionTextPosition? {
        ask(position) { item, tokenizer, position in
            let boundary = tokenizer.position(
                from: position,
                toBoundary: granularity,
                inDirection: direction
            )
            return (boundary as? SurfaceTextPosition)?.caret.map {
                CollectionTextPosition(
                    .init(item: item, position: .text($0.position)),
                    isUpstream: $0.isUpstream
                )
            }
        }
    }

    private func ask<Answer>(
        _ position: UITextPosition,
        _ question: (UInt64, any UITextInputTokenizer, UITextPosition) -> Answer?
    ) -> Answer? {
        guard let scrollView, let asked = position as? CollectionTextPosition,
            let view = scrollView.documentViews[asked.position.item], let document = view.layout,
            let place = scrollView.place(of: asked.position, in: document)
        else {
            return nil
        }
        let caret = DocumentCaret(place, isUpstream: asked.isUpstream)
        let position = SurfaceTextPosition(caret, touch: asked.touch)
        return question(asked.position.item, view.tokenizer, position)
    }
}
