import RorkMarkdown
import UIKit

/// A collection view cell that shows one message.
///
/// The collection view's layout gives the cell its size from the message's document, so the
/// surface only fills the cell and the cell never measures itself.
final class MessageCell: UICollectionViewCell {
    /// The surface that draws the message.
    let surface = MarkdownSurfaceView(frame: .zero)

    override init(frame: CGRect) {
        super.init(frame: frame)
        surface.frame = contentView.bounds
        surface.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        surface.setsDocumentWidth = false
        contentView.addSubview(surface)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("MessageCell is created in code only.")
    }

    override func prepareForReuse() {
        super.prepareForReuse()
        surface.layout = nil
    }
}
