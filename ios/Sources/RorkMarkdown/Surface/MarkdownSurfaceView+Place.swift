import UIKit

/// How the view keeps the place of the reader in a scroll view when its document or its row changes.
extension MarkdownSurfaceView {
    /// Where a view was before a document in its cell grew, and how far it has scrolled for that.
    struct AnchorBeforeGrowth {
        let cellHeight: CGFloat
        let height: CGFloat
        let top: CGFloat
        var scrolledDistance: CGFloat = 0
    }

    /// Keeps the text on screen where it is while an animation gives the view a new width.
    ///
    /// The text is at its new place in the document at once, but the animation scrolls there from
    /// the old place. The view therefore starts the animation as far away from its place as the
    /// text moved. Without an animation, the call only moves the areas that the reader still sees. It
    /// also does if ``replaceAnimationsOfRows()`` slides the whole content.
    ///
    /// The text on screen changes its height too, so only one line of it can stay in place. For a
    /// reader at the end that is the last one, because the end stays at the bottom of the screen. If
    /// all of the content fitted on the screen, it was at the top, and the first line stays in place.
    ///
    /// - Parameter distance: The distance that the new width moved the text at the reader's place.
    func moveText(by distance: CGFloat) {
        guard distance != 0 else {
            return
        }
        latestPassArea?.origin.y += distance
        areaBeforeResize?.origin.y += distance
        guard !startsTurnAtScrollAnchor, !startsTurnAtEnd else {
            return
        }
        let center = center
        UIView.performWithoutAnimation {
            self.center.y -= distance
        }
        self.center = center
    }

    /// Whether UIKit is about to animate a collection view or a table view to a new width, and the view
    /// holds the line at the reader's place and does not scroll to the end.
    var startsTurnAtScrollAnchor: Bool {
        guard let list = scrollView, list.isListOrTable, list.startsWidthAnimation,
            let scrollAnchor, scrollAnchor.viewAtEarlierWidth === self, movesOffset
        else {
            return false
        }
        return !scrollAnchor.returnsToEnd(of: list, hasSelection: hasSelection(in: list))
    }

    /// Whether UIKit is about to animate a collection view to a new width for a reader at the end.
    var startsTurnAtEnd: Bool {
        (scrollView as? UICollectionView)?.startsWidthAnimation == true && keepsEndInPlace
            && scrollAnchor?.followedEndAtEarlierWidth == true
    }

    /// Whether an animation changes the size of the enclosing scroll view.
    var isScrollViewResizedByAnimation: Bool {
        guard let layer = scrollView?.layer else {
            return false
        }
        return Self.isAnimated(layer) { $0 == "bounds" || $0.hasPrefix("bounds.size") }
    }

    /// Whether an animation moves the view inside the enclosing scroll view.
    ///
    /// An animation of the scroll view itself, such as that of a page that slides in, moves the
    /// view and the visible area together.
    var isMovedByAnimation: Bool {
        var current: CALayer? = layer
        while let layer = current, layer !== scrollView?.layer {
            let isMoved = Self.isAnimated(layer) { keyPath in
                ["position", "bounds", "transform", "sublayerTransform"].contains {
                    keyPath.hasPrefix($0)
                }
            }
            if isMoved {
                return true
            }
            current = layer.superlayer
        }
        return false
    }

    /// Returns whether a layer has an animation of a property whose key path meets a condition.
    private static func isAnimated(
        _ layer: CALayer,
        where isIncluded: (String) -> Bool
    ) -> Bool {
        func includes(_ animation: CAAnimation) -> Bool {
            if let group = animation as? CAAnimationGroup {
                return group.animations?.contains(where: includes) ?? false
            }
            return (animation as? CAPropertyAnimation)?.keyPath.map(isIncluded) ?? false
        }
        return (layer.animationKeys() ?? []).compactMap(layer.animation(forKey:))
            .contains(where: includes)
    }

