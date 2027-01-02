import SwiftUI
import Testing
import UIKit

@testable @_spi(TextEngine) import RorkMarkdown

/// The last three rows take their heights only on screen, and the bar at the bottom comes after the scroll.
///
/// None of this is a scroll of the reader. In a list with a few rows, UIKit gives a row the cell of another one
/// right after the scroll.
@MainActor
@Test(
    "A list that its app opens at the end stays there while its rows take their heights",
    .serialized,
    arguments: [
        OpenedList(cells: .document, rowCount: 12), OpenedList(cells: .document, rowCount: 40),
        OpenedList(cells: .markdownView, rowCount: 12),
        OpenedList(cells: .markdownView, rowCount: 40),
        OpenedList(cells: .markdownView, rowCount: 2, lineCount: 50, usesFlowLayout: true),
    ]
)
func openedListStaysAtItsEnd(_ opened: OpenedList) async throws {
    let window = try makeWindow()
    let page = PageWithList(opened)
    await page.layoutRows(opened.rowCount - 3, compatibleWith: window.traitCollection)
    window.rootViewController = page
    window.isHidden = false
    page.list.contentInset.bottom = 34
    await page.settle()

    let end =
        page.list.contentSize.height + page.list.contentInset.bottom - page.list.bounds.height
    try #require(end > page.list.bounds.height / 2)
    #expect(abs(page.list.contentOffset.y - end) < 1)
}

/// SwiftUI measures each text before it has its lines, and the rows take the rest of their heights after the last
/// scroll of a text.
@MainActor
@Test(
    "A list opens at its end although its rows take their heights only on screen",
    arguments: [(8, 6), (20, 10), (40, 6)]
)
func listWithoutHeightsOpensAtItsEnd(rowCount: Int, lineCount: Int) async throws {
    let window = try makeWindow()
    let page = PageWithList(
        OpenedList(
            cells: .document,
            rowCount: rowCount,
            lineCount: lineCount,
            hasTextBehindBar: true
        )
    )
    window.rootViewController = page
    window.isHidden = false
    await page.settle()

    let end = page.list.contentSize.height - page.list.bounds.height
    try #require(end > page.list.bounds.height / 2)
    #expect(abs(page.list.contentOffset.y - end) < 1)
}

/// The estimated rows fit on the screen, and only their real heights do not.
@MainActor
@Test("A list that its app does not scroll opens at its top")
func openedListStaysAtItsTop() async throws {
    let window = try makeWindow()
    let page = PageWithList(OpenedList(cells: .markdownView, rowCount: 12, scrollsToEnd: false))
    window.rootViewController = page
    window.isHidden = false
    await page.settle()

    try #require(page.list.contentSize.height > page.list.bounds.height + 200)
    #expect(page.list.contentOffset.y == -page.list.contentInset.top)
}

/// A reader above such a row in a longer list follows the next text that grows too.
@MainActor
@Test(
    "A reader of a list that fits follows its text after a new row makes the list too tall",
    arguments: [NewRow.text, .view]
)
func readerOfAShortListFollowsATextAfterANewRow(_ row: NewRow) async throws {
    let window = try makeWindow()
    let page = PageWithList(
        OpenedList(cells: .markdownView, rowCount: 2, lineCount: 1, scrollsToEnd: false)
    )
    await page.layoutRows(2, compatibleWith: window.traitCollection)
    window.rootViewController = page
    window.isHidden = false
    await page.settle()
    let top = -page.list.contentInset.top
    try #require(page.list.contentSize.height < page.list.bounds.height / 2)
    await page.addRow(row)
    try #require(page.list.contentSize.height > page.list.bounds.height + 200)
    #expect(page.list.contentOffset.y == top)
    await page.growText(ofRow: 1)
    #expect(
        abs(page.list.contentOffset.y - page.list.contentSize.height + page.list.bounds.height) < 1
    )
}

/// What a new row of a list shows.
enum NewRow {
    case text, view
}

