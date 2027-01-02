public import RorkMarkdown
public import UIKit

/// One text input over all items, so that a selection goes from one document into the next.
///
/// The core orders the ends of the selection and knows the part of each item. The places in the text
/// of one document come from its layout.
extension MarkdownScrollView: DocumentScrollView, TouchedTextView, UITextInteractionDelegate {
    /// The selected text, which can start in one item and end in another.
    @_spi(UIKit) public var selectedTextRange: UITextRange? {
        get {
            layout.selection.map(CollectionTextRange.init)
        }
        set {
            if let range = newValue as? CollectionTextRange {
                select(from: range.startPosition.position, to: range.endPosition.position)
            } else {
                layout.endSelection()
            }
            selectionDidChange()
            textTouch?.becomeFirstResponderAfterGesture()
        }
    }

    /// No range, because the text cannot be edited.
    @_spi(UIKit) public var markedTextRange: UITextRange? {
        nil
    }

    /// No style, because the text cannot be edited.
    @_spi(UIKit) public var markedTextStyle: [NSAttributedString.Key: Any]? {
        get { nil }
        set {}
    }

    /// The start of the first item.
    @_spi(UIKit) public var beginningOfDocument: UITextPosition {
        order.first.map { CollectionTextPosition(.init(item: $0, position: .start)) }
            ?? UITextPosition()
    }

    /// The end of the last item.
    @_spi(UIKit) public var endOfDocument: UITextPosition {
        order.last.map { CollectionTextPosition(.init(item: $0, position: .end)) }
            ?? UITextPosition()
    }

    /// Whether the view has items.
    @_spi(UIKit) public var hasText: Bool {
        !items.isEmpty
    }

    /// Always `false`, which keeps the keyboard hidden while the view is the first responder.
    @_spi(UIKit) public var isEditable: Bool {
        false
    }

    /// All of the content, which lets a finger take a handle by its round end anywhere in it.
    @_spi(UIKit) @objc public var unobscuredContentRect: CGRect {
        CGRect(x: 0, y: -bounds.height, width: bounds.width, height: contentSize.height)
            .insetBy(dx: 0, dy: -bounds.height)
    }

    /// Returns the text of a range, with an empty line between two items.
    ///
    /// While UIKit checks the entries of the menu, it asks for the selected text several times, and
    /// needs to know only whether there is any (iOS 27.2, 2026-12-29). It then gets the text of the
    /// first item, because joining the text of a thousand documents takes longer than a frame.
    @_spi(UIKit) public func text(in range: UITextRange) -> String? {
        guard let range = range as? CollectionTextRange else {
            return nil
        }
        let start = range.startPosition.position
        let end = range.endPosition.position
        guard start.item == end.item, let document = layoutOfDocument(start.item) else {
            return isCheckingMenu
                ? firstSelectedText : copiedItems(in: .init(start: start, end: end)).plainText
        }
        guard let first = place(of: start, in: document), let last = place(of: end, in: document)
        else {
            return nil
        }
        return document.text(from: first, to: last)
    }

    /// Does nothing, because the text cannot be edited.
    @_spi(UIKit) public func replace(_ range: UITextRange, withText text: String) {}

    /// Does nothing, because the text cannot be edited.
    @_spi(UIKit) public func setMarkedText(_ markedText: String?, selectedRange: NSRange) {}

    /// Does nothing, because the text cannot be edited.
    @_spi(UIKit) public func unmarkText() {}

    /// Does nothing, because the text cannot be edited.
    @_spi(UIKit) public func insertText(_ text: String) {}

    /// Does nothing, because the text cannot be edited.
    @_spi(UIKit) public func deleteBackward() {}

    /// Returns the range between two places, whose start is the one that comes first.
    @_spi(UIKit) public func textRange(
        from fromPosition: UITextPosition,
        to toPosition: UITextPosition
    ) -> UITextRange? {
        guard let start = fromPosition as? CollectionTextPosition,
            let end = toPosition as? CollectionTextPosition
        else {
            return nil
        }
        return compare(start, to: end) == .orderedDescending
            ? CollectionTextRange(end.position, start.position)
            : CollectionTextRange(start.position, end.position)
    }