    /// Scrolls the enclosing scroll view as ``keepsVisibleContentInPlace`` describes, once the view
    /// has the document's height.
    ///
    /// Until the host gives the view its new height, the content below the view has not moved, so
    /// scrolling earlier would move the visible text for a frame. ``scrollsBeforeRowHasHeight(by:)`` is the
    /// exception, because the visible text is in this view then. A collection view that scrolled
    /// for the new height itself also has to take the height into its content first, because the
    /// end of the content is not known before.
    ///
    /// A cell can take the height later than its view, and the content later than the cell. If the
    /// reader follows the end, or if their place is still below it, the views then scroll again once
    /// the content has grown. They must not scroll again before, because a table view that inserts rows
    /// ignores the scroll and still asks for another layout pass. A hidden cell does not count, because
    /// the content may never grow for it.
    func performPendingScroll() {
        let hasHeight = hasDocumentHeight && scrollAnchor?.awaitsContentSize != true
        guard let shift = pendingShift, hasHeight || scrollsBeforeRowHasHeight(by: shift) else {
            return
        }
        pendingShift = nil
        if let scrollView, let scrollAnchor {
            let followsOtherView =
                scrollAnchor.keepsPlaceInTurn(of: scrollView)
                && scrollAnchor.movesWithTextOfOtherView(than: self)
            let distance = isInCellWithoutRow || followsOtherView ? 0 : shift
            scrollAnchor.scroll(
                scrollView,
                by: distance,
                hasSelection: hasSelection(in: scrollView)
            )
            anchorBeforeGrowth?.scrolledDistance += distance
            if scrollAnchor.followsEnd || scrollAnchor.isPlaceBelowEnd(of: scrollView),
                hasGrowthBeforeContent, enclosingCell?.isHidden != true, !isInCellWithoutRow
            {
                scrollAnchor.scrollsAfterContentGrows = true
            }
        }
    }

    /// Whether the host has given the view the height of its document, up to a pixel.
    ///
    /// In a row with a separator line, the view can also be taller than its document by
    /// ``separatorHeight``, up to a pixel.
    var hasDocumentHeight: Bool {
        let excess = bounds.height - intrinsicContentSize.height
        return [0, separatorHeight].contains {
            abs(excess - $0) <= 1.01 / max(1, traitCollection.displayScale)
        }
    }

    /// Whether the host has given the view at least the height that its document had after the latest layout
    /// pass.
    ///
    /// It is `false` in a cell that a collection view still prepares for a row.
    var hasTakenHeight: Bool {
        guard let heightAfterLatestPass, !isInCellWithoutRow || isInHeaderOrFooter else {
            return false
        }
        let missingHeight = heightAfterLatestPass - bounds.height
        return missingHeight <= 1.01 / max(1, traitCollection.displayScale)
    }

    /// The points that a table view adds to a row that sizes itself for its separator line, or 0 if it
    /// draws no lines.
    ///
    /// UIKit adds the line's height to the one that the content of the cell needs, and Auto Layout then
    /// gives all of it to the content. The line is one point high at every scale of the screen (iOS 26.5 and
    /// 27.2 simulators, 2026-12-30).
    ///
    /// The view cannot tell whether the app sets the height of the row instead. If its document then gets
    /// one point shorter, the view scrolls before the row has the new height, and the table view moves to
    /// its new end by itself.
    private var separatorHeight: CGFloat {
        guard let table = scrollView as? UITableView, table.separatorStyle != .none,
            enclosingCell is UITableViewCell
        else {
            return 0
        }
        return 1
    }

    /// Returns whether the view scrolls in a turn of a collection view or a table view before its row has
    /// the document's height.
    ///
    /// The place moves with the text of this document, also if the row centers the view until it has the
    /// height. UIKit does not always measure the row again in the frame of the new width (iOS 26.5 and 27.2
    /// simulators, 2026-12-30). A scroll in the next frame would be part of UIKit's animation, and the text
    /// would slide in from far away.
    private func scrollsBeforeRowHasHeight(by shift: CGFloat) -> Bool {
        guard let list = scrollView, list.isListOrTable, let scrollAnchor else {
            return false
        }
        return scrollAnchor.isInTurn && scrollAnchor.movesWithText(of: self)
            && scrollAnchor.reachesPlace(in: list, shift: shift)
    }

