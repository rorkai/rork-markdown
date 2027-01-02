package import UIKit

/// A view that finds the text under a finger, for a ``TextTouch``.
@MainActor
package protocol TouchedTextView: UIView, UITextInput {
    /// Whether a gesture of UIKit selects text.
    var isInTextInteraction: Bool { get }

    /// Returns the text that a finger lands on, or `nil` without a document there.
    ///
    /// Each scroll and each tap calls this, so it searches for no character.
    func touchedText(at point: CGPoint) -> TouchedText?

    /// Returns where a finger would be in the view if it had moved along with the text that it landed
    /// on, or `nil` once that text changed or is gone.
    func point(on text: TouchedText) -> CGPoint?
}

/// Keeps a finger on the text that it landed on, for the gestures of UIKit that select text.
///
/// UIKit makes a view the first responder at the start of a long press and then asks for the text below
/// the finger (iOS 26.5 and 27.2 simulators, 2026-12-30). A text field would close its keyboard in
/// between, and an app moves its text then. The view therefore waits with that until the finger lifts.
///
/// Text can still move after the finger landed, when new text arrives or after the first tap of a double
/// tap. The finger then means the text that it landed on, not the one below it now.
///
/// This recognizer fails as soon as a finger lands and prevents no other one, so all others handle the
/// touch as they would without it.
package final class TextTouch: UIGestureRecognizer {
    private weak var textView: (any TouchedTextView)?
    private weak var touch: UITouch?
    private var text: TouchedText?

    /// Where the finger landed in the window.
    private var start = CGPoint.zero

    /// The view that stays the first responder until the finger lifts.
    private weak var firstResponder: UIView?

    private var isWaiting = false

    package init(_ textView: any TouchedTextView) {
        self.textView = textView
        super.init(target: nil, action: nil)
        cancelsTouchesInView = false
        delaysTouchesEnded = false
    }

    /// Returns where a point of the view would be if it had moved along with the text since the finger
    /// landed.
    ///
    /// It is the same point without a finger on the view, and once the text below the finger changed or
    /// is gone.
    package func point(movedWithText point: CGPoint) -> CGPoint {
        guard touch != nil, let text, let textView, let finger = textView.point(on: text) else {
            return point
        }
        let start = textView.convert(start, from: nil)
        return CGPoint(x: finger.x + point.x - start.x, y: finger.y + point.y - start.y)
    }

    /// Whether the view waits to become the first responder, and another view still is.
    package var waitsForFirstResponder: Bool {
        isWaiting && firstResponder?.isFirstResponder == true
    }

    /// Makes the view the first responder, or waits while another view is, such as a text field.
    ///
    /// Text of the library gives up its selection at once. A text field in the input accessory view of
    /// a view controller lies in another window.
    package func becomeFirstResponderOrWait() {
        guard let textView, !textView.isFirstResponder else {
            return
        }
        let window = textView.window
        let other =
            window?.findFirstResponder()
            ?? UIView.findFirstResponder(in: window?.windowScene?.windows ?? [])
        if other == nil || other is any TouchedTextView {
            _ = textView.becomeFirstResponder()
        } else {
            firstResponder = other
            isWaiting = true
        }
    }

    /// Makes a view that waited the first responder after a gesture, or leaves the other view as it is
    /// if the gesture selected nothing.
    package func becomeFirstResponderAfterGesture() {
        guard isWaiting, let textView, !textView.isInTextInteraction else {
            return
        }
        isWaiting = false
        if textView.selectedTextRange?.isEmpty == false {
            _ = textView.becomeFirstResponder()
        }
    }

    /// Ends the wait at the next turn of the main queue.
    ///
    /// UIKit sets the final selection after the gesture, and the view becomes the first responder then.
    /// A gesture that selected nothing sets none.
    package func gestureDidEnd() {
        DispatchQueue.main.async { [weak self] in
            self?.becomeFirstResponderAfterGesture()
        }
    }

    /// Ends the selection of a view that left its window before it became the first responder.
    package func viewDidLeaveWindow() {
        guard isWaiting, let textView else {
            return
        }
        isWaiting = false
        textView.inputDelegate?.selectionWillChange(textView)
        textView.selectedTextRange = nil
        textView.inputDelegate?.selectionDidChange(textView)
    }

    /// Remembers the text below a finger, unless it is the second tap of a double tap.
    package override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
        state = .failed
        touch = touches.first
        if let touch, touch.tapCount < 2 || text == nil {
            start = touch.location(in: nil)
            text = textView?.touchedText(at: touch.location(in: textView))
        }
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

extension UIView {
    /// Keeps the gestures of the view's text interaction out of a touch on a view inside this one.
    ///
    /// Call it from `hitTest(_:with:)`, after which UIKit collects the gestures of the touch. These
    /// gestures never begin on such a touch. UIKit still asks whether it is on one of its views for the
    /// selection, and makes all of them to find out. The one for dictation loads a framework, which took
    /// 90 ms at the first such touch in an app (iOS 27.2 simulator, 2027-01-02). Call it only without a
    /// selection, when none of those views is on the screen.
    ///
    /// The gestures are back before the next touch. If one already follows a finger, all stay as they
    /// are.
    package func keepTextInteractionOutOfTouch() {
        let gestures = (gestureRecognizers ?? []).filter {
            $0.isEnabled && $0.delegate is UITextInteraction
        }
        guard !gestures.isEmpty, gestures.allSatisfy({ $0.numberOfTouches == 0 }) else {
            return
        }
        for gesture in gestures {
            gesture.isEnabled = false
        }
        DispatchQueue.main.async {
            for gesture in gestures {
                gesture.isEnabled = true
            }
        }
    }

    /// Returns the first responder among the view and the views in it.
    package func findFirstResponder() -> UIView? {
        isFirstResponder ? self : Self.findFirstResponder(in: subviews)
    }

    /// Returns the first responder among some views and the views in them.
    ///
    /// A lazy `compactMap` followed by `first` looks twice at the view that it returns, which doubles
    /// the work for each level of the hierarchy.
    fileprivate static func findFirstResponder(in views: [UIView]) -> UIView? {
        for view in views {
            if let firstResponder = view.findFirstResponder() {
                return firstResponder
            }
        }
        return nil
    }
}
