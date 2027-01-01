package import UIKit

extension MarkdownSurfaceView: TouchedTextView, UITextInteractionDelegate {
    /// The selected range, from its start to its end.
    ///
    /// The view widens a new range so that it does not split a character.
    package var selectedTextRange: UITextRange? {
        get {
            selection.map { SurfaceTextRange(start: $0.start, end: $0.end) }
        }
        set {
            defer {
                textTouch?.becomeFirstResponderAfterGesture()
                updateSelectionDisplay()
            }
            guard let layout, let range = newValue as? SurfaceTextRange,
                let start = range.startPosition.position, let end = range.endPosition.position
            else {
                selection = nil
                return
            }
            if layout.compare(start, end) == .orderedDescending {
                selection = layout.characterAlignedRange(
                    from: end,
                    to: start,
                    keeping: selectedTexts
                )
            } else {
                selection = layout.characterAlignedRange(
                    from: start,
                    to: end,
                    keeping: selectedTexts
                )
            }
        }
    }

    /// No range, because the text cannot be edited.
    package var markedTextRange: UITextRange? {
        nil
    }

    /// No style, because the text cannot be edited.
    package var markedTextStyle: [NSAttributedString.Key: Any]? {
        get { nil }
        set {}
    }

    /// The position before the first character of the laid-out text.
    package var beginningOfDocument: UITextPosition {
        SurfaceTextPosition(layout?.textStart)
    }

    /// The position after the last character of the laid-out text.
    package var endOfDocument: UITextPosition {
        SurfaceTextPosition(layout?.textEnd)
    }

    /// Whether the document has laid-out text.
    package var hasText: Bool {
        layout?.firstFragment != nil
    }

    /// Always `false`, which keeps the keyboard hidden while the view is the first responder.
    package var isEditable: Bool {
        false
    }

    /// The bounds of the view, which let a finger take a selection handle by its round end above
    /// the first line or below the last one.
    ///
    /// UIKit puts a round end that crosses an edge of this rectangle on top of the views around the
    /// view. Without the rectangle it uses the bounds of the enclosing scroll view, and a touch
    /// outside the view then goes to another view.
    ///
    /// The rectangle is not only the visible part of the view, because UIKit reads it only when the
    /// selection updates, and a scroll of the page does not update the selection. In a view taller
    /// than the screen, the edit menu and the loupe show in the same places as without the
    /// rectangle (iOS 26.5 and 27.2, 2026-12-23).
    ///
    /// The attribute lets UIKit find the property in a build with an SDK older than iOS 26.4, whose
    /// `UITextInput` does not declare it.
    @objc package var unobscuredContentRect: CGRect {
        bounds
    }

    /// Returns the text of a range, with a line break between two fragments.
    package func text(in range: UITextRange) -> String? {
        guard let layout, let bounds = positions(of: range) else {
            return nil
        }
        return layout.text(from: bounds.start, to: bounds.end)
    }

    /// Does nothing, because the text cannot be edited.
    package func replace(_ range: UITextRange, withText text: String) {}

    /// Does nothing, because the text cannot be edited.
    package func setMarkedText(_ markedText: String?, selectedRange: NSRange) {}

    /// Does nothing, because the text cannot be edited.
    package func unmarkText() {}

    /// Does nothing, because the text cannot be edited.
    package func insertText(_ text: String) {}

    /// Does nothing, because the text cannot be edited.
    package func deleteBackward() {}

    /// Returns the range between two positions, from the earlier to the later one.
    package func textRange(
        from fromPosition: UITextPosition,
        to toPosition: UITextPosition
    ) -> UITextRange? {
        guard let layout, let start = position(fromPosition), let end = position(toPosition)
        else {
            return nil
        }
        if layout.compare(start, end) == .orderedDescending {
            return SurfaceTextRange(start: end, end: start)
        }
        return SurfaceTextRange(start: start, end: end)
    }

    /// Returns the position a number of UTF-16 code units away, or `nil` outside the text.
    package func position(from position: UITextPosition, offset: Int) -> UITextPosition? {
        guard let layout, let start = (position as? SurfaceTextPosition)?.caret,
            let moved = layout.position(start.position, movedBy: offset)
        else {
            return nil
        }
        return SurfaceTextPosition(start.moved(to: moved))
    }