    /// Whether the view is in a cell that a collection view hides and keeps for another row, or that
    /// it prepares for a row and has not placed yet.
    ///
    /// Such a cell stays where its last row was. It can get the text of another row there, which
    /// moves no text that the reader sees.
    var isInCellWithoutRow: Bool {
        guard let list = scrollView as? UICollectionView, let cell = enclosingCell else {
            return false
        }
        guard !cell.isHidden, let cell = cell as? UICollectionViewCell else {
            return cell.isHidden
        }
        return list.indexPath(for: cell) == nil
    }

    /// Whether the view is in a cell that shows a row of a collection view.
    var isInRowOfList: Bool {
        scrollView is UICollectionView && enclosingCell is UICollectionViewCell
            && !isInCellWithoutRow
    }

    /// The points that the view has grown and the enclosing cell has not, or 0 if no cell holds the
    /// view.
    ///
    /// The view gets its new height before the cell does. Once the cell takes another height, the
    /// growth is over, so a later change of other content in the cell does not count.
    var growthBeforeCell: CGFloat {
        guard let anchorBeforeGrowth,
            enclosingCell?.bounds.height == anchorBeforeGrowth.cellHeight
        else {
            return 0
        }
        return bounds.height - anchorBeforeGrowth.height
    }

    /// Whether the view has another height than before a change of a document in its cell, and the content
    /// of the scroll view has not taken it yet.
    ///
    /// With Auto Layout, a table view gives a new height to the cell and to the view in one layout pass, and
    /// adds it to its content after that (iOS 26.5 and 27.2 simulators, 2026-12-30).
    private var hasGrowthBeforeContent: Bool {
        guard growthBeforeCell == 0 else {
            return true
        }
        guard let anchorBeforeGrowth, let table = scrollView as? UITableView else {
            return false
        }
        return bounds.height != anchorBeforeGrowth.height
            && table.contentSize.height == contentHeightBeforeChange
    }

    /// The distance that the view has scrolled for changes whose growth its cell has not taken yet.
    var distanceScrolledBeforeCell: CGFloat {
        growthBeforeCell == 0 ? 0 : anchorBeforeGrowth?.scrolledDistance ?? 0
    }

    /// Notes where the view is before a document in its cell grows.
    ///
    /// A collection view can give a cell the height of its next row before the app gives it the document of
    /// that row. The cell never takes another height then, so the growth of the view would count for as long as
    /// the cell shows the row. While a cell shows no row, its views therefore note nothing.
    func noteAnchorBeforeGrowth(in cell: UIView) {
        guard !isInCellWithoutRow else {
            anchorBeforeGrowth = nil
            return
        }
        guard bounds.height > 0, !isCenteredAtOtherWidth(in: cell) else {
            return
        }
        anchorBeforeGrowth = AnchorBeforeGrowth(
            cellHeight: cell.bounds.height,
            height: bounds.height,
            top: convert(CGPoint.zero, to: cell).y
        )
    }

    /// Returns whether a cell centers the view because a list has measured the cell for another width than the
    /// view has.
    ///
    /// The margins of a list can change with its width. The collection view then measures the row at the last
    /// width, but the view first gets a width in between, at which its document is taller. The cell centers it
    /// until the view gets the last width in the same layout pass (iOS 26.5 simulator, 2027-01-02).
    private func isCenteredAtOtherWidth(in cell: UIView) -> Bool {
        guard let scrollAnchor, scrollAnchor.isSettlingAtNewWidth, let positionAtAnchor,
            positionAtAnchor.cell === cell
        else {
            return false
        }
        let growth = bounds.height - positionAtAnchor.height
        let missingHeight = growth - (cell.bounds.height - positionAtAnchor.cellHeight)
        let top = convert(CGPoint.zero, to: cell).y
        return missingHeight != 0 && abs(positionAtAnchor.top - missingHeight / 2 - top) < 1
    }

