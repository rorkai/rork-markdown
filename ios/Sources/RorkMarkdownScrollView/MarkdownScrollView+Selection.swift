package import RorkMarkdown
package import UIKit

/// The selection over all items, with its highlight and its copy.
///
/// The core orders the ends and knows the part of each item. The rectangles of a part come from the
/// layout of its document.
extension MarkdownScrollView {
    /// Returns the rectangles that a range covers near the visible part of the view, and one at
    /// each end of it.
    ///
    /// UIKit asks for the range that a finger changes, and sets the selection when the finger lifts.
    /// The view then draws that range. A view of the app has a rectangle if the app gave it a text. The
    /// copy leaves out the others.
    func rects(for range: UITextRange) -> [CollectionSelectionRect] {
        guard let range = range as? CollectionTextRange else {
            return []
        }
        let selection = CoreCollectionLayout.Selection(
            start: range.startPosition.position,
            end: range.endPosition.position
        )
        if isUpdatingSelectionDisplay, let shownSelection, shownSelection.selection == selection {
            return shownSelection.rects
        }
        guard isInTextInteraction else {
            return rects(for: range, in: areaNearScreen)
        }
        let rects = latestSelectionRects(of: selection)
        show(rects, of: selection)
        return rects
    }

    /// Returns the rectangles that a range covers in an area, and one at each end of it.
    func rects(for range: UITextRange, in area: CGRect) -> [CollectionSelectionRect] {
        guard let range = range as? CollectionTextRange else {
            return []
        }
        let selection = CoreCollectionLayout.Selection(
            start: range.startPosition.position,
            end: range.endPosition.position
        )
        var known: [UInt64: KnownSelectionRects] = [:]
        return selectionRects(of: selection, in: area, known: &known)
    }

    /// The visible part of the view and half a screen above and below it.
    private var areaNearScreen: CGRect {
        bounds.insetBy(dx: 0, dy: -bounds.height / 2)
    }

    /// Returns the rectangles of a selection near the screen for the display, and finds only those that
    /// changed since the latest call.
    private func latestSelectionRects(
        of selection: CoreCollectionLayout.Selection
    ) -> [CollectionSelectionRect] {
        selectionArea = areaNearScreen
        var known = knownSelectionRects
        let rects = selectionRects(of: selection, in: selectionArea, known: &known)
        knownSelectionRects = known
        return rects
    }

    /// Returns the rectangles of a selection in an area, with one for each of its ends.
    ///
    /// An end at an item without a rectangle there, such as the upper edge of a view, lies at the
    /// closest rectangle inside the selection.
    func selectionRects(
        of selection: CoreCollectionLayout.Selection,
        in area: CGRect,
        known: inout [UInt64: KnownSelectionRects]
    ) -> [CollectionSelectionRect] {
        let start = selection.start
        let end = selection.end
        var rects: [CollectionSelectionRect] = []
        let earlier = known
        known = [:]
        let places = layout.items(in: area.minY..<area.maxY)
        for place in places {
            guard layout.part(of: selection, in: place.id) != nil else {
                continue
            }
            var knownInItem = earlier[place.id] ?? KnownSelectionRects()
            rects += self.rects(of: selection, at: place, in: area, known: &knownInItem)
            known[place.id] = knownInItem
        }
        func isNear(_ end: CoreCollectionLayout.Position) -> Bool {
            places.contains { $0.id == end.item }
        }
        if !rects.contains(where: \.isStart) {
            if let first = rects.first, first.item == start.item || isNear(start) {
                rects[0].isStart = true
            } else {
                let rect = isNear(start) ? caret(at: start) : edge(of: start)
                rects.insert(CollectionSelectionRect(start.item, rect, isStart: true), at: 0)
            }
        }
        if !rects.contains(where: \.isEnd) {
            if let last = rects.last, last.item == end.item || isNear(end) {
                rects[rects.count - 1].isEnd = true
            } else {
                let rect = isNear(end) ? caret(at: end, isUpstream: true) : edge(of: end)
                rects.append(CollectionSelectionRect(end.item, rect, isEnd: true))
            }
        }
        return rects
    }

