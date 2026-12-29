import RorkMarkdown
import SwiftUI
import UIKit

/// A UIKit list whose rows show Markdown without SwiftUI.
struct DocumentList: UIViewControllerRepresentable {
    func makeUIViewController(context: Context) -> DocumentListController {
        DocumentListController()
    }

    func updateUIViewController(_ controller: DocumentListController, context: Context) {}
}

/// A collection view with a document for each row, the last of which streams in.
///
/// The controller keeps the documents, so a row that comes back does not lay its text out again. A
/// row that comes on screen soon lays its document out away from the main thread first.
final class DocumentListController: UICollectionViewController,
    UICollectionViewDataSourcePrefetching
{
    private let documents: [MarkdownDocument]
    private let configuration: MarkdownView.Configuration
    private var stream: Task<Void, Never>?
    private var hasAppeared = false

    init() {
        let texts = [
            SampleDocuments.gaugeAnswer, SampleDocuments.gaugeChoiceAnswer,
            SampleDocuments.hikeAnswer, SampleDocuments.weekAnswer,
            SampleDocuments.readingsAnswer, SampleDocuments.arabicAnswer,
        ]
        documents =
            (0..<60).map { MarkdownDocument("## Note \($0 + 1)\n\n\(texts[$0 % texts.count])") }
            + [MarkdownDocument(isComplete: false)]
        var configuration = MarkdownView.Configuration()
        configuration.font = .preferredFont(forTextStyle: .callout)
        configuration.textAttributes[.link] = AttributeContainer().foregroundColor(.systemOrange)
        configuration.codeHighlighter = DemoCodeHighlighter()
        self.configuration = configuration
        let size = NSCollectionLayoutSize(
            widthDimension: .fractionalWidth(1),
            heightDimension: .estimated(300)
        )
        let item = NSCollectionLayoutItem(layoutSize: size)
        let section = NSCollectionLayoutSection(
            group: .vertical(layoutSize: size, subitems: [item])
        )
        super.init(collectionViewLayout: UICollectionViewCompositionalLayout(section: section))
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("DocumentListController is created in code only.")
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        collectionView.register(DocumentCell.self, forCellWithReuseIdentifier: "document")
        collectionView.prefetchDataSource = self
    }

    override func viewIsAppearing(_ animated: Bool) {
        super.viewIsAppearing(animated)
        guard !hasAppeared else {
            return
        }
        hasAppeared = true
        collectionView.layoutIfNeeded()
        collectionView.scrollToItem(
            at: [0, documents.count - 1],
            at: .bottom,
            animated: false
        )
        stream = Task { [document = documents.last] in
            var rest = SampleDocuments.hikeAnswer[...]
            while !rest.isEmpty, !Task.isCancelled {
                document?.append(String(rest.prefix(32)))
                rest = rest.dropFirst(32)
                try? await Task.sleep(for: .milliseconds(80))
            }
            document?.finish()
        }
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        stream?.cancel()
    }

    override func collectionView(
        _ collectionView: UICollectionView,
        numberOfItemsInSection section: Int
    ) -> Int {
        documents.count
    }

    override func collectionView(
        _ collectionView: UICollectionView,
        cellForItemAt indexPath: IndexPath
    ) -> UICollectionViewCell {
        let cell = collectionView.dequeueReusableCell(
            withReuseIdentifier: "document",
            for: indexPath
        )
        if let cell = cell as? DocumentCell {
            cell.markdownView.configuration = configuration
            cell.markdownView.document = documents[indexPath.item]
        }
        return cell
    }

    func collectionView(
        _ collectionView: UICollectionView,
        prefetchItemsAt indexPaths: [IndexPath]
    ) {
        let margins = DocumentCell.margins
        let safeArea = collectionView.safeAreaLayoutGuide.layoutFrame
        let width = safeArea.width - margins.left - margins.right
        let traits = collectionView.traitCollection
        for indexPath in indexPaths {
            let document = documents[indexPath.item]
            Task { [configuration] in
                await document.prepareForDisplay(
                    width: width,
                    configuration: configuration,
                    compatibleWith: traits
                )
            }
        }
    }
}

/// A cell that asks its Markdown view for the height of the row.
final class DocumentCell: UICollectionViewCell {
    static let margins = UIEdgeInsets(top: 12, left: 16, bottom: 12, right: 16)

    let markdownView = MarkdownView()

    override init(frame: CGRect) {
        super.init(frame: frame)
        markdownView.frame = contentView.bounds.inset(by: Self.margins)
        markdownView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        contentView.addSubview(markdownView)
        markdownView.taskHandler = { view, task in
            if let document = view.document {
                task.toggle(in: &document.text)
            }
        }
        markdownView.editMenuProvider = { _, selection, suggestedActions in
            let copy = UIAction(title: "Copy as Markdown") { _ in
                UIPasteboard.general.string = selection.markdown
            }
            return UIMenu(children: suggestedActions + [copy])
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("DocumentCell is created in code only.")
    }

    override func preferredLayoutAttributesFitting(
        _ layoutAttributes: UICollectionViewLayoutAttributes
    ) -> UICollectionViewLayoutAttributes {
        let margins = Self.margins
        let width = layoutAttributes.size.width - margins.left - margins.right
        let height = markdownView.sizeThatFits(CGSize(width: width, height: .infinity)).height
        layoutAttributes.size.height = height + margins.top + margins.bottom
        return layoutAttributes
    }

    override func prepareForReuse() {
        super.prepareForReuse()
        markdownView.document = nil
    }
}
