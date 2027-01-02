import UIKit

/// How the view tells a list or a table view that its row needs another height.
extension MarkdownSurfaceView {
    /// A comparison of the height of the view's row with the height that the content needs.
    struct RowHeightCheck {
        /// The requests that the view makes for one height of the document.
        ///
        /// A host can give a cell another height on purpose, so the view stops asking at some
        /// point. With a limit of three, some rows kept a wrong height while the scroll bar was
        /// dragged through long documents (iOS 27.2 simulator, 2026-12-26).
        static let mostRequests = 10

        /// The requests that the view makes in one frame before the check at the next one.
        ///
        /// UIKit ignores more than two anyway. Without a limit, a cell that tries another width in its
        /// layout pass would change the height of the document and bring the view to ask again, without an
        /// end.
        static let mostEarlyRequests = 2

        /// The largest difference that the view accepts between the heights, in points.
        ///
        /// A host can round the height of a cell to a whole point, which adds less than 1 point. A view that
        /// still has a height of 0 asks for its pixel all the same.
        static let largestDifference: CGFloat = 0.99

        /// Whether the view still has to compare the heights.
        var isPending = false

        /// Whether the document changed its height since the heights were last the same.
        ///
        /// It is also `false` once the view has asked a cell for that change without a comparison.
        var followsChange = false

        /// The height of the document at the latest check.
        var height: CGFloat?

        /// How often the view has asked the cell to measure its content again for ``height``.
        ///
        /// New text starts the count over, even if the document ends at the same height.
        var requests = 0

        /// Whether the row takes another height of the document until the next frame.
        ///
        /// It does after the view has asked the cell, and after SwiftUI has measured the document at a new height. A
        /// touch ends this, because a tap can change the height of the row too.
        var awaitsHeight = false

        /// The number of times that the view has begun to await a height.
        var awaitedHeights = 0

        /// The height at which SwiftUI has measured the view last, and the document that it had then.
        var heightForSwiftUI: (document: ObjectIdentifier, height: CGFloat)?

        /// The height of the document at the latest check or request.
        var latestHeight: CGFloat?

        /// How often the view has asked in this frame before the check at the next one.
        var earlyRequests = 0

        /// How often a check has found the row without the height that an earlier one asked for, since the
        /// row last had the height that its content needs.
        ///
        /// A document that grows in every frame counts for nothing, because its row can take each height
        /// and still be behind the next one.
        var ignoredRequests = 0

        /// Whether the list keeps the row at another height than its content needs, as a layout does
        /// that sets the heights itself.
        ///
        /// A list that takes the heights of its rows can still ignore a request or two.
        var isIgnored: Bool { ignoredRequests > 2 }
    }

    /// Whether the row is about to take another height without a new change of the document.
    ///
    /// It is `false` if the list keeps ignoring the view, and in a cell that the list keeps for another row.
    var awaitsRowHeight: Bool {
        rowHeightCheck.awaitsHeight && !rowHeightCheck.isIgnored && enclosingCell?.isHidden == false
            && (!isInCellWithoutRow || isInHeaderOrFooter)
    }

    /// Notes the height at which SwiftUI has measured the view, because its row takes that height next.
    ///
    /// The first height counts too. SwiftUI can have sized the row with another view for the same content, before
    /// the document had its lines. A height at another width than the one of the document does not count, because
    /// SwiftUI also tries widths that it does not use.
    func noteHeightForSwiftUI(_ height: CGFloat, atWidth width: CGFloat) {
        guard let layout, layout.width == width, !listKeepsRowHeights else {
            return
        }
        let measured = (ObjectIdentifier(layout), height)
        if rowHeightCheck.heightForSwiftUI.map({ $0 != measured }) ?? true {
            awaitHeightUntilNextFrame()
        }
        rowHeightCheck.heightForSwiftUI = measured
    }

    /// Notes that the row takes another height until the next frame.
    private func awaitHeightUntilNextFrame() {
        rowHeightCheck.awaitsHeight = true
        rowHeightCheck.awaitedHeights += 1
        let count = rowHeightCheck.awaitedHeights
        NextFrame.main.schedule { [weak self] in
            if self?.rowHeightCheck.awaitedHeights == count {
                self?.rowHeightCheck.awaitsHeight = false
            }
        }
    }