/// UIKit gives the cell its new height around its center and then moves the offset, as if the row had grown
/// above the reader.
@MainActor
@Test(
    "A reader in a row whose text grows below them keeps their place",
    arguments: [CellKind.document, .markdownView]
)
func readerInARowWithAGrowingTextKeepsTheirPlace(cells: CellKind) async throws {
    let window = try makeWindow()
    let page = PageWithList(
        OpenedList(cells: cells, rowCount: 1, lineCount: 100, hasTextBehindBar: true)
    )
    await page.layoutRows(1, compatibleWith: window.traitCollection)
    window.rootViewController = page
    window.isHidden = false
    await page.settle()
    page.list.contentOffset.y = 600
    await page.settle()
    let offset = page.list.contentOffset.y
    let height = page.list.contentSize.height
    await page.growText(ofRow: 0)

    try #require(page.list.contentSize.height > height + 40)
    #expect(abs(page.list.contentOffset.y - offset) < 1)
}

/// Only the space below the text of the first row is on screen, so the reader has not seen its new lines.
///
/// SwiftUI gives the text its new height before the list moves for it. All rows are on screen from the start,
/// because a list without an app measures its rows only a few times.
@MainActor
@Test("A reader just below a text that grows keeps their place")
func readerBelowAGrowingTextKeepsTheirPlace() async throws {
    let window = try makeWindow()
    let page = PageWithList(
        OpenedList(cells: .document, rowCount: 2, lineCount: 18, hasTextBehindBar: true)
    )
    await page.layoutRows(2, compatibleWith: window.traitCollection)
    window.rootViewController = page
    window.isHidden = false
    page.list.contentInset.bottom = 600
    await page.settle()
    let row = try #require(page.list.layoutAttributesForItem(at: IndexPath(item: 0, section: 0)))
    page.list.contentOffset.y = row.frame.maxY - page.list.contentInset.top - 4
    await page.settle()
    let offset = page.list.contentOffset.y
    let height = page.list.contentSize.height
    await page.growText(ofRow: 0)

    let growth = page.list.contentSize.height - height
    try #require(growth > 40)
    #expect(abs(page.list.contentOffset.y - offset - growth) < 1)
}

/// A list in the page of an app.
struct OpenedList {
    let cells: CellKind
    let rowCount: Int

    /// The lines in each row.
    var lineCount = 8
    var usesFlowLayout = false

    /// Whether the app scrolls the list to its end as it appears.
    var scrollsToEnd = true

    /// Whether the cells let the text pass behind the status bar, as the article on collection views shows it.
    var hasTextBehindBar = false
}

/// A page whose list can scroll to its end as it appears, as the article on collection views shows it.
private final class PageWithList: UIViewController, UICollectionViewDataSource {
    let list: UICollectionView
    private let cells: CellKind
    private let scrollsToEnd: Bool
    private let hasTextBehindBar: Bool
    private let documents: [MarkdownDocument]
    private var newRow: NewRow?
    private let newDocument = MarkdownDocument(
        String(repeating: "electroencephalographically ", count: 50)
    )

    /// Creates the page.
    ///
    /// Only one of the long words fits on a line, and the estimate of a height does not know that. So each row
    /// gets taller as it takes its height.
    init(_ opened: OpenedList) {
        cells = opened.cells
        scrollsToEnd = opened.scrollsToEnd
        hasTextBehindBar = opened.hasTextBehindBar
        let text = String(repeating: "electroencephalographically ", count: opened.lineCount)
        documents = (0..<opened.rowCount).map {
            MarkdownDocument("Row \($0) " + text, isComplete: false)
        }
        let layout: UICollectionViewLayout
        if opened.usesFlowLayout {
            let flow = UICollectionViewFlowLayout()
            flow.minimumLineSpacing = 0
            flow.estimatedItemSize = CGSize(width: LayoutSample.width, height: 44)
            layout = flow
        } else {
            var look = UICollectionLayoutListConfiguration(appearance: .plain)
            look.showsSeparators = false
            layout = UICollectionViewCompositionalLayout.list(using: look)
        }
        list = UICollectionView(frame: .zero, collectionViewLayout: layout)
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("The page is created in code only.")
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        list.register(MarkdownCell.self, forCellWithReuseIdentifier: "view")
        list.register(
            hasTextBehindBar ? HostedCell.self : UICollectionViewListCell.self,
            forCellWithReuseIdentifier: "hosted"
        )
        list.dataSource = self
        list.contentInsetAdjustmentBehavior = .never
        list.contentInset.top = 62
        list.frame = view.bounds
        list.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(list)
    }

