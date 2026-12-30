import UIKit

/// Moves the ends of the selection with a gesture of its own on the handles of UIKit.
///
/// UIKit moves an end only while the finger moves, and it scrolls no view but its own text views (iOS
/// 27.2, 2026-12-29). This gesture knows the place of the finger and the other end, so it also moves
/// the end when the content scrolls under a finger that rests at the edge of the view. It uses only
/// documented API, unlike a change of the state of the gesture of UIKit.
@MainActor
final class HandleDrag: NSObject {
    /// How close in points to an edge a finger scrolls the content.
    private static let reach: CGFloat = 60

    /// The speed in points per second at the edge and beyond it.
    private static let fullSpeed: CGFloat = 1_200

    private weak var scrollView: MarkdownScrollView?
    private let gesture = UIPanGestureRecognizer()

    /// The end of the selection that stays, the one that moves, and how far the finger is from the
    /// caret of that one.
    private var drag: (fixed: UITextPosition, moving: UITextPosition, grip: CGVector)?
    private var loupe: UITextLoupeSession?
    private var displayLink: CADisplayLink?
    private var latestFrame: CFTimeInterval = 0

    /// The touch that landed on a handle.
    private weak var touch: UITouch?

    /// Whether a finger moves an end of the selection.
    var isActive: Bool {
        drag != nil
    }

    init(_ scrollView: MarkdownScrollView) {
        self.scrollView = scrollView
        super.init()
        gesture.maximumNumberOfTouches = 1
        gesture.delegate = self
        gesture.addTarget(self, action: #selector(gestureDidChange))
        scrollView.addGestureRecognizer(gesture)
    }

    isolated deinit {
        displayLink?.invalidate()
    }

    /// Whether another gesture has to leave the touch on a handle to this one.
    ///
    /// UIKit has its own gesture for the handles, and which of the two came first changed from one
    /// touch to the next (iOS 27.2 simulator, 2026-12-29). Only a tap goes to UIKit.
    func keepsTouch(from other: UIGestureRecognizer) -> Bool {
        guard let touch, other !== gesture, !(other is UITapGestureRecognizer) else {
            return false
        }
        return [.began, .moved, .stationary].contains(touch.phase)
    }

    /// Stops watching the handles.
    func remove() {
        stop()
        gesture.view?.removeGestureRecognizer(gesture)
    }

    @objc private func gestureDidChange() {
        switch gesture.state {
        case .began: start()
        case .changed: moveEnd()
        case .ended:
            stop()
            scrollView?.showEditMenu()
        default: stop()
        }
        if isActive, displayLink == nil, speed != 0 {
            latestFrame = CACurrentMediaTime()
            let link = CADisplayLink(target: self, selector: #selector(scroll))
            link.add(to: .main, forMode: .common)
            displayLink = link
        }
    }

    private func start() {
        guard let scrollView, let range = scrollView.selectedTextRange,
            let handles = scrollView.handles
        else {
            return
        }
        let moved = gesture.translation(in: scrollView)
        let finger = gesture.location(in: scrollView)
        let touch = CGPoint(x: finger.x - moved.x, y: finger.y - moved.y)
        let movesStart = distance(touch, handles.start) < distance(touch, handles.end)
        let caret = movesStart ? handles.start : handles.end
        drag = (
            fixed: movesStart ? range.end : range.start,
            moving: movesStart ? range.start : range.end,
            grip: CGVector(dx: caret.midX - touch.x, dy: caret.midY - touch.y)
        )
        let handleViews = scrollView.selectionDisplay?.handleViews ?? []
        loupe = UITextLoupeSession.begin(
            at: CGPoint(x: caret.midX, y: caret.midY),
            fromSelectionWidgetView: movesStart ? handleViews.first : handleViews.last,
            in: scrollView
        )
        moveEnd()
    }

    private func distance(_ point: CGPoint, _ caret: CGRect) -> CGFloat {
        hypot(point.x - caret.midX, point.y - caret.midY)
    }

    /// Moves the end to the text under the finger.
    ///
    /// The drag ends when the text before the other end changed, because the selection has ended then.
    func moveEnd() {
        guard let scrollView, let drag else {
            return
        }
        guard scrollView.isEndOfSelection(drag.fixed) else {
            stop()
            return
        }
        let finger = gesture.location(in: scrollView)
        let point = CGPoint(x: finger.x + drag.grip.dx, y: finger.y + drag.grip.dy)
        guard let end = scrollView.closestPosition(to: point),
            scrollView.compare(end, to: drag.fixed) != .orderedSame
        else {
            return
        }
        if scrollView.compare(end, to: drag.moving) != .orderedSame {
            self.drag?.moving = end
            scrollView.moveSelection(from: drag.fixed, to: end)
        }
        let caret = scrollView.caretRect(for: end)
        loupe?.move(to: point, withCaretRect: caret, trackingCaret: true)
    }

    private func stop() {
        displayLink?.invalidate()
        displayLink = nil
        loupe?.invalidate()
        loupe = nil
        drag = nil
    }

    /// The speed for the place of the finger, which is negative at the top and 0 away from the edges.
    private var speed: CGFloat {
        guard let scrollView else {
            return 0
        }
        let visible = scrollView.bounds.inset(by: scrollView.adjustedContentInset)
        let y = gesture.location(in: scrollView).y
        let above = visible.minY + Self.reach - y
        let below = y - visible.maxY + Self.reach
        let depth = max(above, below, 0) / Self.reach
        return min(depth, 1) * Self.fullSpeed * (above > below ? -1 : 1)
    }

    @objc private func scroll(_ link: CADisplayLink) {
        guard let scrollView, speed != 0 else {
            displayLink?.invalidate()
            displayLink = nil
            return
        }
        let seconds = min(link.targetTimestamp - latestFrame, 0.05)
        latestFrame = link.targetTimestamp
        let insets = scrollView.adjustedContentInset
        let first = -insets.top
        let last = max(
            first,
            scrollView.contentSize.height + insets.bottom - scrollView.bounds.height
        )
        let offset = min(max(scrollView.contentOffset.y + speed * seconds, first), last)
        guard offset != scrollView.contentOffset.y else {
            return
        }
        scrollView.contentOffset.y = offset
        scrollView.layoutIfNeeded()
        moveEnd()
        scrollView.layoutIfNeeded()
    }
}

extension HandleDrag: UIGestureRecognizerDelegate {
    func gestureRecognizer(
        _ gestureRecognizer: UIGestureRecognizer,
        shouldReceive touch: UITouch
    ) -> Bool {
        guard let scrollView, scrollView.isAtHandle(touch.location(in: scrollView)) else {
            return false
        }
        self.touch = touch
        return true
    }
}