    /// Returns the position a number of UTF-16 code units away, or the edge of the item when the
    /// position lies in another one.
    @_spi(UIKit) public func position(from position: UITextPosition, offset: Int) -> UITextPosition?
    {
        moved(position, isForward: offset > 0) { layout, place in
            layout.position(place.position, movedBy: offset).map(place.moved(to:))
        }
    }

    /// Returns the position a number of characters to a side, or a number of lines above or below.
    @_spi(UIKit) public func position(
        from position: UITextPosition,
        in direction: UITextLayoutDirection,
        offset: Int
    ) -> UITextPosition? {
        let isForward = direction == .right || direction == .down
        let count = isForward ? offset : -offset
        let item = (position as? CollectionTextPosition)?.position.item
        let offsets = item.flatMap { documentViews[$0]?.cardOffsets } ?? [:]
        return moved(position, isForward: isForward) { layout, place in
            direction == .up || direction == .down
                ? layout.caret(
                    place,
                    movedByLines: count,
                    scrolledBy: offsets,
                    keeping: selectedTexts
                )
                : layout.position(
                    place.position,
                    movedByCharacters: count,
                    keeping: selectedTexts
                ).map(place.moved(to:))
        }
    }

    private func moved(
        _ position: UITextPosition,
        isForward: Bool,
        by move: (DocumentLayout, DocumentCaret) -> DocumentCaret?
    ) -> UITextPosition? {
        guard let start = position as? CollectionTextPosition else {
            return nil
        }
        let position = start.position
        if let document = layoutOfDocument(position.item),
            let place = place(of: position, in: document),
            let moved = move(document, DocumentCaret(place, isUpstream: start.isUpstream))
        {
            return CollectionTextPosition(
                .init(item: position.item, position: .text(moved.position)),
                isUpstream: moved.isUpstream
            )
        }
        return edge(ofItemBeside: start, isForward: isForward)
    }

    /// Returns the start of the item below that of a position, or the end of the item above it.
    ///
    /// - Returns: The position, or `nil` in the last or the first item.
    func edge(
        ofItemBeside position: CollectionTextPosition,
        isForward: Bool
    ) -> CollectionTextPosition? {
        guard let index = index(of: position.position.item) else {
            return nil
        }
        let next = index + (isForward ? 1 : -1)
        guard order.indices.contains(next) else {
            return nil
        }
        return CollectionTextPosition(
            .init(item: order[next], position: isForward ? .start : .end)
        )
    }

    /// Returns whether an item is a view of the app or a document without text.
    ///
    /// Only a document with a view tells, because the others can wait for their layout.
    func hasNoText(_ item: UInt64) -> Bool {
        guard let document = items[item]?.content.document else {
            return true
        }
        return documentViews[item] != nil && document.storage?.layout.textStart == nil
    }

    /// Returns which of two positions comes first in the order of the items and their texts.
    @_spi(UIKit) public func compare(
        _ position: UITextPosition,
        to other: UITextPosition
    ) -> ComparisonResult {
        guard let first = (position as? CollectionTextPosition)?.position,
            let second = (other as? CollectionTextPosition)?.position
        else {
            return .orderedSame
        }
        return layout.compare(first, second, in: sharedDocument(of: first, and: second))
            ?? .orderedSame
    }

    /// Returns the number of UTF-16 code units between two positions of one document.
    ///
    /// For two items, the result is only the direction, because a count would need the texts of
    /// all items between them.
    @_spi(UIKit) public func offset(from: UITextPosition, to toPosition: UITextPosition) -> Int {
        guard let first = (from as? CollectionTextPosition)?.position,
            let second = (toPosition as? CollectionTextPosition)?.position
        else {
            return 0
        }
        if let document = sharedDocument(of: first, and: second),
            let start = place(of: first, in: document), let end = place(of: second, in: document)
        {
            return document.distance(from: start, to: end)
        }
        return -compare(from, to: toPosition).rawValue
    }

