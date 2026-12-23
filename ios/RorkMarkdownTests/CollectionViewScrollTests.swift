import Testing
import UIKit

@testable import RorkMarkdown

@MainActor
@Test("A reader inside a reply keeps their text while the reply grows below or above it")
func readerInsideAGrowingReplyKeepsTheirText() async throws {
    let list = try await ListWithReply()
    list.view.contentOffset.y = list.end / 2
    let offset = list.view.contentOffset.y

    for count in 41...44 {
        await list.change { $0.update(text: titled(count), isComplete: false) }
        #expect(abs(list.view.contentOffset.y - offset) < 1)
    }

    let end = list.end
    var style = TextSize.standard.style
    style.headingPadding[0].top += 40
    await list.change { $0.layout.setStyle(style) }
    #expect(list.end > end)
    #expect(abs(list.view.contentOffset.y - offset - (list.end - end)) < 1)
}

@MainActor
@Test("A reader at the end of a collection view follows it as a reply grows")
func readerAtTheEndOfACollectionViewFollowsIt() async throws {
    let list = try await ListWithReply()
    list.view.contentOffset.y = list.end

    for count in 41...44 {
        let end = list.end
        await list.change { $0.update(text: titled(count), isComplete: false) }
        #expect(list.end > end)
        #expect(abs(list.view.contentOffset.y - list.end) < 1)
    }
}

@MainActor
@Test("A reader inside a reply keeps their text if the reply changes twice before its row grows")
func replyThatChangesTwiceBeforeItsRowGrowsKeepsTheText() async throws {
    let list = try await ListWithReply()
    list.view.contentOffset.y = list.end / 2
    let offset = list.view.contentOffset.y

    await list.changeView { $0.update(text: titled(41), isComplete: false) }
    list.view.layoutIfNeeded()
    await list.change { $0.update(text: titled(42), isComplete: false) }
    #expect(abs(list.view.contentOffset.y - offset) < 1)
}

/// Returns text with a title and a number of short paragraphs.
private func titled(_ count: Int) -> String {
    "# Title\n\n" + (0..<count).map { "Paragraph \($0)" }.joined(separator: "\n\n")
}

/// A collection view whose only row holds a streaming reply and gets the reply's height after each
/// change.
@MainActor
private final class ListWithReply {
    let view: UICollectionView
    private let layout = UICollectionViewFlowLayout()
    private let surface = MarkdownSurfaceView()
    private let window: UIWindow
    private let document = ReplyDocument(width: 320, style: TextSize.standard.style)
    private let source: UICollectionViewDiffableDataSource<Int, Int>

    init() async throws {
        window = try makeWindow()
        view = UICollectionView(
            frame: CGRect(x: 0, y: 0, width: 320, height: 480),
            collectionViewLayout: layout
        )
        view.contentInsetAdjustmentBehavior = .never
        surface.keepsVisibleContentInPlace = true
        surface.reply = document.layout
        let cell = UICollectionView.CellRegistration<UICollectionViewCell, Int> {
            [surface] cell, _, _ in
            surface.frame = cell.contentView.bounds
            cell.contentView.addSubview(surface)
        }
        source = UICollectionViewDiffableDataSource(collectionView: view) {
            $0.dequeueConfiguredReusableCell(using: cell, for: $1, item: $2)
        }
        window.addSubview(view)
        window.isHidden = false
        document.update(text: titled(40), isComplete: false)
        await document.layout.laidOut()
        layout.itemSize = CGSize(width: 320, height: document.layout.height)
        var snapshot = NSDiffableDataSourceSnapshot<Int, Int>()
        snapshot.appendSections([0])
        snapshot.appendItems([0])
        await source.apply(snapshot, animatingDifferences: false)
        window.layoutIfNeeded()
        try #require(end > 480)
    }

    /// The largest content offset at which the collection view rests.
    var end: CGFloat {
        view.contentSize.height - view.bounds.height
    }

    /// Changes the reply and gives its row the new height.
    ///
    /// A cell that sizes itself did not follow later heights of its view in the test runner (iOS 26.5
    /// simulator, 2026-12-23). So this does what UIKit does in an app for such a row that begins
    /// above the visible area. It resizes the view, moves the offset by the growth, and then lets
    /// the content and the cell take the new height.
    func change(_ update: (ReplyDocument) -> Void) async {
        await changeView(update)
        let growth = document.layout.height - layout.itemSize.height
        layout.itemSize.height += growth
        let context = UICollectionViewFlowLayoutInvalidationContext()
        context.contentOffsetAdjustment.y = growth
        layout.invalidateLayout(with: context)
        window.layoutIfNeeded()
    }

    /// Changes the reply and gives its view the new height, but not its row.
    func changeView(_ update: (ReplyDocument) -> Void) async {
        update(document)
        await document.layout.laidOut()
        surface.frame.size.height = document.layout.height
    }
}
