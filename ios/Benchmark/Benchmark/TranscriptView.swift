import UIKit

/// A collection view that applies the new sizes of its cells without animation.
///
/// A streamed reply changes the height of its cell several times a second. UIKit animates each
/// automatic self-sizing change with a spring, and on a device that animation alone drops a frame
/// on most updates. A chat transcript shows a growing reply in place, so it lays out without
/// animation.
final class TranscriptView: UICollectionView {
    override func layoutSubviews() {
        UIView.performWithoutAnimation {
            super.layoutSubviews()
        }
    }
}