    /// Returns the start or the end of a range, which is the one that lies farther in a direction.
    @_spi(UIKit) public func position(
        within range: UITextRange,
        farthestIn direction: UITextLayoutDirection
    ) -> UITextPosition? {
        direction == .left || direction == .up ? range.start : range.end
    }

    /// Returns the range of the character before or after a position in the text of a document.
    @_spi(UIKit) public func characterRange(
        byExtending position: UITextPosition,
        in direction: UITextLayoutDirection
    ) -> UITextRange? {
        let isBackward = direction == .left || direction == .up
        guard let position = (position as? CollectionTextPosition)?.position,
            let document = layoutOfDocument(position.item),
            let start = place(of: position, in: document),
            let moved = document.position(
                start,
                movedByCharacters: isBackward ? -1 : 1,
                keeping: selectedTexts
            ),
            let range = document.characterAlignedRange(
                from: isBackward ? moved : start,
                to: isBackward ? start : moved,
                keeping: selectedTexts
            )
        else {
            return nil
        }
        return CollectionTextRange(
            .init(item: position.item, position: .text(range.start)),
            .init(item: position.item, position: .text(range.end))
        )
    }

    /// Returns the direction in which the text at a position reads.
    @_spi(UIKit) public func baseWritingDirection(
        for position: UITextPosition,
        in direction: UITextStorageDirection
    ) -> NSWritingDirection {
        guard let position = (position as? CollectionTextPosition)?.position,
            let document = layoutOfDocument(position.item),
            let place = place(of: position, in: document)
        else {
            return .natural
        }
        return document.isRightToLeft(at: place) ? .rightToLeft : .leftToRight
    }

    /// Does nothing, because the text cannot be edited.
    @_spi(UIKit) public func setBaseWritingDirection(
        _ writingDirection: NSWritingDirection,
        for range: UITextRange
    ) {}

    /// Returns the rectangle of the first line in a range.
    @_spi(UIKit) public func firstRect(for range: UITextRange) -> CGRect {
        rects(for: range).first { !$0.rect.isEmpty }?.rect ?? caretRect(for: range.start)
    }

    /// Returns the rectangle of the caret at a position.
    @_spi(UIKit) public func caretRect(for position: UITextPosition) -> CGRect {
        (position as? CollectionTextPosition)
            .map { caret(at: $0.position, isUpstream: $0.isUpstream) } ?? .null
    }

    /// Returns the rectangles that a range covers near the screen, with those of its ends.
    ///
    /// UIKit finds taps on the selection and the place of the menu with them. The documents draw the
    /// highlight themselves, below their text and in the color of their section.
    @_spi(UIKit) public func selectionRects(for range: UITextRange) -> [UITextSelectionRect] {
        selectionDisplay?.hideHighlight()
        return rects(for: range)
    }

    /// Returns the place in the text nearest to a point, which is still on the text that a finger landed
    /// on.
    @_spi(UIKit) public func closestPosition(to point: CGPoint) -> UITextPosition? {
        position(closestTo: textTouch?.point(movedWithText: point) ?? point)
    }

    /// Returns the place in the text that is nearest to a point now.
    ///
    /// Over a view of the app, that is the edge of the view that is closer. A document without any
    /// laid-out text also has only its edges.
    func position(closestTo point: CGPoint) -> UITextPosition? {
        guard let place = item(nearestTo: point) else {
            return nil
        }
        let touch = local(point, in: place)
        if let document = layoutOfDocument(place.id),
            let caret = document.caret(
                closestTo: touch,
                scrolledBy: documentViews[place.id]?.cardOffsets ?? [:],
                keeping: selectedTexts
            )
        {
            return CollectionTextPosition(
                .init(item: place.id, position: .text(caret.position)),
                isUpstream: caret.isUpstream,
                touch: touch
            )
        }
        return CollectionTextPosition(
            .init(item: place.id, position: point.y < place.shownFrame.midY ? .start : .end)
        )
    }

