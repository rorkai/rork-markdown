import Testing
import UIKit

@testable import RorkMarkdown

@MainActor
@Test(
    "A page of finished documents leaves a reader at the end in place",
    arguments: ListKind.allCases
)
func pageOfFinishedDocumentsLeavesTheReaderInPlace(kind: ListKind) async throws {
    let list = try await ListOfDocuments(kind: kind)
    let distance = list.distanceFromTop(ofRow: 7)
    await list.addRows((0..<6).map { MarkdownDocument(paragraphs(1 + $0 % 4)) })

    #expect(abs(list.distanceFromTop(ofRow: 7) - distance) < 1)
}

@MainActor
@Test("A reader above new rows keeps their text when the phone turns")
func readerAboveNewRowsKeepsTheirTextInATurn() async throws {
    let list = try await ListOfDocuments(kind: .collectionView)
    await list.addRows((0..<6).map { MarkdownDocument(paragraphs(1 + $0 % 4)) })
    await list.setWidth(480)

    #expect(list.distanceFromTop(ofRow: 7) < 1)
    #expect(list.distanceFromTop(ofRow: 8) > 0)
}

@MainActor
@Test(
    "A new row whose text still arrives takes a reader at the end along",
    arguments: ListKind.allCases
)
func openDocumentInANewRowTakesTheReaderAlong(kind: ListKind) async throws {
    let list = try await ListOfDocuments(kind: kind)
    let answer = MarkdownDocument(isComplete: false)
    await list.addRows([answer])
    try await list.write(answer)

    #expect(abs(list.end - list.view.contentOffset.y) < 1)
}

@MainActor
@Test(
    "The answer takes the reader along after the app scrolls to it",
    arguments: ListKind.allCases
)
func answerTakesTheReaderAlongAfterAScroll(kind: ListKind) async throws {
    let list = try await ListOfDocuments(kind: kind)
    let answer = MarkdownDocument(isComplete: false)
    await list.addRows([MarkdownDocument("One more question"), answer]) {
        $0.layoutIfNeeded()
        let end = CGRect(x: 0, y: $0.contentSize.height - 1, width: 1, height: 1)
        $0.scrollRectToVisible(end, animated: false)
    }
    try await list.write(answer)

    #expect(abs(list.end - list.view.contentOffset.y) < 1)
}

@MainActor
@Test("Rows that the app adds above keep a reader at the end there", arguments: ListKind.allCases)
func rowsAboveKeepTheReaderAtTheEnd(kind: ListKind) async throws {
    let list = try await ListOfDocuments(kind: kind)
    await list.addRows((0..<6).map { MarkdownDocument(paragraphs(1 + $0 % 4)) }, at: 0)

    #expect(abs(list.end - list.view.contentOffset.y) < 1)
}

private func paragraphs(_ count: Int) -> String {
    let sentences = String(repeating: "The gauge was clean at the visit. ", count: 9)
    return (0..<count).map { "Paragraph \($0). " + sentences }.joined(separator: "\n\n")
}

/// The class of a list with rows that size themselves.
enum ListKind: CaseIterable {
    case collectionView
    case tableView
}

/// A list with a ``MarkdownView`` in each row, whose reader is at its end.
///
/// No document has grown since. A bar covers the bottom of the list, so a new row begins behind it and has a
/// cell at once.
@MainActor
private final class ListOfDocuments: NSObject, UITableViewDataSource, UICollectionViewDataSource {
    let view: UIScrollView
    private var documents = (0..<8).map { MarkdownDocument("Row \($0)\n\n" + paragraphs(3)) }
    private let window: UIWindow

    init(kind: ListKind) async throws {
        window = try makeWindow()
        let frame = CGRect(x: 0, y: 0, width: 320, height: 480)
        switch kind {
        case .collectionView:
            var look = UICollectionLayoutListConfiguration(appearance: .plain)
            look.showsSeparators = false
            view = UICollectionView(
                frame: frame,
                collectionViewLayout: UICollectionViewCompositionalLayout.list(using: look)
            )
        case .tableView:
            view = UITableView(frame: frame)
        }
        super.init()
        view.contentInsetAdjustmentBehavior = .never
        view.contentInset.bottom = 40
        if let table = view as? UITableView {
            table.separatorStyle = .none
            table.register(TableCell.self, forCellReuseIdentifier: "row")
            table.dataSource = self
        } else if let list = view as? UICollectionView {
            list.register(ListCell.self, forCellWithReuseIdentifier: "row")
            list.dataSource = self
        }
        window.addSubview(view)
        window.isHidden = false
        for _ in 0..<4 {
            await settle()
            view.contentOffset.y = max(0, end)
        }
        await settle()
        try #require(end > 480 && abs(view.contentOffset.y - end) < 1)
    }

