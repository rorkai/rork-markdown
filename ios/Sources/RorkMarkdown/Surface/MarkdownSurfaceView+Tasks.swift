package import UIKit

/// How the boxes of tasks react to a finger and to the pointer of an iPad.
extension MarkdownSurfaceView: UIGestureRecognizerDelegate {
    /// Returns the box of a task that reacts to a touch at a point of the view, or `nil` if there is
    /// none.
    func reactingTaskBox(at point: CGPoint) -> PlacedTaskBox? {
        taskResponder == nil ? nil : layout?.taskBox(at: point, scrolledBy: cardOffsets)
    }

    /// Remembers the link or the task that a finger lands on, for the tap that can follow.
    ///
    /// A finger that lands on neither can still mean a link close beside it. A ``touchView`` asks each
    /// of its documents about every touch, also about one on a view beside them or over them. It gets
    /// those itself that land beside links and boxes, and those on a handle of the selection, which can
    /// lie over a link.
    package func gestureRecognizer(
        _ gestureRecognizer: UIGestureRecognizer,
        shouldReceive touch: UITouch
    ) -> Bool {
        let point = touch.location(in: self)
        let isOnTouchView = touchView != nil && touch.view === touchView
        let isOnDocument =
            isOnTouchView
            ? self.point(inside: point, with: nil) : touch.view?.isDescendant(of: self) == true
        guard touchView == nil || isOnDocument else {
            return false
        }
        let box = isOnTouchView ? nil : reactingTaskBox(at: point)
        touchedTask = box.flatMap {
            taskResponder?.task(markedAt: $0.markerStart, isChecked: $0.isChecked)
        }
        touchedLink = isOnTouchView ? nil : link(at: point)?.destination
        isBesideLink = false
        if touchedLink == nil, box == nil {
            touchedLink = link(beside: touch)?.destination
            isBesideLink = touchedLink != nil
        }
        return true
    }

    /// Returns the closest link that a finger opens from less than 5 points beside it, or `nil` if
    /// there is none.
    ///
    /// A text view opens its links from about as far away, and only for a finger and not for a
    /// pointer (iOS 27.2, 2027-01-01). A finger on a view of the app, such as an image, means that
    /// view. While text is selected, a tap beside a link ends the selection, as it does elsewhere. A
    /// view that opens no links leaves the tap to the views around it. At the edge of a row that
    /// closes, the link can be one that does not show anymore.
    private func link(beside touch: UITouch) -> PlacedLink? {
        let view: any UIView & UITextInput = touchView ?? self
        let point = touch.location(in: self)
        let reach: CGFloat = 5
        guard onOpenLink != nil, touch.type == .direct, touch.view === view,
            view.selectedTextRange?.isEmpty != false,
            shows(CGPoint(x: point.x, y: point.y + reach))
        else {
            return nil
        }
        return layout?.link(at: point, within: reach, scrolledBy: cardOffsets)
    }

    /// Returns whether the tap that opens a link waits until another gesture fails.
    ///
    /// Beside a link, a double tap selects the word there, as it does elsewhere in the text. The
    /// first of its taps therefore does not open the link yet. The single tap of the text interaction
    /// does not fail on such a tap, so the view does not wait for it.
    package func gestureRecognizer(
        _ gestureRecognizer: UIGestureRecognizer,
        shouldRequireFailureOf otherGestureRecognizer: UIGestureRecognizer
    ) -> Bool {
        isBesideLink && isTextGesture(otherGestureRecognizer)
            && !isSingleTap(otherGestureRecognizer)
    }

    private func isTextGesture(_ recognizer: UIGestureRecognizer) -> Bool {
        let interaction = touchView?.textInteraction ?? textInteraction
        return interaction?.gesturesForFailureRequirements.contains(recognizer) == true
    }

    private func isSingleTap(_ recognizer: UIGestureRecognizer) -> Bool {
        (recognizer as? UITapGestureRecognizer)?.numberOfTapsRequired == 1
    }

    /// Adds the view for the pointer while the boxes react, and removes it when they stop.
    func updateTaskPointerView() {
        if taskResponder == nil {
            taskPointerView?.removeFromSuperview()
            taskPointerView = nil
        } else if taskPointerView == nil {
            let view = TaskPointerView { [weak self] in self?.reactingTaskBox(at: $0) }
            view.frame = bounds
            view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            addSubview(view)
            taskPointerView = view
        }
    }
}

/// Makes the pointer of an iPad take the shape of the box that a click would reach.
///
/// UIKit asks only the last pointer interaction of a view (iPadOS 27.2, 2026-12-27), and the text
/// interaction adds one to the surface for the text cursor. The boxes therefore have theirs on this
/// view, which fills the surface. Only the pointer finds it, so touches and clicks reach the surface.
final class TaskPointerView: UIView, UIPointerInteractionDelegate {
    private let taskBox: @MainActor (_ point: CGPoint) -> PlacedTaskBox?

    /// The views on the box under the pointer.
    private var targets: [UIView] = []

    /// Creates the view.
    ///
    /// - Parameter taskBox: Returns the box that a click at a point of the surface reaches, or `nil`
    ///   for a point that belongs to no box.
    init(taskBox: @escaping @MainActor (_ point: CGPoint) -> PlacedTaskBox?) {
        self.taskBox = taskBox
        super.init(frame: .zero)
        addInteraction(UIPointerInteraction(delegate: self))
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("TaskPointerView is created in code only.")
    }

    override func point(inside point: CGPoint, with event: UIEvent?) -> Bool {
        event?.type == .hover && taskBox(point) != nil
    }

    func pointerInteraction(
        _ interaction: UIPointerInteraction,
        regionFor request: UIPointerRegionRequest,
        defaultRegion: UIPointerRegion
    ) -> UIPointerRegion? {
        taskBox(request.location).map { placed in
            UIPointerRegion(
                rect: placed.touchArea,
                identifier: PointerTarget(frame: placed.frame.insetBy(dx: -4, dy: -4))
            )
        }
    }

    /// Returns the shape of the pointer in the area of a box.
    ///
    /// The effect needs a view on the box, because the surface draws the box without one. Each area
    /// gets a view of its own, since the effect on the box before can still fade out.
    func pointerInteraction(
        _ interaction: UIPointerInteraction,
        styleFor region: UIPointerRegion
    ) -> UIPointerStyle? {
        guard let frame = (region.identifier as? PointerTarget)?.frame else {
            return nil
        }
        let target = UIView(frame: frame)
        addSubview(target)
        targets.append(target)
        return UIPointerStyle(
            effect: .highlight(UITargetedPreview(view: target)),
            shape: .roundedRect(frame)
        )
    }

    /// Removes the view on the box once the effect has faded out.
    func pointerInteraction(
        _ interaction: UIPointerInteraction,
        willExit region: UIPointerRegion,
        animator: any UIPointerInteractionAnimating
    ) {
        let earlier = targets
        targets = []
        animator.addCompletion { _ in
            earlier.forEach { $0.removeFromSuperview() }
        }
    }

    /// Names the area of a box by the frame that the pointer takes there.
    private struct PointerTarget: Hashable {
        let frame: CGRect

        func hash(into hasher: inout Hasher) {
            hasher.combine(frame.origin.x)
            hasher.combine(frame.origin.y)
        }
    }
}
