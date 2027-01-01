package import UIKit
import UIKit.UIGestureRecognizerSubclass

/// A recognizer that tells when a touch lands in its view, and fails once it needs to tell no
/// more, so that every other recognizer handles the touches as it would without it.
///
/// A Markdown view that keeps the visible content in place adds one to its scroll view, which
/// tells the reader's place. A card adds one to the view that holds its scroll view's pan
/// gesture recognizer, which also tells when the last touch lifts.
@MainActor
package final class TouchDownRecognizer: UIGestureRecognizer {
    /// Called with the touches that land while the recognizer watches.
    package var onTouchDown: ((Set<UITouch>) -> Void)?

    /// Called when the last touch lifts or is canceled, or `nil` to fail as soon as a touch
    /// lands.
    package var onTouchUp: (() -> Void)?

    /// Whether a finger is on the view, if ``onTouchUp`` is not `nil`.
    package var isTouched: Bool {
        touchCount > 0
    }

    private var touchCount = 0

    package init() {
        super.init(target: nil, action: nil)
        cancelsTouchesInView = false
        delaysTouchesEnded = false
    }

    package override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
        if onTouchUp != nil {
            touchCount += touches.count
        }
        onTouchDown?(touches)
        if onTouchUp == nil {
            state = .failed
        }
    }

    package override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) {
        lift(touches)
    }

    package override func touchesCancelled(_ touches: Set<UITouch>, with event: UIEvent) {
        lift(touches)
    }

    package override func reset() {
        touchCount = 0
    }

    private func lift(_ touches: Set<UITouch>) {
        touchCount = max(0, touchCount - touches.count)
        guard touchCount == 0 else {
            return
        }
        onTouchUp?()
        state = .failed
    }

    package override func canPrevent(_ preventedGestureRecognizer: UIGestureRecognizer) -> Bool {
        false
    }

    package override func canBePrevented(
        by preventingGestureRecognizer: UIGestureRecognizer
    ) -> Bool {
        false
    }
}