    private func rects(
        of selection: CoreCollectionLayout.Selection,
        at place: CoreCollectionLayout.Place,
        in area: CGRect,
        known: inout KnownSelectionRects
    ) -> [CollectionSelectionRect] {
        let color = highlightColors[place.section]
        guard let document = layoutOfDocument(place.id) else {
            guard case .view(_, _, _?) = items[place.id]?.content else {
                return []
            }
            return [CollectionSelectionRect(place.id, place.currentFrame, color: color)]
        }
        let origin = origin(of: place)
        let columns = place.currentFrame.offsetBy(dx: -origin.x, dy: -origin.y)
        func ownPlace(of end: CoreCollectionLayout.Position) -> DocumentTextPosition? {
            end.item == place.id ? self.place(of: end, in: document) : nil
        }
        return document.selectionRects(
            from: ownPlace(of: selection.start),
            to: ownPlace(of: selection.end),
            in: area.offsetBy(dx: -origin.x, dy: -origin.y),
            scrolledBy: documentViews[place.id]?.cardOffsets ?? [:],
            keeping: selectedTexts,
            known: &known
        ).map { part in
            var part = part
            part.rect = part.rect.limited(toWidthOf: columns)
            if part.card == nil {
                part.unscrolledRect = part.rect
            }
            return CollectionSelectionRect(
                place.id,
                part.rect.offsetBy(dx: origin.x, dy: origin.y),
                color: color,
                part: part,
                isRightToLeft: part.isRightToLeft,
                isStart: part.containsStart,
                isEnd: part.containsEnd
            )
        }
    }

    /// Returns the item that lies closest to a point.
    func item(nearestTo point: CGPoint) -> CoreCollectionLayout.Place? {
        func distance(_ place: CoreCollectionLayout.Place) -> CGFloat {
            max(place.shownFrame.minY - point.y, point.y - place.shownFrame.maxY, 0)
        }
        let near = layout.items(in: point.y - bounds.height..<point.y + bounds.height)
            .filter { !closingItems.contains($0.id) }
        return near.min { distance($0) < distance($1) }
            ?? (point.y < 0 ? order.first : order.last).flatMap(layout.place)
    }

    func layoutOfDocument(_ item: UInt64) -> DocumentLayout? {
        let document = items[item]?.content.document
        return document?.scrollView === self ? document?.storage?.layout : nil
    }

    func sharedDocument(
        of first: CoreCollectionLayout.Position,
        and second: CoreCollectionLayout.Position
    ) -> DocumentLayout? {
        first.item == second.item ? layoutOfDocument(first.item) : nil
    }

    /// Returns the place in the laid-out text of a document that a position stands for.
    func place(
        of position: CoreCollectionLayout.Position,
        in document: DocumentLayout
    ) -> DocumentTextPosition? {
        switch position.position {
        case .start: document.textStart
        case .text(let place): place
        case .end: document.textEnd
        }
    }

    /// Returns where the view of a document has its top left corner.
    private func origin(of place: CoreCollectionLayout.Place) -> CGPoint {
        atPixels(place.contentFrame).origin
    }

    /// Returns a point of the view in the text of an item.
    func local(_ point: CGPoint, in place: CoreCollectionLayout.Place) -> CGPoint {
        let origin = origin(of: place)
        return CGPoint(x: point.x - origin.x, y: point.y - origin.y)
    }