    override func viewIsAppearing(_ animated: Bool) {
        super.viewIsAppearing(animated)
        guard scrollsToEnd else {
            return
        }
        list.layoutIfNeeded()
        let end = CGRect(x: 0, y: list.contentSize.height - 1, width: 1, height: 1)
        list.scrollRectToVisible(end, animated: false)
    }

    /// Lays out the documents of the first rows, while all others take their heights once they are on screen.
    func layoutRows(_ count: Int, compatibleWith traitCollection: UITraitCollection) async {
        for document in documents.prefix(max(0, count)) + [newDocument] {
            await document.prepareForDisplay(
                width: LayoutSample.width - (cells == .markdownView ? 0 : 32),
                configuration: MarkdownView().configuration,
                compatibleWith: traitCollection
            )
        }
        let appearance = MarkdownView().configuration.appearance(compatibleWith: traitCollection)
        for document in documents.dropFirst(max(0, count)) {
            document.setAppearance(appearance).layout.synchronousBudget = .zero
        }
    }

    /// Adds a tall row below the others, without a scroll.
    func addRow(_ row: NewRow) async {
        UIView.performWithoutAnimation {
            list.performBatchUpdates {
                newRow = row
                list.insertItems(at: [IndexPath(item: documents.count, section: 0)])
            }
        }
        await settle()
    }

    /// Adds two lines to the text of a row.
    func growText(ofRow row: Int) async {
        documents[row].append("electroencephalographically electroencephalographically ")
        await settle()
    }

    /// Lets the list take the heights of the documents on screen, in several frames.
    func settle() async {
        for _ in 0..<8 {
            view.window?.layoutIfNeeded()
            for document in documents {
                await document.storage?.layout.waitForLayout()
            }
            await withCheckedContinuation { continuation in
                NextFrame.main.schedule { continuation.resume() }
            }
        }
        view.window?.layoutIfNeeded()
    }

    func collectionView(_ collectionView: UICollectionView, numberOfItemsInSection section: Int)
        -> Int
    {
        documents.count + (newRow == nil ? 0 : 1)
    }

    func collectionView(_ collectionView: UICollectionView, cellForItemAt indexPath: IndexPath)
        -> UICollectionViewCell
    {
        let isNewView = indexPath.item == documents.count && newRow == .view
        let cell = collectionView.dequeueReusableCell(
            withReuseIdentifier: cells == .markdownView && !isNewView ? "view" : "hosted",
            for: indexPath
        )
        guard indexPath.item < documents.count else {
            if let cell = cell as? MarkdownCell {
                cell.markdownView.document = newDocument
            } else if let cell = cell as? UICollectionViewListCell {
                cell.contentConfiguration = UIHostingConfiguration {
                    Color.orange.frame(height: 1_200)
                }
            }
            return cell
        }
        let document = documents[indexPath.item]
        if let cell = cell as? MarkdownCell {
            cell.markdownView.document = document
        } else if let cell = cell as? UICollectionViewListCell {
            cell.contentConfiguration = UIHostingConfiguration { Markdown(document) }
        }
        return cell
    }
}

/// A cell in which SwiftUI does not move the text away from the status bar.
private final class HostedCell: UICollectionViewListCell {
    override var safeAreaInsets: UIEdgeInsets {
        .zero
    }
}

private final class MarkdownCell: UICollectionViewListCell {
    let markdownView = MarkdownView()

    override init(frame: CGRect) {
        super.init(frame: frame)
        markdownView.translatesAutoresizingMaskIntoConstraints = false
        contentView.addSubview(markdownView)
        NSLayoutConstraint.activate([
            markdownView.leadingAnchor.constraint(equalTo: contentView.leadingAnchor),
            markdownView.trailingAnchor.constraint(equalTo: contentView.trailingAnchor),
            markdownView.topAnchor.constraint(equalTo: contentView.topAnchor),
            markdownView.bottomAnchor.constraint(equalTo: contentView.bottomAnchor),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("The cell is created in code only.")
    }
}