    /// Returns the position a number of characters or lines away in a direction.
    package func position(
        from position: UITextPosition,
        in direction: UITextLayoutDirection,
        offset: Int
    ) -> UITextPosition? {
        switch direction {
        case .left:
            return self.position(position, movedByCharacters: -offset)
        case .right:
            return self.position(position, movedByCharacters: offset)
        case .up, .down:
            guard let layout, let start = (position as? SurfaceTextPosition)?.caret,
                let moved = layout.caret(
                    start,
                    movedByLines: direction == .up ? -offset : offset,
                    scrolledBy: cardOffsets,
                    keeping: selectedTexts
                )
            else {
                return nil
            }
            return SurfaceTextPosition(moved)
        @unknown default:
            return nil
        }
    }

    /// Returns the order of two positions.
    package func compare(
        _ position: UITextPosition,
        to other: UITextPosition
    ) -> ComparisonResult {
        guard let layout, let first = self.position(position), let second = self.position(other)
        else {
            return .orderedSame
        }
        return layout.compare(first, second) ?? .orderedSame
    }

    /// Returns the number of UTF-16 code units between two positions.
    package func offset(from: UITextPosition, to toPosition: UITextPosition) -> Int {
        guard let layout, let start = position(from), let end = position(toPosition) else {
            return 0
        }
        return layout.distance(from: start, to: end)
    }

    /// Returns the start or the end of a range.
    package func position(
        within range: UITextRange,
        farthestIn direction: UITextLayoutDirection
    ) -> UITextPosition? {
        switch direction {
        case .left, .up:
            range.start
        default:
            range.end
        }
    }

    /// Returns the range of the character before or after a position.
    ///
    /// The range holds the whole character, also from a position inside one where a line of the
    /// core's layout starts.
    package func characterRange(
        byExtending position: UITextPosition,
        in direction: UITextLayoutDirection
    ) -> UITextRange? {
        let backward = direction == .left || direction == .up
        guard let layout, let start = self.position(position),
            let moved = layout.position(
                start,
                movedByCharacters: backward ? -1 : 1,
                keeping: selectedTexts
            ),
            let range = layout.characterAlignedRange(
                from: backward ? moved : start,
                to: backward ? start : moved,
                keeping: selectedTexts
            )
        else {
            return nil
        }
        return SurfaceTextRange(start: range.start, end: range.end)
    }

    private func position(
        _ position: UITextPosition,
        movedByCharacters count: Int
    ) -> UITextPosition? {
        guard let layout, let start = (position as? SurfaceTextPosition)?.caret,
            let moved = layout.position(
                start.position,
                movedByCharacters: count,
                keeping: selectedTexts
            )
        else {
            return nil
        }
        return SurfaceTextPosition(start.moved(to: moved))
    }

    /// Returns the direction of the paragraph that holds a position.
    package func baseWritingDirection(
        for position: UITextPosition,
        in direction: UITextStorageDirection
    ) -> NSWritingDirection {
        guard let layout, let start = self.position(position) else {
            return .natural
        }
        return layout.isRightToLeft(at: start) ? .rightToLeft : .leftToRight
    }

    /// Does nothing, because the text cannot be edited.
    package func setBaseWritingDirection(
        _ writingDirection: NSWritingDirection,
        for range: UITextRange
    ) {}

    /// Returns the part of a range on its first line.
    package func firstRect(for range: UITextRange) -> CGRect {
        guard let layout, let bounds = positions(of: range) else {
            return .null
        }
        let rects = layout.selectionRects(
            from: bounds.start,
            to: bounds.end,
            scrolledBy: cardOffsets
        )
        guard let first = rects.first else {
            return caretRect(for: range.start)
        }
        return rects.lazy.map(\.rect).prefix { $0.minY == first.rect.minY }
            .reduce(first.rect) { $0.union($1) }
    }

    /// Returns the caret at a position, as tall as its line.
    package func caretRect(for position: UITextPosition) -> CGRect {
        guard let layout, let caret = (position as? SurfaceTextPosition)?.caret else {
            return .null
        }
        return layout.caretRect(
            at: caret.position,
            isUpstream: caret.isUpstream,
            scrolledBy: cardOffsets,
            keeping: selectedTexts
        ) ?? .null
    }

