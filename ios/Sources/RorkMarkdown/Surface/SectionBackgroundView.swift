import UIKit

/// Draws the background of a section in a ``MarkdownScrollView``.
///
/// UIKit has no plain view for a `UIBackgroundConfiguration`. A cell draws one in any view, with its
/// custom view, its stroke and the colors of the dark mode (iOS 27.2, 2026-12-30).
final class SectionBackgroundView: UICollectionViewCell {
    override init(frame: CGRect) {
        super.init(frame: frame)
        automaticallyUpdatesBackgroundConfiguration = false
        isUserInteractionEnabled = false
        accessibilityElementsHidden = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("SectionBackgroundView is created in code only.")
    }

    /// Draws a background, unless the view shows the same one already.
    func show(_ configuration: UIBackgroundConfiguration) {
        if backgroundConfiguration != configuration {
            backgroundConfiguration = configuration
        }
    }
}