    /// The largest content offset at which the list rests.
    var end: CGFloat {
        view.contentSize.height + view.contentInset.bottom - view.bounds.height
    }

    /// Adds rows below the others, or from an index on, and lets the app scroll in the same moment.
    func addRows(
        _ added: [MarkdownDocument],
        at index: Int? = nil,
        scroll: (UIScrollView) -> Void = { _ in }
    ) async {
        let index = index ?? documents.count
        documents.insert(contentsOf: added, at: index)
        let paths = added.indices.map { IndexPath(row: index + $0, section: 0) }
        (view as? UITableView)?.insertRows(at: paths, with: .none)
        (view as? UICollectionView)?.insertItems(at: paths)
        scroll(view)
        await settle()
    }

    /// Gives the list another width.
    func setWidth(_ width: CGFloat) async {
        view.frame.size.width = width
        await settle()
    }

    /// Writes an answer in several parts and ends it.
    func write(_ answer: MarkdownDocument) async throws {
        for _ in 0..<12 {
            answer.append("Some more words that need a line. ")
            await settle()
        }
        answer.finish()
        await settle()
    }

    /// Returns how far below the top of the list a row begins, which is less than 0 if the row begins
    /// above it.
    func distanceFromTop(ofRow row: Int) -> CGFloat {
        let path = IndexPath(row: row, section: 0)
        let frame =
            (view as? UITableView)?.rectForRow(at: path)
            ?? (view as? UICollectionView)?.layoutAttributesForItem(at: path)?.frame
        return (frame?.minY ?? 0) - view.contentOffset.y
    }

    /// Lets the list take the exact heights of the documents on screen, in several frames.
    private func settle() async {
        for _ in 0..<4 {
            window.layoutIfNeeded()
            for document in documents {
                await document.storage?.layout.waitForLayout()
            }
            await Task.yield()
            await withCheckedContinuation { continuation in
                NextFrame.main.schedule { continuation.resume() }
            }
        }
        window.layoutIfNeeded()
    }

    func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        documents.count
    }

    func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: "row", for: indexPath)
        (cell as? TableCell)?.markdownView.document = documents[indexPath.row]
        return cell
    }

    func collectionView(_ collectionView: UICollectionView, numberOfItemsInSection section: Int)
        -> Int
    {
        documents.count
    }

    func collectionView(_ collectionView: UICollectionView, cellForItemAt indexPath: IndexPath)
        -> UICollectionViewCell
    {
        let cell = collectionView.dequeueReusableCell(withReuseIdentifier: "row", for: indexPath)
        (cell as? ListCell)?.markdownView.document = documents[indexPath.item]
        return cell
    }

    private final class TableCell: UITableViewCell {
        let markdownView = MarkdownView()

        override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
            super.init(style: style, reuseIdentifier: reuseIdentifier)
            contentView.fill(with: markdownView)
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) {
            fatalError("The cell is created in code only.")
        }
    }

    private final class ListCell: UICollectionViewListCell {
        let markdownView = MarkdownView()

        override init(frame: CGRect) {
            super.init(frame: frame)
            contentView.fill(with: markdownView)
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) {
            fatalError("The cell is created in code only.")
        }
    }
}

extension UIView {
    /// Adds a Markdown view that takes the whole area of the view.
    fileprivate func fill(with markdownView: MarkdownView) {
        markdownView.preferredMaxLayoutWidth = 320
        markdownView.translatesAutoresizingMaskIntoConstraints = false
        addSubview(markdownView)
        NSLayoutConstraint.activate([
            markdownView.leadingAnchor.constraint(equalTo: leadingAnchor),
            markdownView.trailingAnchor.constraint(equalTo: trailingAnchor),
            markdownView.topAnchor.constraint(equalTo: topAnchor),
            markdownView.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])
    }
}
