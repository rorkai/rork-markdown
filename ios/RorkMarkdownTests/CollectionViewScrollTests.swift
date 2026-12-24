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

@MainActor
@Test("A reader at the end of a collection view follows it after content above them grew")
func readerAtTheEndFollowsItAfterContentAboveGrew() async throws {
    let list = try await ListWithReply()
    list.view.contentOffset.y = list.end

    list.growAboveTheReply()
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
    await list.change { $0.update(text: titled(41), isComplete: false) }
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

@MainActor
@Test("A reply in a hidden cell of a collection view does not move the reader")
func replyInAHiddenCellKeepsTheOffset() async throws {
    let list = try await ListWithReply()
    list.view.contentOffset.y = list.end / 2
    let offset = list.view.contentOffset.y

    list.view.visibleCells.first?.isHidden = true
    var style = TextSize.standard.style
    style.headingPadding[0].top += 40
    await list.changeView { $0.layout.setStyle(style) }
    list.view.layoutIfNeeded()
    #expect(list.view.contentOffset.y == offset)
}

@MainActor
@Test("A reader keeps their text when rows push it off the screen after a new width")
func textThatLeavesTheScreenAfterANewWidthStays() async throws {
    let list = try await ListWithReply()
    list.view.contentOffset.y = list.end / 2
    await list.setWidth(300)
    let offset = list.view.contentOffset.y

    list.growAboveTheReply(by: 2_000, movesOffset: false)
    #expect(abs(list.view.contentOffset.y - offset - 2_000) < 1)
}

@MainActor
@Test("A selection stays when a collection view gets another width")
func selectionStaysAtANewWidth() async throws {
    let list = try await ListWithReply()
    list.surface.allowsTextSelection = true
    let title = try #require(list.surface.reply?.textStart)
    let end = ReplyTextPosition(unit: title.unit, offset: 5)
    list.surface.selection = (title, end)
    list.view.contentOffset.y = list.end / 2

    await list.setWidth(300)
    #expect(list.surface.selection?.start == title)
    #expect(list.surface.selection?.end == end)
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
    let surface = MarkdownSurfaceView()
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

    /// Gives the collection view, its row and the reply another width.
    func setWidth(_ width: CGFloat) async {
        view.frame.size.width = width
        surface.frame.size.width = width
        layout.itemSize = CGSize(width: width, height: document.layout.height)
        window.layoutIfNeeded()
        await document.layout.laidOut()
        window.layoutIfNeeded()
    }

    /// Adds space above the row, as a row there does when it grows.
    ///
    /// UIKit moves the offset by the growth of a row above the visible area before that row grows.
    /// While the rows take a new width, it can leave the offset where it is.
    func growAboveTheReply(by growth: CGFloat = 50, movesOffset: Bool = true) {
        layout.sectionInset.top += growth
        let context = UICollectionViewFlowLayoutInvalidationContext()
        context.contentOffsetAdjustment.y = movesOffset ? growth : 0
        layout.invalidateLayout(with: context)
        window.layoutIfNeeded()
    }
}