    func caret(
        at position: CoreCollectionLayout.Position,
        isUpstream: Bool = false
    ) -> CGRect {
        guard let place = layout.place(of: position.item) else {
            return .null
        }
        if let document = layoutOfDocument(position.item),
            let text = self.place(of: position, in: document),
            let caret = document.caretRect(
                at: text,
                isUpstream: isUpstream,
                scrolledBy: documentViews[position.item]?.cardOffsets ?? [:],
                keeping: selectedTexts
            )
        {
            let origin = origin(of: place)
            return caret.offsetBy(dx: origin.x, dy: origin.y)
        }
        let frame = place.currentFrame
        let x = position.position == .start ? frame.minX : frame.maxX
        return CGRect(x: x, y: frame.minY, width: 0, height: frame.height)
    }

    /// Returns the place of an end of the selection that is far from the screen, where the reader sees
    /// no handle.
    private func edge(of end: CoreCollectionLayout.Position) -> CGRect {
        guard let place = layout.place(of: end.item) else {
            return .null
        }
        return CGRect(origin: place.shownFrame.origin, size: .zero)
    }

    /// Selects the text between two places and tells UIKit, which draws the handles.
    func moveSelection(from fixed: UITextPosition, to end: UITextPosition) {
        guard let fixed = fixed as? CollectionTextPosition, let end = end as? CollectionTextPosition
        else {
            return
        }
        inputDelegate?.selectionWillChange(self)
        select(from: fixed.position, to: end.position)
        selectionDidChange()
        inputDelegate?.selectionDidChange(self)
    }

    /// Scrolls to an item without a view once a key moved an end of the selection to its edge.
    ///
    /// A key can select everything up to the last item. Between that item and the screen, the items can
    /// have only estimated heights, so UIKit would not get to the end with its own scroll.
    func showUnseenEnd(movedFrom earlier: CoreCollectionLayout.Selection?) {
        guard let earlier, let selection = layout.selection else {
            return
        }
        for end in [selection.start, selection.end]
        where end != earlier.start && end != earlier.end {
            guard end.position == .start || end.position == .end,
                documentViews[end.item] == nil, contentViews[end.item] == nil,
                let id = items[end.item]?.id
            else {
                continue
            }
            onOtherScroll?()
            scrollToItem(id, at: end.position == .start ? .top : .bottom, animated: false)
        }
    }

    /// Returns whether the selection starts or ends at a place.
    func isEndOfSelection(_ position: UITextPosition) -> Bool {
        let position = (position as? CollectionTextPosition)?.position
        return layout.selection.map { $0.start == position || $0.end == position } ?? false
    }

    /// Selects the word below a right click, before the menu for the selection opens.
    ///
    /// The text interaction selects nothing here. It takes the place of the word from offsets in the
    /// text of the whole view (iPadOS 27.2, 2027-01-01), which the view would have to build from every
    /// document. A click in the selection or beside all words leaves the selection as it is, and so does
    /// one while a text field refuses to give up the keyboard.
    func selectWord(atClick point: CGPoint) {
        guard let textInteraction, interactionShouldBegin(textInteraction, at: point),
            let place = closestPosition(to: point),
            let word = word(at: place, under: point, reach: 0)
                ?? word(at: place, under: point, reach: 8),
            !isSelected(place, in: word),
            becomeFirstResponder()
        else {
            return
        }
        moveSelection(from: word.start, to: word.end)
    }

    /// Returns the word before or after a place that a point lies on, or that is no farther from it
    /// than `reach`, as between two words.
    private func word(
        at place: UITextPosition,
        under point: CGPoint,
        reach: CGFloat
    ) -> UITextRange? {
        let words = [UITextStorageDirection.forward, .backward].compactMap {
            tokenizer.rangeEnclosingPosition(place, with: .word, inDirection: .storage($0))
        }
        return words.first { word in
            rects(for: word).contains {
                $0.rect.insetBy(dx: -reach, dy: -reach).contains(point)
            }
        }
    }

    /// Returns whether a place in a word lies in the selection, together with a part of the word.
    ///
    /// The place between the selection and a word right beside it belongs to both.
    private func isSelected(_ place: UITextPosition, in word: UITextRange) -> Bool {
        guard let range = selectedTextRange, !range.isEmpty else {
            return false
        }
        return compare(range.start, to: place) != .orderedDescending
            && compare(place, to: range.end) != .orderedDescending
            && compare(range.start, to: word.end) == .orderedAscending
            && compare(word.start, to: range.end) == .orderedAscending
    }