    /// Returns the rectangles that a selection of a range covers.
    ///
    /// The rectangles cover only the lines near the visible part of the view and the ends of the range.
    /// UIKit finds taps on the selection and the place of the menu with them. It would also highlight
    /// them above the text, so the view hides that highlight and draws its own. While a gesture of UIKit
    /// selects text, only that gesture knows the new range, and UIKit asks for it here.
    package func selectionRects(for range: UITextRange) -> [UITextSelectionRect] {
        selectionDisplay?.hideHighlight()
        let rects = rects(for: range)
        if isInTextInteraction {
            showHighlight(rects)
        }
        return rects.enumerated().map { index, part in
            SurfaceSelectionRect(
                part,
                containsStart: index == 0,
                containsEnd: index == rects.count - 1
            )
        }
    }

    /// Returns the position nearest to a point, which is still on the text that a finger landed on.
    package func closestPosition(to point: CGPoint) -> UITextPosition? {
        let point = textTouch?.point(movedWithText: point) ?? point
        return layout?.caret(
            closestTo: point,
            scrolledBy: cardOffsets,
            keeping: selectedTexts
        ).map {
            SurfaceTextPosition($0, touch: point)
        }
    }

    /// Returns the text that a finger lands on, or `nil` at a handle of the selection.
    ///
    /// UIKit moves the handle to the text below the finger, also after a scroll.
    package func touchedText(at point: CGPoint) -> TouchedText? {
        let ends = selectedTextRange.map { [caretRect(for: $0.start), caretRect(for: $0.end)] }
        if ends?.contains(where: { $0.insetBy(dx: -22, dy: -22).contains(point) }) == true {
            return nil
        }
        return layout?.touchedText(at: point, scrolledBy: cardOffsets)
    }

    package func point(on text: TouchedText) -> CGPoint? {
        layout?.point(on: text, keeping: selectedTexts)
    }

    /// Returns the position in a range nearest to a point.
    package func closestPosition(to point: CGPoint, within range: UITextRange) -> UITextPosition? {
        guard let closest = closestPosition(to: point) else {
            return nil
        }
        if compare(closest, to: range.start) == .orderedAscending {
            return range.start
        }
        if compare(closest, to: range.end) == .orderedDescending {
            return range.end
        }
        return closest
    }

    /// Returns the range of the character under a point.
    package func characterRange(at point: CGPoint) -> UITextRange? {
        guard let layout,
            let character = layout.character(
                at: point,
                scrolledBy: cardOffsets,
                keeping: selectedTexts
            )
        else {
            return nil
        }
        return SurfaceTextRange(start: character.start, end: character.end)
    }

    /// Copies the selected text to the general pasteboard, as HTML and as plain text.
    ///
    /// The view first shows the document's latest layout, as ``showLatestLayoutNow()`` does, so
    /// that it copies the text that the reader then sees.
    package override func copy(_ sender: Any?) {
        showLatestLayoutNow()
        copyOfSelection?.putOnPasteboard()
    }

    /// Returns the selected text as HTML and as plain text, or `nil` when there is none.
    package func copiedSelection() -> NSItemProvider? {
        copyOfSelection?.itemProvider
    }

    /// The selected text, or `nil` without a selection.
    private var copyOfSelection: CopiedItems? {
        guard let layout, let selection else {
            return nil
        }
        return layout.copy(from: selection.start, to: selection.end)
    }

    /// Returns the app's menu for the selected text, or `nil` for the menu of the system.
    ///
    /// The view first shows the document's latest layout, as ``showLatestLayoutNow()`` does, so
    /// that the menu gets the text that the reader then sees.
    package func editMenu(
        for textRange: UITextRange,
        suggestedActions: [UIMenuElement]
    ) -> UIMenu? {
        guard let editMenu else {
            return nil
        }
        showLatestLayoutNow()
        guard let copy = copyOfSelection, copy.hasText else {
            return nil
        }
        return editMenu.provider(MarkdownSelection(copy), suggestedActions)
    }

