import CRorkMarkdown
package import CoreGraphics

/// The place of a task's box beside the text of its item, which a reader can tap.
package struct TaskBox: Equatable, Sendable {
    /// The shortest side of the area that a touch needs, as Apple's Human Interface Guidelines
    /// recommend it for a control on iOS (2026-12-26).
    package static let shortestTouchSide: CGFloat = 44

    /// The UTF-16 offset in the source text where the task's marker starts, such as `[ ]`.
    package var markerStart: Int

    /// Whether the box has a check mark.
    package var isChecked: Bool

    /// The frame of the box, in the coordinates of its fragment.
    package var frame: CGRect

    /// The index of the line that starts with the box.
    package var line: Int

    /// The left edge of the item's text, or its right edge in a paragraph that runs right to left.
    package var textEdge: CGFloat

    /// Whether the box's paragraph runs right to left, so that the box lies right of its text.
    package var isRightToLeft: Bool

    /// The area in which a touch can mean the box, in the coordinates of its fragment.
    ///
    /// It ends where the text of the item starts, so it can reach past the edge of the document on
    /// the other side of the box. The areas of close boxes overlap, and text can lie in them.
    package var touchArea: CGRect {
        let far = isRightToLeft ? frame.maxX - textEdge : textEdge - frame.minX
        let width = max(Self.shortestTouchSide, far)
        let height = max(Self.shortestTouchSide, frame.height)
        return CGRect(
            x: isRightToLeft ? textEdge : textEdge - width,
            y: frame.midY - height / 2,
            width: width,
            height: height
        )
    }

    /// The place that the line keeps for the box, from the box to the text of the item.
    fileprivate var place: Range<CGFloat> {
        isRightToLeft ? textEdge..<max(textEdge, frame.maxX) : min(frame.minX, textEdge)..<textEdge
    }

    /// Returns the distance from a point to the closest point of the box, which is 0 inside it.
    package func distance(to point: CGPoint) -> CGFloat {
        let x = max(frame.minX - point.x, 0, point.x - frame.maxX)
        let y = max(frame.minY - point.y, 0, point.y - frame.maxY)
        return hypot(x, y)
    }
}

extension RmdListMarker {
    /// Whether the marker is the box of a task and not a bullet.
    var isTask: Bool {
        kind == RMD_LIST_MARKER_TASK || kind == RMD_LIST_MARKER_COMPLETED_TASK
    }
}

extension LayoutFragment {
    /// Returns whether a point lies on text.
    ///
    /// - Parameter point: The point in the fragment's coordinates.
    /// - Returns: `true` on the text of a line and on the number or the bullet of an item, but
    ///   `false` on the place that a line keeps for the box of a task.
    package func hasText(at point: CGPoint) -> Bool {
        lines.indices.contains { index in
            let bounds = lines[index].bounds
            return bounds.minY <= point.y && point.y < bounds.maxY
                && bounds.minX <= point.x && point.x < bounds.maxX
                && !taskBoxes.contains { $0.line == index && $0.place.contains(point.x) }
        }
    }
}