    /// Compares the height of the row with the height that the content needs at the next frame, and
    /// makes the cell measure its content again if they differ.
    ///
    /// SwiftUI asks its cell to do that too, but the list can ignore the request. UIKit measures
    /// the cells of a list again at most twice between two commits and ignores every further
    /// request (iOS 26.5 and 27.2 simulators, 2026-12-26). A jump can use up both, because the
    /// documents that it shows get their exact heights in steps. In a cell with Auto Layout, or in
    /// a cell whose view has the exact height from the start, nothing else asks. The row would keep
    /// the earlier height in all of these cases.
    ///
    /// The list can ignore the request of the view for the same reason, so the view compares the
    /// heights again at the frame after each request.
    func checkRowHeightAtNextFrame() {
        guard !isRowHeightCheckScheduled, window != nil, let layout, enclosingCell != nil,
            !listKeepsRowHeights
        else {
            return
        }
        isRowHeightCheckScheduled = true
        layout.nextFrame { [weak self] in
            self?.isRowHeightCheckScheduled = false
            self?.checkRowHeight()
        }
    }

    /// Makes the enclosing cell measure its content again if the row has another height than the
    /// content.
    ///
    /// The check waits for a later layout pass while the cell has no row yet. It also waits while
    /// the row is under the status bar. UIKit adds the safe area to the margins there, so the
    /// height depends on the place of the row. If the document changed its height, the view asks
    /// the cell once without a comparison. It also asks a header or a footer of a collection view
    /// once, because the height that the list gives it is not known.
    private func checkRowHeight() {
        rowHeightCheck.earlyRequests = 0
        let isInHeaderOrFooter = isInHeaderOrFooter
        guard rowHeightCheck.isPending, window != nil, let cell = enclosingCell,
            isInHeaderOrFooter || !isInCellWithoutRow
        else {
            return
        }
        let height = intrinsicContentSize.height
        rowHeightCheck.latestHeight = height
        if height != rowHeightCheck.height {
            rowHeightCheck.height = height
            rowHeightCheck.requests = 0
        }
        guard rowHeightCheck.requests < RowHeightCheck.mostRequests else {
            rowHeightCheck.isPending = false
            return
        }
        let isUnderBar = cell.safeAreaInsets.top != 0 || cell.safeAreaInsets.bottom != 0
        guard !isUnderBar, let missingHeight = missingHeight(of: cell) else {
            let asks =
                rowHeightCheck.followsChange || isInHeaderOrFooter && rowHeightCheck.requests == 0
            rowHeightCheck.isPending = isUnderBar
            rowHeightCheck.followsChange = false
            if asks {
                rowHeightCheck.requests += 1
                measureAgain(cell)
            }
            return
        }
        let awaitsFirstPixel = bounds.height == 0 && missingHeight > 0
        guard abs(missingHeight) > RowHeightCheck.largestDifference || awaitsFirstPixel else {
            rowHeightCheck.isPending = false
            rowHeightCheck.followsChange = false
            rowHeightCheck.ignoredRequests = 0
            return
        }
        rowHeightCheck.ignoredRequests += rowHeightCheck.requests > 0 ? 1 : 0
        rowHeightCheck.requests += 1
        measureAgain(cell)
        checkRowHeightAtNextFrame()
    }

    /// Gives the row the new height of the document without an animation of UIKit, if it has another one.
    ///
    /// The text shows its new lines at once. If UIKit animated the height of the row, the row below would
    /// cover them meanwhile. A cell with a hosting configuration also keeps its content in the middle, so
    /// the text would jump up and slide back. SwiftUI tells the cell about the new height later, and by
    /// then UIKit has the request of the view.
    ///
    /// An app that changes something else in the row in the same update gets that at once too, because
    /// UIKit measures the cell as a whole.
    func giveRowItsHeightAtOnce() {
        let height = intrinsicContentSize.height
        guard height != rowHeightCheck.latestHeight, window != nil, !hasDocumentHeight,
            let cell = enclosingCell, cell !== Self.measuredCell, !listKeepsRowHeights,
            !isReaderAboveEndInTurn
        else {
            return
        }
        noteRowsBeforeNewHeight()
        guard !rowHeightCheck.isIgnored,
            rowHeightCheck.earlyRequests < RowHeightCheck.mostEarlyRequests,
            isInHeaderOrFooter || !isInCellWithoutRow
        else {
            return
        }
        rowHeightCheck.latestHeight = height
        rowHeightCheck.earlyRequests += 1
        rowHeightCheck.isPending = true
        measureAgain(cell)
        checkRowHeightAtNextFrame()
    }

    /// Makes a cell measure its content again, and its row take the new height without an animation of
    /// UIKit.
    ///
    /// UIKit animates the height unless animations are off at the first request in a commit (iOS 26.5 and
    /// 27.2 simulators, 2027-01-01). An animation that runs around the call stays, such as that of a turn
    /// of the phone.
    ///
    /// If the list ignores the view, the request stays as SwiftUI makes it. UIKit then takes both for one,
    /// and a layout that sets the heights itself has to answer only once. The request also stays as it is
    /// while ``isReaderAboveEndInTurn`` is `true`.
    private func measureAgain(_ cell: UIView) {
        let cellAround = Self.measuredCell
        Self.measuredCell = cell
        defer { Self.measuredCell = cellAround }
        awaitHeightUntilNextFrame()
        let isAnimated = UIView.areAnimationsEnabled && UIView.inheritedAnimationDuration > 0
        guard !isAnimated, !rowHeightCheck.isIgnored, !isReaderAboveEndInTurn else {
            cell.invalidateIntrinsicContentSize()
            return
        }
        noteRowsBeforeNewHeight()
        UIView.performWithoutAnimation {
            cell.invalidateIntrinsicContentSize()
        }
    }

