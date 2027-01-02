package import UIKit

/// The highlight of selected text, which lies between the background and the text.
///
/// A `UITextView` draws its highlight there too. For a view with a `UITextInteraction`, UIKit adds it
/// above everything that the view draws, where it dims the text (iOS 26.5 and 27.2, 2026-12-30).
@MainActor
final class SelectionHighlight {
    /// The highlight below the text.
    let layer = Layer()

    /// The highlight of the parts that something opaque would hide, such as an image, above it.
    let upperLayer = Layer()

    init() {
        upperLayer.zPosition = 1
    }

    /// Highlights rectangles in place of the earlier ones.
    ///
    /// - Parameters:
    ///   - rects: The rectangles in the coordinates of the layers, where an empty one draws nothing.
    ///   - covers: What lies above ``layer`` and is opaque, in the same coordinates.
    ///   - color: The color, which has transparency, or `nil` to draw nothing yet.
    func show(_ rects: [CGRect], hiddenBy covers: [CGRect], color: CGColor?) {
        let selected = Self.path(of: rects)
        let hidden = Self.path(of: selected.isEmpty ? [] : covers)
        layer.show(hidden.isEmpty ? selected : selected.subtracting(hidden), color: color)
        upperLayer.show(hidden.isEmpty ? hidden : selected.intersection(hidden), color: color)
    }

    private static func path(of rects: [CGRect]) -> CGPath {
        let path = CGMutablePath()
        for rect in rects where !rect.isEmpty {
            path.addRect(rect)
        }
        return path
    }

    /// A layer that fills a path without the animations of Core Animation.
    final class Layer: CAShapeLayer {
        fileprivate func show(_ path: CGPath, color: CGColor?) {
            self.path = path.isEmpty ? nil : path
            fillColor = color
        }

        override func action(forKey event: String) -> (any CAAction)? {
            NSNull()
        }
    }
}

extension UITextSelectionDisplayInteraction {
    /// The color that UIKit gives its own highlight, or `nil` until UIKit shows a selection.
    ///
    /// UIKit makes it from the tint color of the view, and it is opaque before.
    package var highlightColor: UIColor? {
        highlightView.tintColor.flatMap { $0.cgColor.alpha < 1 ? $0 : nil }
    }

    /// Makes the highlight of UIKit invisible, and leaves its rectangles, the handles and the menu as
    /// they are.
    ///
    /// UIKit sets the opacity of its highlight again with each selection, but not a mask. With a view of
    /// the app in place of its highlight, it shows no menu (iOS 27.2 simulator, 2026-12-30).
    package func hideHighlight() {
        if highlightView.layer.mask == nil {
            highlightView.layer.mask = CALayer()
        }
    }
}
