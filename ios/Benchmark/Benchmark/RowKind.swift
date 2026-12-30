@_spi(TextEngine) import RorkMarkdown
import SwiftUI
import UIKit

/// What the rows of the collection view show, for a comparison of the same run in several lists.
///
/// The raw value is what `-rows` takes.
enum RowKind: String {
    /// The package's internal view in rows whose heights the layout reads from the documents.
    case surface

    /// A ``MarkdownView`` in the same rows.
    case view

    /// A ``MarkdownView`` in cells that measure it to size themselves.
    case selfSizing = "self-sizing"

    /// A ``Markdown`` view in a hosting configuration, whose cells size themselves too.
    case swiftUI = "swiftui"

    /// The package's internal `MarkdownScrollView` in place of the collection view.
    ///
    /// It takes the scenarios that stream, scroll and fling.
    case scrollView = "scroll-view"

    /// The cells of the rows.
    var cellClass: UICollectionViewCell.Type {
        switch self {
        case .surface, .scrollView: MessageCell.self
        case .view: MarkdownViewCell.self
        case .selfSizing: SelfSizingCell.self
        case .swiftUI: HostingCell.self
        }
    }

    /// Whether the layout reads the heights of the rows from the documents, and not from the cells.
    var hasKnownHeights: Bool {
        self == .surface || self == .view
    }

    /// Returns the theme that the rows give a document, so that a document that is laid out ahead
    /// keeps its layout when a row shows it.
    @MainActor
    func theme(for traits: UITraitCollection) -> MarkdownTheme {
        guard self == .surface || self == .swiftUI else {
            return MarkdownViewCell.configuration.appearance(compatibleWith: traits).theme
        }
        var environment = EnvironmentValues()
        if let size = DynamicTypeSize(traits.preferredContentSizeCategory) {
            environment.dynamicTypeSize = size
        }
        environment.legibilityWeight = LegibilityWeight(traits.legibilityWeight)
        return MarkdownTheme(environment: environment)
    }

    /// Returns the layout of the collection view with the same space around the rows for each kind.
    @MainActor
    func layout(inset: CGFloat) -> UICollectionViewLayout {
        guard !hasKnownHeights else {
            let layout = UICollectionViewFlowLayout()
            layout.minimumLineSpacing = inset
            layout.sectionInset = UIEdgeInsets(top: inset, left: inset, bottom: inset, right: inset)
            return layout
        }
        let size = NSCollectionLayoutSize(
            widthDimension: .fractionalWidth(1),
            heightDimension: .estimated(200)
        )
        let item = NSCollectionLayoutItem(layoutSize: size)
        let section = NSCollectionLayoutSection(
            group: .vertical(layoutSize: size, subitems: [item])
        )
        section.interGroupSpacing = inset
        section.contentInsets = NSDirectionalEdgeInsets(
            top: inset,
            leading: inset,
            bottom: inset,
            trailing: inset
        )
        return UICollectionViewCompositionalLayout(section: section)
    }
}

/// A cell that shows a message in a ``MarkdownView`` and leaves its size to the layout.
class MarkdownViewCell: UICollectionViewCell {
    static let configuration = MarkdownView.Configuration()

    let markdownView = MarkdownView()

    override init(frame: CGRect) {
        super.init(frame: frame)
        markdownView.configuration = Self.configuration
        markdownView.frame = contentView.bounds
        markdownView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        contentView.addSubview(markdownView)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("MarkdownViewCell is created in code only.")
    }

    override func prepareForReuse() {
        super.prepareForReuse()
        markdownView.document = nil
    }
}

/// A cell that takes its height from its ``MarkdownView``, as the guide for UIKit shows it.
final class SelfSizingCell: MarkdownViewCell {
    override func preferredLayoutAttributesFitting(
        _ layoutAttributes: UICollectionViewLayoutAttributes
    ) -> UICollectionViewLayoutAttributes {
        let size = CGSize(width: layoutAttributes.size.width, height: .infinity)
        layoutAttributes.size.height = markdownView.sizeThatFits(size).height
        return layoutAttributes
    }
}

/// A cell that shows a message in a ``Markdown`` view, as the guide for collection views shows it.
final class HostingCell: UICollectionViewCell {
    func show(_ document: MarkdownDocument) {
        contentConfiguration = UIHostingConfiguration {
            Markdown(document)
        }
        .margins(.all, 0)
    }
}