    /// Forgets the place before a growth once the cell has taken another height, so that it does not
    /// count again if other content later gives the cell the height from before.
    func endGrowthOfCell() {
        if let anchorBeforeGrowth, enclosingCell?.bounds.height != anchorBeforeGrowth.cellHeight {
            self.anchorBeforeGrowth = nil
        }
    }

    /// The distance that the view will move down in its cell when the cell takes its height.
    ///
    /// A cell with a hosting configuration centers content that is taller than the cell, so the
    /// content first sticks out at both ends. The view then goes back to where it was before a
    /// document in the cell grew, or below that if a Markdown view above it grew. In a cell that
    /// keeps the content at the top, the view is already there.
    var moveWithCellHeight: CGFloat {
        guard let cell = enclosingCell, let scrollAnchor else {
            return 0
        }
        return scrollAnchor.growth(above: self, in: cell) - moveInCell
    }

    /// The distance that the view has moved down in its cell for a height that the cell has not taken
    /// yet.
    ///
    /// The height can be that of a document in the cell or of other content, such as a row of
    /// buttons.
    var moveInCell: CGFloat {
        guard let cell = enclosingCell else {
            return 0
        }
        let top = convert(CGPoint.zero, to: cell).y
        if let anchorBeforeGrowth, cell.bounds.height == anchorBeforeGrowth.cellHeight,
            scrollAnchor?.hasGrowth(in: cell) == true
        {
            return top - anchorBeforeGrowth.top
        }
        guard let positionAtAnchor, positionAtAnchor.cell === cell,
            positionAtAnchor.cellHeight == cell.bounds.height
        else {
            return 0
        }
        return top - positionAtAnchor.top
    }

    /// The cell of a collection view or a table view that holds the view, or a header or footer of a
    /// collection view that does.
    var enclosingCell: UIView? {
        var ancestor = superview
        while let view = ancestor, view !== scrollView {
            if view is UICollectionReusableView || view is UITableViewCell {
                return view
            }
            ancestor = view.superview
        }
        return nil
    }

    /// Scrolls to the reader's place in the next layout pass at the document's height.
    func returnToScrollAnchor() {
        pendingShift = pendingShift ?? 0
        setNeedsLayout()
    }

    /// Whether the document, the view or its row still has to take a height for the current width.
    var awaitsHeight: Bool {
        window != nil
            && (layout?.awaitsHeightsForWidth == true || pendingShift != nil
                || growthBeforeCell != 0 || isRowHeightCheckScheduled || isWaiting)
    }

    /// Whether the view sets the offset of the enclosing scroll view after a change of the
    /// document.
    var movesOffset: Bool {
        guard keepsVisibleContentInPlace, let scrollView, let scrollAnchor else {
            return false
        }
        return scrollAnchor.movesOffset(of: scrollView, hasSelection: hasSelection(in: scrollView))
    }

    /// Whether the end of the text stays in place at a new width instead of the text at the reader's
    /// place.
    var keepsEndInPlace: Bool {
        guard let scrollView, let scrollAnchor, scrollAnchor.filledScreenAtEarlierWidth else {
            return false
        }
        return scrollAnchor.returnsToEnd(
            of: scrollView,
            hasSelection: hasSelection(in: scrollView)
        )
    }

