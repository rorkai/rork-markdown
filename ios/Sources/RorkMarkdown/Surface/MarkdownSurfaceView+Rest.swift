import UIKit

/// How the view skips layout passes while it is far off screen or in a hidden cell.
extension MarkdownSurfaceView {
    /// Whether the view shows nothing in a hidden cell and does not watch the scroll view.
    ///
    /// A list can keep dozens of cells for other rows, and each of them took part in every step of a
    /// scroll otherwise. The view rests until its next layout pass. It takes one when the cell
    /// shows again, and also when its document or its size changes.
    var isResting: Bool {
        hiddenLayerObservation != nil
    }

    /// Updates the document's anchor and asks for a layout pass if the view moved after its latest
    /// one.
    package func updateAfterMove() {
        if needsLayoutAfterMove() {
            updateAnchor()
            setNeedsLayout()
        }
    }

    /// Returns whether the view needs a layout pass because it moved after its latest one.
    ///
    /// UIKit lays the view out when its own size changes, but not when a view around it moves. A
    /// cell that takes a new height in steps can move the view by more than a screen, for example.
    /// A view that is more than half a screen away from the visible area before and after a move
    /// needs no pass, and the move then only updates the document's anchor.
    ///
    /// While an animation shows the move, the reader still sees the part that was visible before,
    /// and a pass can drop text there that is not visible at the new place. The view then needs the
    /// pass only once the animation ends. The document's anchor takes the new place at once, because
    /// the document can change before that.
    ///
    /// A view that rests needs a pass only once it is no longer hidden. Until then, its anchor also
    /// follows a move that UIKit has not reported, such as a new origin of the scroll view's bounds.
    func needsLayoutAfterMove() -> Bool {
        guard !isResting else {
            followScrollAtRest()
            return !isInHiddenView
        }
        if areaBeforeResize != nil, !isScrollViewResizedByAnimation, !isMovedByAnimation {
            return true
        }
        let visible = visibleRect()
        guard let latestPassArea, visible != latestPassArea else {
            return false
        }
        guard isNear(latestPassArea) || isNear(visible) else {
            self.latestPassArea = visible
            if layout?.anchorOwner === self {
                updateAnchor()
            }
            return false
        }
        let shown = latestPassArea.intersection(bounds)
        guard !shown.isEmpty, !visible.contains(shown), isMovedByAnimation else {
            return true
        }
        if layout?.anchorOwner === self {
            updateAnchor()
        }
        return false
    }

    /// Whether the view shows nothing and is still too far from the visible area to show something
    /// after a scroll.
    ///
    /// Such a view needs no layout pass for the scroll. That holds for most cells that a list hides and
    /// keeps for other rows. A list can also give such a cell to a row in the same commit, so the view
    /// asks to be displayed, and ``display(_:)`` looks for a move once every view is laid out.
    var staysOffScreen: Bool {
        pendingShift == nil && isFarOffScreen
    }

    /// Whether the view shows nothing and is still too far from the visible area to show something
    /// after a scroll, although it can still have to scroll for a change of its document.
    private var isFarOffScreen: Bool {
        presentation == nil && !isNear(visibleRect())
            && scrollAnchor?.movesWithText(of: self) != true && !isScrollViewResizedByAnimation
    }

    /// Stops watching the scroll view if a hidden view holds this one and this one shows nothing.
    ///
    /// The views of one scroll view move the reader's place as they see it scroll, so the last one
    /// that watches it goes on. A scroll that waits for the document's height in the view does not
    /// keep the view from resting, because the view gets that height only in a layout pass.
    func restIfHidden() {
        guard offsetObservation != nil, isFarOffScreen,
            pendingShift == nil || !hasDocumentHeight,
            let hiddenView = sequence(first: self as UIView, next: \.superview).first(
                where: \.isHidden
            ),
            scrollAnchor?.isInTurn != true, scrollAnchor?.isWatched(byOtherThan: self) != false
        else {
            return
        }
        offsetObservation = nil
        contentSizeObservation = nil
        visibleTopAtRest = visibleRect().minY
        hiddenLayerObservation = hiddenView.layer.observe(\.isHidden) { [weak self] layer, _ in
            guard !layer.isHidden else {
                return
            }
            MainActor.assumeIsolated {
                self?.layer.setNeedsDisplay()
            }
        }
    }

    /// Watches the scroll view again if the view rested.
    func endRest() {
        guard isResting else {
            return
        }
        hiddenLayerObservation = nil
        watchScrollView()
        endGrowthOfCell()
        updateAnchor()
    }

    /// Moves the document's anchor with the scroll view while the view rests, so that a change of the
    /// document still reports how far it moved the text at the anchor.
    func followScrollAtRest() {
        let visibleTop = visibleRect().minY
        guard let scrollView, visibleTop != visibleTopAtRest,
            scrollAnchor?.isAtOtherWidth(than: scrollView) != true
        else {
            return
        }
        if let layout, layout.anchorOwner === self {
            layout.anchor += visibleTop - visibleTopAtRest
        }
        visibleTopAtRest = visibleTop
    }

    /// Returns whether a part of the view is at most half a screen away from a visible area.
    private func isNear(_ visible: CGRect) -> Bool {
        let shown = includingAreaBeforeResize(visible)
        return shown.insetBy(dx: 0, dy: -shown.height / 2).intersects(bounds)
    }
}