    /// Shows the menu for the selection, which UIKit does only after its own gestures.
    func showEditMenu() {
        guard let selection = layout.selection, selection.start != selection.end else {
            return
        }
        layoutIfNeeded()
        let rect = visibleSelectionRect
        editMenu.presentEditMenu(
            with: UIEditMenuConfiguration(
                identifier: nil,
                sourcePoint: CGPoint(x: rect.midX, y: rect.midY)
            )
        )
    }

    /// The part of the screen with selected text.
    var visibleSelectionRect: CGRect {
        let visible = bounds.inset(by: adjustedContentInset)
        let rects = (shownSelection?.rects ?? []).map(\.rect).filter { $0.intersects(visible) }
        return rects.reduce(CGRect.null) { $0.union($1) }.intersection(visible)
    }

    /// Where the handles are, or `nil` without a selection.
    var handles: (start: CGRect, end: CGRect)? {
        guard let shownSelection, shownSelection.selection.start != shownSelection.selection.end,
            let start = shownSelection.rects.first(where: \.isStart),
            let end = shownSelection.rects.last(where: \.isEnd)
        else {
            return nil
        }
        return (start.edge(ofStart: true).rect, end.edge(ofStart: false).rect)
    }

    /// Returns whether a point lies where a finger takes a handle of the selection.
    func isAtHandle(_ point: CGPoint) -> Bool {
        guard let handles else {
            return false
        }
        return [handles.start, handles.end].contains {
            $0.insetBy(dx: -22, dy: -22).contains(point)
        }
    }

    package func touchedText(at point: CGPoint) -> TouchedText? {
        item(nearestTo: point).flatMap { place in
            layoutOfDocument(place.id)?.touchedText(
                at: local(point, in: place),
                scrolledBy: documentViews[place.id]?.cardOffsets ?? [:],
                item: place.id
            )
        }
    }

    package func point(on text: TouchedText) -> CGPoint? {
        guard let place = layout.place(of: text.item),
            let point = layoutOfDocument(text.item)?.point(on: text, keeping: selectedTexts)
        else {
            return nil
        }
        let origin = origin(of: place)
        return CGPoint(x: origin.x + point.x, y: origin.y + point.y)
    }

    func select(
        from first: CoreCollectionLayout.Position,
        to second: CoreCollectionLayout.Position
    ) {
        layout.select(from: first, to: second, in: sharedDocument(of: first, and: second))
        guard let selection = layout.selection else {
            return
        }
        for item in Set([selection.start.item, selection.end.item]) {
            keepWholeCharacters(in: item)
        }
    }

    /// Keeps the texts of the selection, or lets go of them once there is no selection and no gesture
    /// selects text.
    func keepSelectedTexts() {
        if layout.selection == nil, !isInTextInteraction {
            selectedTexts = nil
        } else if selectedTexts == nil {
            selectedTexts = SelectedTexts()
        }
    }

    /// Moves the ends of the selection in a document to the edges of their characters, and remembers
    /// the texts that hold them.
    ///
    /// The selection ends if the document no longer has one of the places.
    private func keepWholeCharacters(in item: UInt64) {
        guard let document = layoutOfDocument(item), let part = layout.selection(in: item),
            part.start != nil || part.end != nil
        else {
            return
        }
        guard let start = part.start ?? document.textStart, let end = part.end ?? document.textEnd,
            let range = document.characterAlignedRange(
                from: start,
                to: end,
                keeping: selectedTexts
            )
        else {
            layout.keepSelection(nil, in: item)
            return
        }
        let kept = CoreCollectionLayout.SelectedItem(
            id: item,
            start: part.start.map { _ in range.start },
            end: part.end.map { _ in range.end }
        )
        if kept != part {
            layout.keepSelection(kept, in: item)
        }
        keepSelectedTexts()
        if let selectedTexts {
            document.holdSelection(from: kept.start, to: kept.end, in: selectedTexts)
        }
    }

