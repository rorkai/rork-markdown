import UIKit

extension UIScrollView {
    /// Whether UIKit animates the scroll view to another width, as it does when the phone turns.
    var animatesWidth: Bool {
        widthAnimation != nil
    }

    /// Whether UIKit animates the scroll view to a larger width.
    ///
    /// UIKit's animations are additive and run from a distance to 0, so the distance is negative.
    var animatesToLargerWidth: Bool {
        widthAnimations.contains { $0.distance < 0 }
    }

    /// Whether UIKit is about to animate the scroll view to another width.
    var startsWidthAnimation: Bool {
        widthAnimations.contains { $0.animation.isNew }
    }

    /// UIKit's first animation of the scroll view to another width, or `nil` if none runs.
    fileprivate var widthAnimation: CABasicAnimation? {
        widthAnimations.first?.animation
    }

    /// UIKit's animations of the scroll view to other widths, with the distances that they start
    /// from.
    ///
    /// There is more than one if the width changes again before the first animation has ended.
    private var widthAnimations: [(animation: CABasicAnimation, distance: CGFloat)] {
        layer.additiveAnimations(of: "bounds.size").compactMap { animation in
            let distance = (animation.fromValue as? NSValue)?.cgSizeValue.width ?? 0
            return distance == 0 ? nil : (animation, distance)
        }
    }
}

/// Keeps the end of a table view on screen while UIKit animates the table view to another width.
extension UITableView {
    /// Makes the animated offset follow the lower edge of the last row on screen, if the table view
    /// animates to another width.
    ///
    /// UIKit animates the offset by the whole height that the content gains or loses, but not
    /// always the rows. If the content gets shorter by more than a screen, the last row leaves the
    /// old visible area, and the table view puts it in its new place at once. If a row takes its
    /// exact height later, the row grows with an animation and the offset jumps, or both move by
    /// the same distance at different speeds. The rows are then off screen for most of the
    /// animation (iOS 26.5 and 27.2 simulators, 2026-12-26).
    ///
    /// UIKit's animations are additive and run from a distance to 0. So the ones that move the
    /// lower edge of the row, together with the ones that change the height of the table view, give
    /// the offset at which the row stays at the bottom. The method puts them in the place of the
    /// table view's own animations of the offset.
    ///
    /// The bottom inset can change in the same animation, for example because a keyboard is lower in
    /// landscape. The row starts above the earlier inset and ends above the new one, so the method
    /// adds an animation for the difference. The method does nothing if the table view is at its top
    /// after the animation, because the last row is then not at the bottom if all rows fit.
    ///
    /// Each layout pass of a turn can add animations, so every pass calls the method again.
    ///
    /// - Parameter earlierInset: The adjusted bottom inset at the earlier width.
    func animateOffsetWithLastRow(fromInset earlierInset: CGFloat) {
        let insets = adjustedContentInset
        guard let widthAnimation, let row = lastCellOnScreen, contentOffset.y > -insets.top else {
            return
        }
        let anchor = row.layer.anchorPoint.y
        var moves =
            row.layer.verticalMoves(of: "position") { $0.cgPointValue.y }
            + row.layer.verticalMoves(of: "bounds.size") { $0.cgSizeValue.height * (1 - anchor) }
            + layer.verticalMoves(of: "bounds.size") { -$0.cgSizeValue.height }
        if earlierInset != insets.bottom {
            moves.append(
                VerticalMove(
                    key: "inset",
                    animation: widthAnimation,
                    distance: earlierInset - insets.bottom
                )
            )
        }
        layer.replaceVerticalMoves(of: "bounds.origin", with: moves)
    }

    /// The lowest cell on screen.
    ///
    /// It comes from the subviews, because `visibleCells` lays out the rows and moves the offset.
    private var lastCellOnScreen: UITableViewCell? {
        subviews.lazy
            .compactMap { $0 as? UITableViewCell }
            .filter { !$0.isHidden }
            .max { $0.frame.maxY < $1.frame.maxY }
    }
}

