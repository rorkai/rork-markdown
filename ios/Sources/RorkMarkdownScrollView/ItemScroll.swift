import UIKit

/// A scroll to an item that the app asked for.
///
/// Items on the way get their heights only as they come near the screen, so the view looks for the item
/// again in each frame.
struct ItemScroll {
    /// How many times the height of the view the content glides at most.
    private static let farthestGlide: CGFloat = 2

    /// The time in which the spring comes to rest.
    private static let duration: CGFloat = 0.35

    /// The longest time that a frame moves the content on, so that a late one shows no jump.
    private static let longestStep: CFTimeInterval = 1 / 30

    let item: UInt64
    let position: UICollectionView.ScrollPosition

    /// Whether the content glides to the item and has not arrived.
    ///
    /// Otherwise it goes there at once, also if rows on the screen take other heights after it arrived.
    private(set) var isGliding: Bool
    private var speed: CGFloat = 0

    /// How far the content would be ahead if it could move by parts of a pixel.
    private var remainder: CGFloat = 0

    init(to item: UInt64, at position: UICollectionView.ScrollPosition, isAnimated: Bool) {
        self.item = item
        self.position = position
        isGliding = isAnimated
    }

    /// Returns how far the content moves in this frame, which is never past the item.
    ///
    /// From far away, the content first goes to two screens before the item at once.
    ///
    /// - Parameters:
    ///   - distance: How far down the content has to scroll, or a negative distance up.
    ///   - height: The height of the part of the view that no bar covers.
    ///   - seconds: The time since the frame before.
    ///   - pixel: The shortest distance by which the content can scroll.
    /// - Returns: A whole number of pixels.
    mutating func step(
        over distance: CGFloat,
        inViewOfHeight height: CGFloat,
        seconds: CFTimeInterval,
        pixel: CGFloat
    ) -> CGFloat {
        let glide = Self.farthestGlide * height
        guard isGliding, abs(distance) <= glide else {
            return isGliding ? distance - (distance < 0 ? -glide : glide) : distance
        }
        let left = distance - remainder
        let rate = 2 * .pi / Self.duration
        let seconds = min(seconds, Self.longestStep)
        let push = speed - rate * left
        let decay = exp(-rate * seconds)
        let place = remainder + left + (push * seconds - left) * decay
        speed = (speed - rate * push * seconds) * decay
        let step = (place / pixel).rounded() * pixel
        guard (distance - step) * (distance < 0 ? -1 : 1) >= pixel else {
            isGliding = false
            return distance
        }
        remainder = place - step
        return step
    }
}