    /// Returns whether the view can copy the selection, and leaves other actions to its
    /// superclass.
    package override func canPerformAction(_ action: Selector, withSender sender: Any?) -> Bool {
        if action == #selector(copy(_:)) {
            return copyOfSelection?.hasText == true
        }
        return super.canPerformAction(action, withSender: sender)
    }

    /// Shows the document's latest layout and makes the view the first responder, or does so at the end
    /// if a text field has the keyboard.
    ///
    /// The gesture then finds the text that the reader sees. As the first responder, the view lets
    /// the edit menu copy the selection.
    package func interactionWillBegin(_ interaction: UITextInteraction) {
        isInTextInteraction = true
        holdSelectedTexts()
        showLatestLayoutNow()
        textTouch?.becomeFirstResponderOrWait()
    }

    /// Highlights the text that the gesture has selected.
    package func interactionDidEnd(_ interaction: UITextInteraction) {
        isInTextInteraction = false
        holdSelectedTexts()
        updateSelectionDisplay()
        textTouch?.gestureDidEnd()
    }

    /// Ends the selection and tells UIKit.
    func clearSelection() {
        guard selection != nil else {
            return
        }
        inputDelegate?.selectionWillChange(self)
        selection = nil
        inputDelegate?.selectionDidChange(self)
    }

    /// Ends the selection if the document removed its text or changed the text before either of its
    /// ends, and otherwise keeps it on the same text of the document's latest layout.
    ///
    /// If new text joined a selection's end to the character after it, such as a skin tone
    /// after an emoji, the selection grows to cover the whole character. The view asks UIKit to
    /// draw the selection again once it shows the latest layout.
    func selectionDidMove() {
        guard let selection else {
            return
        }
        let kept = selectedTexts.flatMap {
            layout?.keptSelection(from: selection.start, to: selection.end, in: $0)
        }
        guard let start = kept?.start, let end = kept?.end else {
            clearSelection()
            return
        }
        if start != selection.start || end != selection.end {
            inputDelegate?.selectionWillChange(self)
            self.selection = (start, end)
            inputDelegate?.selectionDidChange(self)
        } else {
            holdSelectedTexts()
        }
    }

    /// Highlights the selected text again and has UIKit place the handles.
    ///
    /// The view asks twice more at the next frame and lays out the handles in between. UIKit
    /// decides during an update which round ends of the handles go on top of other views, and it
    /// reads their places before the update moves them (iOS 26.5 and 27.2, 2026-12-23).
    func updateSelectionDisplay() {
        if let selectedTextRange, !isInTextInteraction {
            showHighlight(rects(for: selectedTextRange))
        }
        selectionDisplay?.setNeedsSelectionUpdate()
        guard selection != nil, !waitsToUpdateHandles else {
            return
        }
        waitsToUpdateHandles = true
        let nextFrame = layout?.nextFrame ?? { NextFrame.main.schedule($0) }
        nextFrame { [weak self] in
            guard let self else {
                return
            }
            waitsToUpdateHandles = false
            guard selection != nil, window != nil, let display = selectionDisplay else {
                return
            }
            display.layoutManagedSubviews()
            for handle in display.handleViews {
                handle.layoutIfNeeded()
            }
            display.layoutManagedSubviews()
            drawHighlight()
        }
    }

    var selectionDisplay: UITextSelectionDisplayInteraction? {
        interactions.lazy.compactMap { $0 as? UITextSelectionDisplayInteraction }.first
    }

    private func position(_ position: UITextPosition) -> DocumentTextPosition? {
        (position as? SurfaceTextPosition)?.position
    }

    private func positions(
        of range: UITextRange
    ) -> (start: DocumentTextPosition, end: DocumentTextPosition)? {
        guard let start = position(range.start), let end = position(range.end) else {
            return nil
        }
        return (start, end)
    }
}

/// The highlight of the selected text.
extension MarkdownSurfaceView {
    /// Returns the rectangles that a range covers near the visible part of the view, with those of its
    /// ends.
    private func rects(for range: UITextRange) -> [DocumentSelectionRect] {
        guard let layout, let bounds = positions(of: range) else {
            return []
        }
        return layout.selectionRects(
            from: bounds.start,
            to: bounds.end,
            in: selectionAreaNearScreen(),
            scrolledBy: cardOffsets,
            keeping: selectedTexts
        )
    }

    /// Highlights rectangles near the visible part of the view in place of the earlier ones.
    package func showHighlight(_ rects: [DocumentSelectionRect]) {
        selectionArea = selectionAreaNearScreen()
        guard !rects.isEmpty || !highlightedRects.isEmpty else {
            return
        }
        highlightedRects = rects
        drawHighlight()
    }