extension UIView {
    /// Ends the animations in which SwiftUI lets the container of a new view grow from nothing.
    ///
    /// SwiftUI animates the anchor point of the container together with its size. Halfway through,
    /// the two put a long view hundreds of points above its place (iOS 26.5 and 27.2 simulators,
    /// 2026-12-26).
    func endGrowthFromNothing() {
        guard let container = superview,
            container.layer.animationKeys()?.contains("anchorPoint") == true
        else {
            return
        }
        container.layer.removeAllAnimations()
        layer.removeAllAnimations()
    }
}

/// An animation and the vertical distance from which it brings something to its place.
private struct VerticalMove {
    /// Tells the animation from the others of the same turn.
    let key: String

    let animation: CABasicAnimation

    let distance: CGFloat
}

extension CALayer {
    /// Returns the additive animations of a property that the layer runs.
    func additiveAnimations(of keyPath: String) -> [CABasicAnimation] {
        (animationKeys() ?? []).compactMap { additiveAnimation(of: keyPath, forKey: $0) }
    }

    private func additiveAnimation(of keyPath: String, forKey key: String) -> CABasicAnimation? {
        let animation = animation(forKey: key) as? CABasicAnimation
        return animation?.isAdditive == true && animation?.keyPath == keyPath ? animation : nil
    }

    /// Adds up the distances from which the new additive animations of a property start.
    ///
    /// - Parameters:
    ///   - keyPath: The property.
    ///   - distance: The distance in the value that an animation starts from.
    /// - Returns: The sum, or 0 if the layer has no new animation of the property.
    func startOfNewMoves(
        of keyPath: String,
        _ distance: KeyPath<NSValue, CGFloat>
    ) -> CGFloat {
        additiveAnimations(of: keyPath).filter(\.isNew)
            .compactMap { ($0.fromValue as? NSValue)?[keyPath: distance] }
            .reduce(0, +)
    }

    /// Returns the additive animations of a property that move something up or down.
    ///
    /// - Parameters:
    ///   - keyPath: The property.
    ///   - distance: Returns the distance for the value that an animation starts from.
    /// - Returns: The animations whose distance is not 0.
    fileprivate func verticalMoves(
        of keyPath: String,
        distance: (NSValue) -> CGFloat
    ) -> [VerticalMove] {
        (animationKeys() ?? []).compactMap { key in
            guard let animation = additiveAnimation(of: keyPath, forKey: key),
                let value = animation.fromValue as? NSValue, distance(value) != 0
            else {
                return nil
            }
            return VerticalMove(
                key: "\(ObjectIdentifier(self).hashValue)-\(key)",
                animation: animation,
                distance: distance(value)
            )
        }
    }

    /// Replaces the additive animations of a point by ones that move it up or down with the timing
    /// of other animations.
    ///
    /// An animation that an earlier call added for the same move goes on. A new copy of an animation
    /// that already runs would be up to a frame ahead of it (iOS 26.5 and 27.2 simulators,
    /// 2026-12-26).
    fileprivate func replaceVerticalMoves(of keyPath: String, with moves: [VerticalMove]) {
        var distances = [String: CGFloat]()
        for key in animationKeys() ?? [] {
            if let animation = additiveAnimation(of: keyPath, forKey: key) {
                distances[key] = (animation.fromValue as? NSValue)?.cgPointValue.y
            }
        }
        for move in moves {
            let key = "moves-with-row-" + move.key
            if distances[key] == move.distance {
                distances[key] = nil
            } else if let animation = move.animation.copy() as? CABasicAnimation {
                distances[key] = nil
                animation.keyPath = keyPath
                animation.fromValue = NSValue(cgPoint: CGPoint(x: 0, y: move.distance))
                animation.toValue = NSValue(cgPoint: .zero)
                animation.delegate = nil
                add(animation, forKey: key)
            }
        }
        for key in distances.keys {
            removeAnimation(forKey: key)
        }
    }
}

extension CAAnimation {
    /// Whether the animation has not started yet.
    ///
    /// Core Animation gives an animation its start time when it commits it, and the time is 0 before
    /// that (iOS 26.5 and 27.2 simulators, 2026-12-27).
    fileprivate var isNew: Bool {
        beginTime == 0
    }
}