    /// Returns how far below the top of ``latestVisibleRect(of:)`` the reader's place lies.
    ///
    /// While the end of shorter content keeps the offset above the place, the anchor stays on the text at
    /// the place, so that changes move the place with that text. A scroll view that places the view itself
    /// knows the distance. The place also lies below ``barHeight``.
    private func scrollAnchorBelowTop(of layout: DocumentLayout) -> CGFloat {
        guard watchesScrollView else {
            return placeInScrollView
        }
        guard movesOffset, let scrollView, let scrollAnchor else {
            return barHeight
        }
        let distance = scrollAnchor.distanceBelowTarget(
            in: scrollView,
            shift: pendingShift ?? 0,
            growth: pendingShift == nil
                ? 0 : layout.height - (presentation?.height ?? layout.height),
            hasSelection: hasSelection(in: scrollView)
        )
        return distance + barHeight
    }

    /// The height of the bars that cover the top of the scroll view, or 0 in a stack that the view does not
    /// scroll.
    ///
    /// UIKit moves the offset by the change of the top inset when the phone turns, so the text below the
    /// bars stays where it is, and the text behind them does not.
    private var barHeight: CGFloat {
        guard watchesScrollView, let scrollView, let scrollAnchor,
            movesOffset || scrollView.isListOrTable
        else {
            return 0
        }
        return scrollAnchor.barHeightAbovePlace(in: scrollView)
    }

    /// Returns how showing ``layout`` in place of `oldDocument` moves the reader's place.
    ///
    /// If the place lies below `oldDocument`, the anchor of ``layout`` lies the same distance below
    /// it from then on, so that its later changes of height move the place too.
    ///
    /// - Parameter oldDocument: The document that the view showed.
    /// - Returns: The distance that the text below the view moves if the place lies below
    ///   `oldDocument`, and whether the place lay in the text of `oldDocument` and the reader saw it there.
    func anchorChange(
        replacing oldDocument: DocumentLayout
    ) -> (shift: CGFloat, removesAnchor: Bool) {
        guard keepsVisibleContentInPlace, let scrollView else {
            return (0, false)
        }
        let place = latestVisibleRect(of: oldDocument).minY + scrollAnchorBelowTop(of: oldDocument)
        guard place >= 0 else {
            return (0, false)
        }
        guard place >= oldDocument.height else {
            let offset = convert(CGPoint(x: 0, y: place), to: scrollView).y
            return (0, isInHeaderOrFooter || isTextInRow(at: offset))
        }
        guard let layout else {
            return (-oldDocument.height, false)
        }
        layout.anchor = layout.height + place - oldDocument.height
        layout.isAnchorFromNewWidth = false
        layout.anchorOwner = self
        return (layout.height - oldDocument.height, false)
    }

    /// Returns the distance from a line of the screen down to the document.
    ///
    /// A collection view hides the cells that it keeps for other rows, so a view in one of them has
    /// no distance.
    ///
    /// - Parameter distance: The distance from the document's anchor down to the line.
    /// - Returns: The distance, which is 0 if the line is in the document, or `nil` if the reader saw
    ///   none of the document at the line or below it.
    func distanceOfText(belowAnchor distance: CGFloat) -> CGFloat? {
        guard window != nil, let layout, layout.anchorOwner === self,
            layout.anchor + distance < layout.height, layout.anchor > -layout.visibleHeight,
            !isInHiddenView
        else {
            return nil
        }
        return max(0, -layout.anchor - distance)
    }

    /// Moves the document's anchor down to another line of the screen.
    func moveAnchor(by distance: CGFloat) {
        layout?.anchor += distance
    }

    /// Whether the view or a view that holds it is hidden.
    var isInHiddenView: Bool {
        sequence(first: self as UIView, next: \.superview).contains(where: \.isHidden)
    }

