package import UIKit

/// How the boxes of tasks react to a finger and to the pointer of an iPad.
extension MarkdownSurfaceView: UIGestureRecognizerDelegate {
    /// Returns the box of a task that reacts to a touch at a point of the view, or `nil` if there is
    /// none.
    func reactingTaskBox(at point: CGPoint) -> PlacedTaskBox? {
        taskResponder == nil ? nil : layout?.taskBox(at: point, scrolledBy: cardOffsets)
    }

    /// Remembers the link or the task that a finger lands on, for the tap that can follow.
    package func gestureRecognizer(
        _ gestureRecognizer: UIGestureRecognizer,
        shouldReceive touch: UITouch
    ) -> Bool {
        let point = touch.location(in: self)
        touchedLink = link(at: point)?.destination
        touchedTask = reactingTaskBox(at: point).flatMap {
            taskResponder?.task(markedAt: $0.markerStart, isChecked: $0.isChecked)
        }
        return true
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
