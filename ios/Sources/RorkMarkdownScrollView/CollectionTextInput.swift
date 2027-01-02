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
/// item into the next.
///
/// Before UIKit scrolls to an end that a key moved down, it asks where the last line of the selection
/// starts. Without an answer, it scrolls to the start of the selection (iOS 27.2 simulator, 2027-01-02).
/// That end can lie in a document off the screen, so another view answers for it. An item without lines,
/// such as a view of the app or a document that has only an estimated height, counts as one line.
///
/// A move that finds no further word or paragraph in an item ends at the closest edge of one in the
/// next items. Without a position there, UIKit selects everything up to the end of the last item. It asks
/// twice for each press of a key and then finds the whole word (iOS 26.5 and 27.2 simulators, 2027-01-02).
/// The move stops at a text that still waits for its layout.
final class CollectionTokenizer: NSObject, UITextInputTokenizer {
    private weak var scrollView: MarkdownScrollView?

    /// The view for questions about a document without one, which is never in a window.
    private lazy var unseenView = MarkdownSurfaceView(frame: .zero)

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
        guard let scrollView, let position = position as? CollectionTextPosition else {
            return nil
        }
        let isForward = [.storage(.forward), .layout(.right), .layout(.down)].contains(direction)
        if granularity == .line || granularity == .document {
            let item = position.position.item
            return boundary(from: position, granularity, direction)
                ?? CollectionTextPosition(.init(item: item, position: isForward ? .end : .start))
        }
        let back = UITextDirection.storage(isForward ? .backward : .forward)
        var next: CollectionTextPosition? = position
        while let asked = next {
            let isInNextItem = asked !== position
            if waitsForLayout(asked)
                || isInNextItem && isPosition(asked, atBoundary: granularity, inDirection: back)
            {
                return asked
            }
            if let boundary = boundary(from: asked, granularity, direction) {
                return boundary
            }
            next = scrollView.edge(ofItemBeside: asked, isForward: isForward)
        }
        return nil
    }

    /// Whether a position stands for text that no layout has yet.
    private func waitsForLayout(_ position: CollectionTextPosition) -> Bool {
        let document = scrollView?.layoutOfDocument(position.position.item)
        return document?.layOut(position.position.position) == false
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
            let document = scrollView.layoutOfDocument(asked.position.item),
            document.layOut(asked.position.position),
            let place = scrollView.place(of: asked.position, in: document)
        else {
            return nil
        }
        defer { unseenView.layout = nil }
        let view = scrollView.documentViews[asked.position.item] ?? unseenView
        if view === unseenView {
            view.layout = document
        }
        let caret = DocumentCaret(place, isUpstream: asked.isUpstream)
        let position = SurfaceTextPosition(caret, touch: asked.touch)
        return question(asked.position.item, view.tokenizer, position)
    }
}

extension DocumentLayout {
    /// Lays out the text at the start or the end of a document that no view has shown yet.
    ///
    /// - Returns: `false` if that text still waits for a layout job or for the parser, as a long one does.
    fileprivate func layOut(_ edge: CoreCollectionLayout.ItemPosition) -> Bool {
        var heights: Range<CGFloat> {
            edge == .start ? 0..<1 : max(0, height - 1)..<max(1, height)
        }
        guard edge == .start || edge == .end else {
            return true
        }
        if needsLayout(in: heights) {
            ensureLayout(in: heights)
        }
        return !needsLayout(in: heights) && (textStart != nil || !isHeightEstimated)
    }
}