    /// Returns the distance from a content offset down to the first text of the document before the rows on
    /// screen got other heights.
    ///
    /// Text that the document got since its row took its height does not count, because the reader
    /// has not seen it yet.
    ///
    /// Text that does not belong to its row there, as ``isTextInRow(at:rowGrowth:)`` tells, does not count either.
    ///
    /// - Parameters:
    ///   - offset: The content offset before the change of the row.
    ///   - scrollView: The scroll view.
    ///   - change: What has changed in the row of the view before the content of the scroll view has.
    /// - Returns: The distance, or `nil` if the reader saw none of the document there or below.
    func distanceOfText(
        below offset: CGFloat,
        in scrollView: UIScrollView,
        change: ScrollAnchor.RowChange = .init()
    ) -> CGFloat? {
        let offset = offset + change.distance
        guard window != nil, ownsAnchor, !isInHiddenView,
            isTextInRow(at: offset, rowGrowth: change.growth)
        else {
            return nil
        }
        let top = topBeforeGrowth(in: scrollView, change: change)
        let bottom = top + heightBeforeGrowth(change: change)
        guard offset < bottom, top < offset + scrollView.bounds.height else {
            return nil
        }
        return max(0, top - offset)
    }

    /// Returns whether the text of the view and the row around it belong together at a content offset.
    ///
    /// A collection view can give a cell the frame of its next row before the app gives it the document of that
    /// row. The text is still that of the earlier row then, which the reader did not see there (iOS 26.5 and
    /// 27.2 simulators, 2027-01-01).
    ///
    /// A cell can also take a lower height before its content does, as it can when it comes on screen at a new
    /// width. The text then ends below the row for a moment and moves back into it. If the row ends above the
    /// offset, the text there is not its own.
    ///
    /// - Parameters:
    ///   - offset: The content offset.
    ///   - rowGrowth: The points by which the row has grown since the reader saw it there.
    /// - Returns: `true` if they do, or if no cell holds the view.
    private func isTextInRow(at offset: CGFloat, rowGrowth: CGFloat = 0) -> Bool {
        !isInCellWithoutRow && enclosingCell.map { $0.frame.maxY - rowGrowth > offset } ?? true
    }

    /// Whether the document's anchor is the one that this view set, and not that of another view
    /// that shows the same document.
    var ownsAnchor: Bool {
        layout?.anchorOwner === self
    }

    /// Sets the document's anchor to the text that was at a content offset before the rows on
    /// screen got other heights.
    ///
    /// - Parameters:
    ///   - offset: The content offset before the change of the row.
    ///   - scrollView: The scroll view.
    ///   - change: What has changed in the row of the view before the content of the scroll view has.
    func setAnchor(
        toOffset offset: CGFloat,
        in scrollView: UIScrollView,
        change: ScrollAnchor.RowChange
    ) {
        let shift = (pendingShift ?? 0) + distanceScrolledBeforeCell
        let place = offset + change.distance
        layout?.anchor = place - topBeforeGrowth(in: scrollView, change: change) + shift + barHeight
        layout?.isAnchorFromNewWidth = false
    }

    /// Returns the top of the view in the content of a scroll view before its cell got content of another
    /// height.
    private func topBeforeGrowth(
        in scrollView: UIScrollView,
        change: ScrollAnchor.RowChange
    ) -> CGFloat {
        let top = convert(CGPoint.zero, to: scrollView).y
        guard change.growth != 0, let anchorBeforeGrowth, let cell = enclosingCell else {
            return top - moveInCell
        }
        return top - (convert(CGPoint.zero, to: cell).y - anchorBeforeGrowth.top)
    }

    /// Returns the height of the view before its cell got content of another height.
    private func heightBeforeGrowth(change: ScrollAnchor.RowChange) -> CGFloat {
        guard change.growth != 0, let anchorBeforeGrowth else {
            return bounds.height - growthBeforeCell
        }
        return anchorBeforeGrowth.height
    }

    /// The content offset at which the document is where it was when the view last set its anchor.
    ///
    /// The scroll that the view still has to make is not part of the offset.
    func offsetOfScrollAnchor(in scrollView: UIScrollView) -> CGFloat {
        let place = (layout?.anchor ?? 0) - (pendingShift ?? 0)
        return convert(CGPoint(x: 0, y: place), to: scrollView).y
    }