    /// Returns whether a document has laid out other text near the screen since UIKit got the
    /// rectangles of the selection.
    ///
    /// New text of a long paragraph changes the document twice, once when it arrives and once when it
    /// is laid out.
    private func showsOtherText(_ item: UInt64) -> Bool {
        guard let known = knownSelectionRects[item], let document = layoutOfDocument(item),
            let place = layout.place(of: item)
        else {
            return false
        }
        let origin = origin(of: place)
        let area = selectionArea.offsetBy(dx: -origin.x, dy: -origin.y)
        return document.hasOtherFragments(than: known, in: area)
    }

    /// Ends the selection if a document changed the text before an end of it, and otherwise keeps it
    /// on the same text.
    func keepSelection(afterChangeOf item: UInt64) {
        guard let part = layout.selection(in: item) else {
            return
        }
        if showsOtherText(item) {
            setNeedsSelectionLayout()
        }
        guard part.start != nil || part.end != nil, let document = layoutOfDocument(item) else {
            return
        }
        let kept = selectedTexts.flatMap {
            document.keptSelection(from: part.start, to: part.end, in: $0)
        }
        if kept != nil {
            keepWholeCharacters(in: item)
        } else {
            inputDelegate?.selectionWillChange(self)
            layout.keepSelection(nil, in: item)
            selectionDidChange()
            inputDelegate?.selectionDidChange(self)
        }
    }

    /// Ends the selection if one of its ends lies in the text of an item.
    func endSelection(in item: UInt64) {
        if let part = layout.selection(in: item), part.start != nil || part.end != nil {
            layout.keepSelection(nil, in: item)
        }
    }

    /// Takes a new selection for the display and forgets what belonged to the last one.
    func selectionDidChange() {
        keepSelectedTexts()
        noteSelection()
        setNeedsSelectionLayout()
    }

    var selectionDisplay: UITextSelectionDisplayInteraction? {
        interactions.lazy.compactMap { $0 as? UITextSelectionDisplayInteraction }.first
    }

    /// Puts the highlights and the handles where the selected text is now.
    ///
    /// `setNeedsSelectionUpdate()` of UIKit would do so in a later frame than the one that moves the
    /// text (iOS 27.2, 2026-12-29). While a gesture of UIKit selects text, only that gesture knows the
    /// new range, so the drawing waits for its end.
    func updateSelectionDisplay() {
        guard needsSelectionLayout || scrolledToOtherSelectedText, !isInTextInteraction else {
            return
        }
        needsSelectionLayout = false
        let selection = layout.selection
        let rects = selection.map(latestSelectionRects(of:)) ?? []
        if let shownSelection, shownSelection.selection == selection,
            shownSelection.rects.elementsEqual(rects, by: { $0.isSame(as: $1) })
        {
            drawHighlight()
            return
        }
        show(rects, of: selection)
        isUpdatingSelectionDisplay = true
        selectionDisplay?.layoutManagedSubviews()
        isUpdatingSelectionDisplay = false
        drawHighlight()
    }

    /// Highlights the rectangles of a selection.
    func show(
        _ rects: [CollectionSelectionRect],
        of selection: CoreCollectionLayout.Selection?
    ) {
        shownSelection = selection.map { ($0, rects) }
        drawHighlight()
    }

    /// Has each document highlight its part of the selection and covers the selected views of the app.
    private func drawHighlight() {
        let rects = Dictionary(grouping: shownSelection?.rects ?? [], by: \.item)
        let color = selectionDisplay?.highlightColor
        for (number, view) in documentViews {
            let parts = rects[number] ?? []
            view.selectionHighlightColor = parts.first?.color ?? color
            view.showHighlight(parts.compactMap(\.part))
        }
        for (number, view) in contentViews {
            let part = rects[number]?.first { !$0.rect.isEmpty }
            view.highlightColor = part.flatMap { $0.color ?? color }
        }
    }

