import UIKit

/// The highlight of selected text, which lies between the background and the text.
///
/// A `UITextView` draws its highlight there too. For a view with a `UITextInteraction`, UIKit adds it
/// above everything that the view draws, where it dims the text (iOS 26.5 and 27.2, 2026-12-30).
final class SelectionHighlightLayer: CAShapeLayer {
    /// Highlights rectangles in the layer's coordinates in place of the earlier ones.
    ///
    /// - Parameters:
    ///   - rects: The rectangles, where an empty one draws nothing.
    ///   - holes: The parts of the rectangles that stay as they are.
    ///   - color: The color, which has transparency, or `nil` to draw nothing yet.
    func show(_ rects: [CGRect], without holes: [CGRect] = [], color: CGColor?) {
        let path = Self.path(of: rects)
        let shown = holes.isEmpty ? path : path.subtracting(Self.path(of: holes))
        self.path = shown.isEmpty ? nil : shown
        fillColor = color
    }

    private static func path(of rects: [CGRect]) -> CGPath {
        let path = CGMutablePath()
        for rect in rects where !rect.isEmpty {
            path.addRect(rect)
        }
        return path
    }

    /// Turns off the animations that Core Animation adds to a change of the path or the color.
    override func action(forKey event: String) -> (any CAAction)? {
        NSNull()
    }
}