    /// Moves the anchor to the reader's place after the reader takes hold of the scroll view.
    ///
    /// A view that rests has its anchor there already, and it shows nothing.
    func readerTookHold() {
        guard !isResting else {
            return
        }
        updateAnchor()
        setNeedsLayout()
    }

    func observeScrollView() {
        var ancestor = superview
        while let view = ancestor, !(view is UIScrollView) {
            ancestor = view.superview
        }
        let enclosing = ancestor as? UIScrollView
        guard enclosing !== scrollView || offsetObservation == nil else {
            return
        }
        if enclosing !== scrollView {
            pendingShift = nil
            anchorBeforeGrowth = nil
        }
        scrollView = enclosing
        hiddenLayerObservation = nil
        updateScrollAnchor()
        guard watchesScrollView else {
            return
        }
        watchScrollView()
    }

    /// Moves the document's anchor to the offset of the scroll view, and asks for a layout pass or, if
    /// the view stays off screen without one, only to be displayed.
    func takeOffset() {
        if !keepsVisibleContentInPlace || scrollAnchor?.isResizing != true {
            updateAnchor()
        }
        if staysOffScreen, scrollAnchor?.needsLayoutPass(of: self) != true {
            layer.setNeedsDisplay()
        } else {
            setNeedsLayout()
        }
    }

    /// Starts to watch the enclosing scroll view for scrolls and for changes of its content size.
    func watchScrollView() {
        contentSizeObservation = scrollView?.observe(\.contentSize, options: [.prior]) {
            [weak self] scrollView, change in
            let isPrior = change.isPrior
            MainActor.assumeIsolated {
                if isPrior {
                    self?.scrollAnchor?.takeUnobservedScroll(in: scrollView)
                    self?.endGrowthOfCell()
                }
                self?.scrollAnchor?.contentSizeChanges(in: scrollView, isPrior: isPrior)
                if !isPrior, let self {
                    self.scrollAnchor?.awaitsContentSize = false
                    if self.pendingShift != nil
                        || self.scrollAnchor?.movesWithText(of: self) == true
                    {
                        self.setNeedsLayout()
                    }
                }
            }
        }
        offsetObservation = scrollView?.observe(\.contentOffset, options: [.old, .new]) {
            [weak self] scrollView, change in
            let moves = change.oldValue?.y != change.newValue?.y
            MainActor.assumeIsolated {
                guard let self else {
                    return
                }
                self.scrollAnchor?.moveToEstimateOfPlace(in: scrollView)
                if moves {
                    self.scrollAnchor?.offsetDidMove(in: scrollView)
                }
                self.scrollAnchor?.updateRestingViews(in: scrollView)
                self.takeOffset()
            }
        }
    }

    /// Joins the reader's place of the enclosing scroll view if ``keepsVisibleContentInPlace`` is
    /// on, and leaves the place that the view shared before.
    func updateScrollAnchor() {
        scrollAnchor?.remove(self)
        guard keepsVisibleContentInPlace, let scrollView,
            !leavesEndToHost || !(scrollView is UITableView)
        else {
            if scrollView != nil {
                scrollAnchor?.hostTookScrolling()
            }
            scrollAnchor = nil
            return
        }
        let anchor = ScrollAnchor.shared(by: scrollView)
        anchor.leavesEndToHost = leavesEndToHost
        anchor.add(self, in: scrollView)
        scrollAnchor = anchor
    }

    /// Returns the heights of the document that the view shows when the enclosing scroll view shows
    /// the end of its content, or `nil` when it then shows none of the document.
    private func scrollEndArea(of layout: DocumentLayout) -> Range<CGFloat>? {
        guard let scrollView else {
            return nil
        }
        let viewport = scrollView.bounds
        let end = scrollView.contentSize.height + scrollView.adjustedContentInset.bottom
        let shown = scrollView.convert(
            CGRect(
                x: viewport.minX,
                y: end - viewport.height,
                width: viewport.width,
                height: viewport.height
            ),
            to: self
        )
        guard shown.minY < layout.height, shown.maxY > 0 else {
            return nil
        }
        return max(0, shown.minY)..<shown.maxY
    }