    /// Whether a scroll brought selected text close to the screen, or took the last of it away, since
    /// UIKit got the rectangles of the selection.
    private var scrolledToOtherSelectedText: Bool {
        guard layout.selection != nil, !selectionArea.contains(bounds) else {
            return false
        }
        let area = areaNearScreen
        return !knownSelectionRects.isEmpty
            || layout.items(in: area.minY..<area.maxY).contains {
                layout.selection(in: $0.id) != nil
            }
    }

    /// Returns the selected text of all items, as far as the documents are parsed.
    ///
    /// A document of 40 KB or more that opens at once parses off the main actor and has no text before
    /// that.
    func copiedItems() -> CopiedItems {
        copiedItems(layout.selectedItems)
    }

    /// Returns the app's menu for the selected text, or `nil` for the menu of the system.
    func menuOfSelection(_ suggestedActions: [UIMenuElement]) -> UIMenu? {
        guard let editMenuProvider else {
            return nil
        }
        let parts = layout.selectedItems
        let copy = copiedItems(parts)
        guard copy.hasText else {
            return nil
        }
        return editMenuProvider(
            self,
            MarkdownSelection(copy),
            parts.compactMap { items[$0.id]?.id },
            suggestedActions
        )
    }

    /// Returns the text of all items in any range.
    func copiedItems(in selection: CoreCollectionLayout.Selection) -> CopiedItems {
        guard let first = index(of: selection.start.item),
            let last = index(of: selection.end.item), first <= last
        else {
            return CopiedItems()
        }
        return copiedItems(order[first...last].compactMap { layout.part(of: selection, in: $0) })
    }

    private func copiedItems(_ parts: [CoreCollectionLayout.SelectedItem]) -> CopiedItems {
        let copy = CopiedItems()
        for part in parts {
            append(part, to: copy)
        }
        return copy
    }

    /// The selected text of the first item that has some.
    var firstSelectedText: String {
        for part in layout.selectedItems {
            let copy = CopiedItems()
            append(part, to: copy)
            let text = copy.plainText
            if !text.isEmpty {
                return text
            }
        }
        return ""
    }

    private func append(_ part: CoreCollectionLayout.SelectedItem, to copy: CopiedItems) {
        switch items[part.id]?.content {
        case .document:
            if let document = layoutOfDocument(part.id) {
                copy.append(from: part.start, to: part.end, of: document)
            }
        case .view(_, _, let text): copy.append(text ?? "")
        case .text: break
        case nil: break
        }
    }

    /// Returns the selected text as HTML and as plain text, or `nil` when there is none.
    func copiedSelection() -> NSItemProvider? {
        copiedItems().itemProvider
    }

    /// The selected text of all items as Markdown.
    var selectedMarkdown: String {
        copiedItems().markdown
    }

    /// Copies the selected text to the general pasteboard, as HTML and as plain text.
    @_spi(UIKit) public override func copy(_ sender: Any?) {
        layoutIfNeeded()
        copiedItems().putOnPasteboard()
    }

    /// Selects the text of all items.
    @_spi(UIKit) public override func selectAll(_ sender: Any?) {
        inputDelegate?.selectionWillChange(self)
        layout.selectAll()
        selectionDidChange()
        inputDelegate?.selectionDidChange(self)
        Task {
            showEditMenu()
        }
    }
}

extension CGRect {
    /// Returns the rectangle without the parts to the left and to the right of another one.
    ///
    /// A selected line reaches to the end of the layout, which a narrower background does not hold.
    fileprivate func limited(toWidthOf other: CGRect) -> CGRect {
        let left = min(max(minX, other.minX), other.maxX)
        let right = max(left, min(maxX, other.maxX))
        return CGRect(x: left, y: minY, width: right - left, height: height)
    }
}