    /// Whether the scroll view turns while the reader is above its end.
    ///
    /// The list then moves the offset for each row that takes a height, and the place tells these moves by the
    /// frames of the cells. Without an animation, the cells would already have their new frames by then.
    private var isReaderAboveEndInTurn: Bool {
        guard let scrollView, let scrollAnchor else {
            return false
        }
        return scrollAnchor.takesWidth(of: scrollView) && !scrollAnchor.followsEnd
    }

    /// Notes the rows on screen before the row of the view takes a new height, unless the scroll view turns.
    ///
    /// SwiftUI can ask for the height without an animation too, so the view notes the rows even if it does not
    /// ask itself. In a turn, a list can move for one row after another while its cells still have their
    /// earlier frames, and the place compares the layout with those.
    private func noteRowsBeforeNewHeight() {
        if let scrollView, let scrollAnchor, !scrollAnchor.takesWidth(of: scrollView) {
            scrollAnchor.noteRowsBeforeNewHeights(in: scrollView)
        }
    }

    /// Whether the enclosing list ignores every request of a cell to measure its content again.
    private var listKeepsRowHeights: Bool {
        switch scrollView {
        case let list as UICollectionView:
            list.selfSizingInvalidation == .disabled
        case let table as UITableView:
            table.selfSizingInvalidation == .disabled
        default:
            false
        }
    }

    /// Whether a collection view shows the view in a header or a footer.
    ///
    /// The lookup of headers and footers also finds the cells of rows (iOS 27.2 simulator,
    /// 2026-12-26).
    var isInHeaderOrFooter: Bool {
        guard let list = scrollView as? UICollectionView,
            let view = enclosingCell as? UICollectionReusableView
        else {
            return false
        }
        let row = (view as? UICollectionViewCell).flatMap(list.indexPath(for:))
        return row == nil && list.indexPath(forSupplementaryView: view) != nil
    }

    /// Returns the points that the list would add to the height of a row if it measured the cell
    /// again, or `nil` if that is not known.
    ///
    /// A collection view asks its cell for its preferred attributes, and a subclass can return
    /// another height there than the one that its content needs.
    ///
    /// If the cell leaves the document at the width of another attempt, the view lays the cell out
    /// again. The next measurement of the list then starts at the width of the row. The view also
    /// takes another layout pass, which starts a check if the document has kept another height.
    private func missingHeight(of cell: UIView) -> CGFloat? {
        let earlierHeight = intrinsicContentSize.height
        let cellAround = Self.measuredCell
        Self.measuredCell = cell
        defer {
            if intrinsicContentSize.height != earlierHeight {
                cell.layoutIfNeeded()
                setNeedsLayout()
            }
            Self.measuredCell = cellAround
        }
        if let list = scrollView as? UICollectionView {
            guard let cell = cell as? UICollectionViewCell, let path = list.indexPath(for: cell),
                let attributes = list.layoutAttributesForItem(at: path)?.copy()
                    as? UICollectionViewLayoutAttributes
            else {
                return nil
            }
            let height = attributes.size.height
            return cell.preferredLayoutAttributesFitting(attributes).size.height - height
        }
        let height = cell.bounds.height
        let neededHeight = cell.systemLayoutSizeFitting(
            CGSize(width: cell.bounds.width, height: UIView.layoutFittingCompressedSize.height),
            withHorizontalFittingPriority: .required,
            verticalFittingPriority: .fittingSizeLevel
        ).height
        return neededHeight > 0 ? neededHeight - height : nil
    }

