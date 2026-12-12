import RorkMarkdown
import UIKit

/// A collection view cell that shows one message, as tall as its text.
final class MessageCell: UICollectionViewCell {
    /// The surface that draws the message.
    let surface = MarkdownSurfaceView(frame: .zero)

    override init(frame: CGRect) {
        super.init(frame: frame)
        surface.translatesAutoresizingMaskIntoConstraints = false
        contentView.addSubview(surface)
        NSLayoutConstraint.activate([
            surface.topAnchor.constraint(equalTo: contentView.topAnchor),
            surface.bottomAnchor.constraint(equalTo: contentView.bottomAnchor),
            surface.leadingAnchor.constraint(equalTo: contentView.leadingAnchor),
            surface.trailingAnchor.constraint(equalTo: contentView.trailingAnchor),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("MessageCell is created in code only.")
    }

    override func prepareForReuse() {
        super.prepareForReuse()
        surface.reply = nil
    }
}