    /// Sets the document's anchor, visible height and scroll end area from the visible area.
    ///
    /// The anchor goes to the top of the part that will be visible once the view shows the latest
    /// layout and makes the scroll that it waits for. A change before the host resizes the view
    /// then keeps the text there in place. The method sets nothing between a new width of a
    /// collection view and the next layout pass, because the anchor is then the only record of the
    /// text at the reader's place. The anchor also stays while the place moves with that text.
    func updateAnchor() {
        guard let layout, window != nil else {
            return
        }
        if let scrollView, scrollAnchor?.isAtOtherWidth(than: scrollView) == true {
            return
        }
        setAnchor(of: layout)
        let visible = visibleRect()
        layout.visibleHeight = max(0, visible.height - barHeight)
        layout.scrollEndArea = scrollEndArea(of: layout)
    }

    /// Gives up the document's anchor if the view got another document while the enclosing list takes
    /// a new width.
    ///
    /// The list can give the cell to another row then. The anchor still tells where the reader was in
    /// the document of the earlier row, and the view sets no new one before the place has taken the
    /// width. Two views would claim the reader's place, and the place could move to the wrong row.
    func forgetAnchorAtOtherWidth() {
        if let scrollView, scrollAnchor?.isAtOtherWidth(than: scrollView) == true,
            layout?.anchorOwner === self
        {
            layout?.anchorOwner = nil
        }
    }

    /// Sets the document's anchor to the text at the reader's place, unless the place moves with
    /// that text or the view has only moved in its cell since it last set the anchor.
    ///
    /// A cell with a hosting configuration centers content that is taller than the cell. If the app
    /// adds a row of buttons below the document, the view therefore moves up until the cell takes
    /// its height in the same layout pass (iOS 26.5 and 27.2 simulators, 2026-12-25). The reader
    /// never sees that, so the text from before the move is still at the place.
    func setAnchor(of layout: DocumentLayout) {
        let isOwner = layout.anchorOwner === self
        layout.anchorOwner = self
        let position = positionInCell
        if isOwner, let position, let positionAtAnchor,
            position.differsOnlyInTop(from: positionAtAnchor)
                || enclosingCell.map(isCenteredAtOtherWidth) == true
        {
            return
        }
        positionAtAnchor = position
        guard scrollAnchor?.movesWithText(of: self) != true else {
            return
        }
        layout.anchor = latestVisibleRect(of: layout).minY + scrollAnchorBelowTop(of: layout)
        layout.isAnchorFromNewWidth = false
    }

    /// Where a view is in a cell of a collection view, and the offset of the collection view.
    struct PositionInCell {
        weak var cell: UIView?

        /// Whether the collection view has placed the cell in a row.
        ///
        /// Until then, the cell is centered at its estimated place. A long one reaches above the top of
        /// the screen there, which no reader sees.
        let hasRow: Bool
        let cellHeight: CGFloat
        let height: CGFloat
        let top: CGFloat
        let offset: CGFloat

        /// Returns whether the view has moved in its cell, but the cell still has its height and its
        /// row, and the collection view its offset.
        func differsOnlyInTop(from other: PositionInCell) -> Bool {
            cell === other.cell && hasRow == other.hasRow && cellHeight == other.cellHeight
                && offset == other.offset && top != other.top
        }
    }

    /// Where the view is in its cell, or `nil` if no cell of a collection view holds it or the cell
    /// has not given it a height yet.
    private var positionInCell: PositionInCell? {
        guard bounds.height > 0, let list = scrollView as? UICollectionView,
            let cell = enclosingCell
        else {
            return nil
        }
        return PositionInCell(
            cell: cell,
            hasRow: !isInCellWithoutRow,
            cellHeight: cell.bounds.height,
            height: bounds.height,
            top: convert(CGPoint.zero, to: cell).y,
            offset: list.contentOffset.y
        )
    }
}