    /// Draws the highlight, in the content of the card for text that scrolls.
    func drawHighlight() {
        let color = (selectionHighlightColor ?? selectionDisplay?.highlightColor)?
            .resolvedColor(with: traitCollection).cgColor
        let rects = Dictionary(grouping: highlightedRects, by: \.card)
            .mapValues { $0.map(\.unscrolledRect) }
        let backgrounds = highlightedRects.isEmpty ? [:] : opaqueBackgroundsOfText()
        let images = imageHosts.values.map(\.view.frame)
        highlight.show(rects[nil] ?? [], hiddenBy: images + (backgrounds[nil] ?? []), color: color)
        for (id, card) in cardViews {
            card.showHighlight(rects[id] ?? [], hiddenBy: backgrounds[id] ?? [], color: color)
        }
    }

    /// Returns the backgrounds that the text near the screen draws itself and that would hide a highlight
    /// below them, such as that of inline code, by the card that they scroll with.
    private func opaqueBackgroundsOfText() -> [CardID?: [CGRect]] {
        func isOpaque(_ color: UIColor) -> Bool {
            color.resolvedColor(with: traitCollection).cgColor.alpha > 0.5
        }
        guard let layout,
            [layout.style.codeSpan.background, layout.style.table.headerBackground]
                .contains(where: { $0.map(isOpaque) == true })
        else {
            return [:]
        }
        let scale = max(1, traitCollection.displayScale)
        var backgrounds: [CardID?: [CGRect]] = [:]
        for fragment in layout.fragments(drawingIn: selectionArea) {
            let lines = fragment.lineRuns.filter {
                fragment.top + fragment.layout.top(ofLines: $0) < selectionArea.maxY
                    && fragment.top + fragment.layout.bottom(ofLines: $0) > selectionArea.minY
            }
            for part in lines.flatMap({ fragment.layout.rectangles(lines: $0, scale: scale) })
            where part.kind == .background && isOpaque(part.color) {
                backgrounds[fragment.card, default: []]
                    .append(part.frame.offsetBy(dx: 0, dy: fragment.top))
            }
        }
        return backgrounds
    }

    /// Takes the highlight's color from UIKit after a change of the traits or of the tint color.
    func updateHighlightColor() {
        if selection != nil {
            selectionDisplay?.layoutManagedSubviews()
            drawHighlight()
        }
    }
}

/// A position in the text of a ``MarkdownSurfaceView``.
package final class SurfaceTextPosition: UITextPosition {
    /// The position with the line of its caret, or `nil` in a document without laid-out text.
    let caret: DocumentCaret?

    /// The point in the view that UIKit found the position for, or `nil` for one that it found in the
    /// text.
    let touch: CGPoint?

    /// The position, or `nil` in a document without laid-out text.
    package var position: DocumentTextPosition? {
        caret?.position
    }

    init(_ caret: DocumentCaret?, touch: CGPoint? = nil) {
        self.caret = caret
        self.touch = touch
    }

    package convenience init(_ position: DocumentTextPosition?, touch: CGPoint? = nil) {
        self.init(position.map { DocumentCaret($0) }, touch: touch)
    }
}

/// A range of the text of a ``MarkdownSurfaceView``.
package final class SurfaceTextRange: UITextRange {
    package let startPosition: SurfaceTextPosition
    package let endPosition: SurfaceTextPosition

    init(start: DocumentTextPosition, end: DocumentTextPosition) {
        startPosition = SurfaceTextPosition(start)
        endPosition = SurfaceTextPosition(DocumentCaret(end, isUpstream: start != end))
    }

    package override var start: UITextPosition {
        startPosition
    }

    package override var end: UITextPosition {
        endPosition
    }

    package override var isEmpty: Bool {
        startPosition.position == endPosition.position
    }
}

/// A rectangle that a selection covers in a ``MarkdownSurfaceView``.
final class SurfaceSelectionRect: UITextSelectionRect {
    private let part: DocumentSelectionRect
    private let isStart: Bool
    private let isEnd: Bool

    init(_ part: DocumentSelectionRect, containsStart: Bool, containsEnd: Bool) {
        self.part = part
        isStart = containsStart
        isEnd = containsEnd
    }

    override var rect: CGRect {
        part.rect
    }

    override var writingDirection: NSWritingDirection {
        part.isRightToLeft ? .rightToLeft : .leftToRight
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