    /// Shows the rows of a collection view at their new places at once after a new width, and slides
    /// the whole content there instead.
    ///
    /// UIKit animates the place and the height of each row, but the text in a row takes its new
    /// lines at once. The rows would then run over each other, and the line at the reader's place
    /// would leave it. SwiftUI animates only a part of what UIKit does, and a row that gets its height
    /// in steps gets another animation on another curve for each step. The line would start up to 140
    /// points from its place and then slide back (iOS 26.5 and 27.2 simulators, 2026-12-27).
    ///
    /// So the view removes the vertical part of these animations. The text then moves as one piece,
    /// and one animation of the content offset moves it. For a reader at the end, that is the last
    /// line, which stays at the bottom of the screen. For any other reader, it is the line at their
    /// place, which starts where it was. If its new place is another one, it slides there.
    ///
    /// The list can scroll to that place only a frame later if the row or the content is still too short for
    /// it. The slide that already runs takes the new distance once the view has scrolled there, and not
    /// before, because another view can move the list too. Heights that become exact later get no animation
    /// at all, because the text at the reader's place does not move then.
    ///
    /// The method does nothing if the app scrolls in the turn, because the content then moves away
    /// from the line.
    func replaceAnimationsOfRows() {
        guard let list = scrollView, list.isListOrTable, let layout, let scrollAnchor else {
            return
        }
        scrollAnchor.returnToPlaceInRowOfTable(list)
        let line = convert(CGPoint(x: 0, y: layout.anchor), to: list).y
        let distance = line - list.contentOffset.y - scrollAnchor.distanceAtEarlierWidth
        if startsTurnAtScrollAnchor {
            scrollAnchor.endVerticalMoves(in: list)
            list.slideContent(by: distance)
        } else if startsTurnAtEnd, let list = list as? UICollectionView {
            scrollAnchor.endVerticalMoves(in: list)
            scrollAnchor.slideToEnd(of: list)
        } else if takesHeightsAtOnce, !list.startsWidthAnimation, movesOffset {
            scrollAnchor.endVerticalMoves(in: list)
        }
        if !list.startsWidthAnimation, scrollAnchor.isInTurn, pendingShift == nil,
            scrollAnchor.viewAtEarlierWidth === self, scrollAnchor.movesWithText(of: self)
        {
            list.changeSlide(to: distance)
        }
        takesHeightsAtOnce =
            takesHeightsAtOnce && (layout.isHeightEstimated || rowHeightCheck.isPending)
    }

    /// Whether the view is in a collection view that takes a new width or that UIKit animates to one, or
    /// in a table view that keeps a line of a document in place in such a turn.
    ///
    /// The first width of a view in a row that the app adds is no new width of the list.
    var listTakesNewWidth: Bool {
        guard let list = scrollView, list.isListOrTable, let scrollAnchor,
            !(list is UITableView) || scrollAnchor.keepsPlaceInTurn(of: list)
        else {
            return false
        }
        return list.animatesWidth || scrollAnchor.isSettlingAtNewWidth
    }

    /// Removes the vertical part of the new animations of the view and of the views around it.
    func endVerticalMoves(in list: UIScrollView) {
        endGrowthFromNothing()
        for layer in sequence(first: layer, next: \.superlayer).prefix(while: { $0 !== list.layer })
        {
            layer.endVerticalMoves(of: ["position", "bounds.size"])
        }
    }

    /// Makes the document keep the heights of its blocks off screen while UIKit animates the
    /// enclosing collection view to a larger width.
    ///
    /// Without that, a long document takes its whole new height in the animation. If the content
    /// gets shorter by more than a screen, the collection view drops the rows below the reader. It
    /// puts them at their new places at once, while the offset still has thousands of points to go.
    /// Part of the screen then stays blank for most of the animation (iOS 26.5 and 27.2 simulators,
    /// 2026-12-26). At a smaller width, the content gets longer and the screen stays filled.
    ///
    /// The heights follow in ``updateHeightsOffScreen()`` once the animation has ended, or before that
    /// if the view leaves its window.
    ///
    /// The document takes all its heights at once if ``keepsVisibleContentInPlace`` is off. The host
    /// then sets the content offset by the heights that it finds during the animation.
    package func keepHeightsOffScreenDuringWidthAnimation() {
        if window != nil, keepsVisibleContentInPlace,
            let list = scrollView as? UICollectionView, list.animatesToLargerWidth
        {
            layout?.keepHeightsOffScreen()
        }
    }

    /// Whether the document still keeps heights off screen, although the animation has ended.
    var canUpdateHeightsOffScreen: Bool {
        layout?.keepsHeightsOffScreen == true && scrollView?.animatesWidth != true
    }

    /// Gives the blocks of the document off screen the heights that they waited with, and the row
    /// its new height without an animation.
    ///
    /// UIKit animates the new height of a row unless animations are off when the cell is first told
    /// to measure its content again (iOS 27.2 simulator, 2026-12-26). SwiftUI tells the cell later,
    /// so the view does it here.
    func updateHeightsOffScreen() {
        if let scrollView {
            scrollAnchor?.startMovingWithVisibleText(in: scrollView)
            scrollAnchor?.noteRowsBeforeNewHeights(in: scrollView)
        }
        UIView.performWithoutAnimation {
            enclosingCell?.invalidateIntrinsicContentSize()
            layout?.updateHeightsOffScreen()
        }
    }
}