    /// Returns the position in a range that is closest to a point.
    @_spi(UIKit) public func closestPosition(to point: CGPoint, within range: UITextRange)
        -> UITextPosition?
    {
        guard let closest = closestPosition(to: point) else {
            return nil
        }
        if compare(closest, to: range.start) == .orderedAscending {
            return range.start
        }
        return compare(closest, to: range.end) == .orderedDescending ? range.end : closest
    }

    /// Returns the character under a point, or `nil` where no text is.
    @_spi(UIKit) public func characterRange(at point: CGPoint) -> UITextRange? {
        guard let place = item(nearestTo: point), let document = layoutOfDocument(place.id),
            let character = document.character(
                at: local(point, in: place),
                scrolledBy: documentViews[place.id]?.cardOffsets ?? [:],
                keeping: selectedTexts
            )
        else {
            return nil
        }
        return CollectionTextRange(
            .init(item: place.id, position: .text(character.start)),
            .init(item: place.id, position: .text(character.end))
        )
    }

    @_spi(UIKit) public override func canPerformAction(_ action: Selector, withSender sender: Any?)
        -> Bool
    {
        isCheckingMenu = true
        defer {
            isCheckingMenu = false
        }
        return switch action {
        case #selector(copy(_:)):
            layout.selection.map { $0.start != $0.end } ?? false
        case #selector(selectAll(_:)):
            isSelectable && !items.isEmpty
        default:
            super.canPerformAction(action, withSender: sender)
        }
    }

    /// Returns whether a selection can start at a point, which it cannot over a view of the app.
    @_spi(UIKit) public func interactionShouldBegin(
        _ interaction: UITextInteraction,
        at point: CGPoint
    ) -> Bool {
        let point = textTouch?.point(movedWithText: point) ?? point
        return documentViews.contains { number, view in
            layout.place(of: number)?.shownFrame.contains(point) == true
                && view.interactionShouldBegin(interaction, at: convert(point, to: view))
        }
    }

    /// Shows the latest layout and makes the view the first responder, or does so at the end if a text
    /// field has the keyboard.
    @_spi(UIKit) public func interactionWillBegin(_ interaction: UITextInteraction) {
        layoutIfNeeded()
        isInTextInteraction = true
        keepSelectedTexts()
        textTouch?.becomeFirstResponderOrWait()
    }

    /// Draws the selection where its text is now.
    @_spi(UIKit) public func interactionDidEnd(_ interaction: UITextInteraction) {
        isInTextInteraction = false
        keepSelectedTexts()
        setNeedsSelectionLayout()
        textTouch?.gestureDidEnd()
    }
}

extension MarkdownScrollView: @MainActor UIEditMenuInteractionDelegate {
    /// Returns the app's menu for the selected text, or `nil` for the menu of the system.
    ///
    /// UIKit asks for it after its own gestures that select text.
    @_spi(UIKit) public func editMenu(
        for textRange: UITextRange,
        suggestedActions: [UIMenuElement]
    ) -> UIMenu? {
        menuOfSelection(suggestedActions)
    }

    /// Returns the same menu after a drag of a handle, for which the view shows the menu itself.
    @_spi(UIKit) public func editMenuInteraction(
        _ interaction: UIEditMenuInteraction,
        menuFor configuration: UIEditMenuConfiguration,
        suggestedActions: [UIMenuElement]
    ) -> UIMenu? {
        menuOfSelection(suggestedActions)
    }

    /// Returns the part of the selected text on the screen, beside which the menu goes.
    @_spi(UIKit) public func editMenuInteraction(
        _ interaction: UIEditMenuInteraction,
        targetRectFor configuration: UIEditMenuConfiguration
    ) -> CGRect {
        visibleSelectionRect
    }
}
