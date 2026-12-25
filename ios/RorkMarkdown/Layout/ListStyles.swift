package import UIKit

/// The look of a list at one level.
package struct ListLevelStyle: Equatable, Sendable {
    /// The least distance in points that the list moves its text from the leading edge of the text
    /// around it, or `nil` for the room of any number with two digits.
    ///
    /// An item moves its text further when its marker and ``markerSpacing`` need the room. The
    /// numbers of an ordered list always need the room of the widest one with two digits, or with
    /// as many digits as the last one has, as ``ListMarkers`` finds it.
    package var indent: CGFloat?

    /// The space in points between a marker and the text of its item, which is at least one point.
    package var markerSpacing: CGFloat

    /// The color of bullets and numbers.
    package var markerColor: UIColor

    package var taskBox: TaskBoxStyle

    /// The width of a disc in points, or `nil` for the size and the place of the font's own bullet.
    package var bulletSize: CGFloat?

    /// The space in points between the items of a loose list and between the blocks of its items, or
    /// `nil` for ``LayoutStyle/paragraphSpacing``.
    package var paragraphSpacing: CGFloat?

    /// Creates the look of a list whose bullets are those of the font.
    package init(
        indent: CGFloat? = nil,
        markerSpacing: CGFloat,
        markerColor: UIColor,
        taskBox: TaskBoxStyle
    ) {
        self.indent = indent
        self.markerSpacing = markerSpacing
        self.markerColor = markerColor
        self.taskBox = taskBox
    }

    /// Returns the marker that a span of the list's text draws as a shape.
    ///
    /// The marker starts at the left edge of the tab or the character that holds it, or ends at the
    /// right edge in a paragraph that runs right to left.
    ///
    /// - Parameters:
    ///   - span: The marker.
    ///   - character: The left and right edges of the tab or the character that holds the marker,
    ///     in the block's coordinates.
    ///   - baseline: The line's baseline, in the block's coordinates.
    ///   - line: The index of the marker's line.
    ///   - isRightToLeft: Whether the line's paragraph runs right to left.
    /// - Returns: The marker, in the block's coordinates.
    func marker(
        _ span: ListMarkerSpan,
        at character: ClosedRange<CGFloat>,
        baseline: CGFloat,
        line: Int,
        isRightToLeft: Bool
    ) -> ListMarker {
        switch span.kind {
        case let .taskBox(isChecked):
            let frame = taskBox.frame(
                onTab: character,
                baseline: baseline,
                font: span.font,
                isRightToLeft: isRightToLeft
            )
            return ListMarker(
                frame: frame,
                line: line,
                rectangles: taskBox.rectangles(in: frame, isChecked: isChecked)
            )
        case let .bullet(bullet, bounds):
            let frame = CGRect(
                x: isRightToLeft
                    ? character.upperBound - bounds.maxX : character.lowerBound + bounds.minX,
                y: baseline - bounds.maxY,
                width: bounds.width,
                height: bounds.height
            )
            let shape = TextRectangle(kind: .bullet(bullet), frame: frame, color: markerColor)
            return ListMarker(frame: frame, line: line, rectangles: frame.isEmpty ? [] : [shape])
        }
    }

    /// Returns the heights of the marker that ``marker(_:at:baseline:line:isRightToLeft:)`` gives
    /// for a span.
    ///
    /// - Parameter span: The marker.
    /// - Returns: How far the marker reaches above the baseline, its height, and whether its top
    ///   then moves to the nearest whole point.
    func heights(
        of span: ListMarkerSpan
    ) -> (ascent: CGFloat, height: CGFloat, isAligned: Bool) {
        switch span.kind {
        case .taskBox: (taskBox.ascent(besideTextIn: span.font), taskBox.side, true)
        case let .bullet(_, bounds): (bounds.maxY, bounds.height, false)
        }
    }
}

/// The looks of bulleted and of ordered lists at each level.
package struct ListStyles: Equatable, Sendable {
    /// The number of levels with a look of their own.
    ///
    /// A deeper list has the look of the last of them.
    package static let levelCount = 10

    private var bulleted: [ListLevelStyle]
    private var ordered: [ListLevelStyle]

    /// Creates the same look for every list.
    package init(repeating style: ListLevelStyle) {
        bulleted = Array(repeating: style, count: Self.levelCount)
        ordered = bulleted
    }

    /// The look of a list.
    ///
    /// - Parameters:
    ///   - level: The level of the list, which is 1 for a list in no other list.
    ///   - isOrdered: Whether the list numbers its items.
    package subscript(level level: Int, isOrdered isOrdered: Bool) -> ListLevelStyle {
        get {
            (isOrdered ? ordered : bulleted)[Self.index(ofLevel: level)]
        }
        set {
            if isOrdered {
                ordered[Self.index(ofLevel: level)] = newValue
            } else {
                bulleted[Self.index(ofLevel: level)] = newValue
            }
        }
    }

    /// Changes the look of the lists of both kinds at every level.
    package mutating func updateEach(_ change: (inout ListLevelStyle) -> Void) {
        for index in 0..<Self.levelCount {
            change(&bulleted[index])
            change(&ordered[index])
        }
    }

    private static func index(ofLevel level: Int) -> Int {
        min(max(level, 1), levelCount) - 1
    }
}
