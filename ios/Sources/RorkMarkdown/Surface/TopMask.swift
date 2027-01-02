package import UIKit

extension UIView {
    /// Shows only the upper part of a view, whose size stays as it is.
    ///
    /// SwiftUI would squeeze its content into a lower view.
    ///
    /// - Parameter height: The height that shows, or `nil` for all of the view. It is more than that of
    ///   the view while content fades out below a view that got lower.
    package func showTop(_ height: CGFloat?) {
        guard let height else {
            if layer.mask is TopMask {
                layer.mask = nil
            }
            return
        }
        let mask = layer.mask as? TopMask ?? TopMask()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        mask.backgroundColor = UIColor.black.cgColor
        mask.frame = CGRect(x: -bounds.width, y: 0, width: 3 * bounds.width, height: height)
        layer.mask = mask
        CATransaction.commit()
    }

    /// Returns whether a point lies in the upper part of the view that shows.
    package func shows(_ point: CGPoint) -> Bool {
        (layer.mask as? TopMask).map { point.y < $0.frame.maxY } ?? true
    }
}

/// Covers the lower part of a view.
private final class TopMask: CALayer {}
