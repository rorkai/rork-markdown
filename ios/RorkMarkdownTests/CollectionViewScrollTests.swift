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
@Test("A reader at the end stays there at a new width before any reply has changed")
func readerAtTheEndStaysAtANewWidthBeforeAnyChange() async throws {
    let list = try await ListWithReply()
    list.surface.keepsVisibleContentInPlace = false
    list.view.contentOffset.y = list.end
    list.surface.keepsVisibleContentInPlace = true
    list.view.layoutIfNeeded()

    list.view.frame.size.width = 260
    list.surface.frame.size.width = 260
    list.growAboveTheReply(by: 200, movesOffset: false)
    await list.setWidth(260)
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

@MainActor
@Test("A reader in a reply that keeps its width stays there when the collection view gets wider")
func readerInAReplyThatKeepsItsWidthStaysAtANewWidth() async throws {
    let list = try await ListWithReply()
    list.view.contentOffset.y = list.end / 2
    let offset = list.view.contentOffset.y

    list.view.frame.size.width = 400
    list.growAboveTheReply(by: 200, movesOffset: false)
    #expect(abs(list.view.contentOffset.y - offset - 200) < 1)
}

@MainActor
@Test(
    "A reader at the end still follows a reply after rows around it changed their heights",
    arguments: [
        [0: 16], [1: 16], [3: 16], [0: 16, 3: 16],
        [0: -16], [1: -16], [3: -16], [0: -16, 3: 16],
    ] as [[Int: CGFloat]]
)
func readerAtTheEndFollowsAReplyAfterRowsChanged(growth: [Int: CGFloat]) async throws {
    let list = try await ListWithRowsAroundAReply()
    list.scrollToEnd()

    list.grow(growth)
    await list.stream(titled(12))
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
    #expect(!list.view.isScrollAnimating)

    await list.stream(titled(16))
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

@MainActor
@Test("A reader at the end sees each new line of a reply that begins on the screen")
func readerAtTheEndFollowsAReplyThatBeginsOnScreen() async throws {
    let list = try await ListWithRowsAroundAReply()
    list.scrollToEnd()

    for count in 9...12 {
        await list.stream(titled(count))
        #expect(abs(list.view.contentOffset.y - list.end) < 1)
    }
}

@MainActor
@Test("A reader who scrolls away from the end of a collection view stays there as rows grow")
func readerWhoLeftTheEndStaysAsRowsGrow() async throws {
    let list = try await ListWithRowsAroundAReply()
    list.scrollToEnd()
    list.view.contentOffset.y -= 60
    let offset = list.view.contentOffset.y

    list.grow([0: 16, 3: 16])
    await list.stream(titled(12))
    #expect(abs(list.view.contentOffset.y - offset - 16) < 1)
}

@MainActor
@Test(
    "A reader inside a reply keeps their text when its row gets other content below or above it",
    arguments: [false, true],
    [false, true]
)
func readerInsideAReplyKeepsTheirTextWhenItsRowGetsOtherContent(
    isAbove: Bool,
    isCentered: Bool
) async throws {
    let list = try await ListWithRowsAroundAReply()
    await list.stream(titled(40))
    list.scrollToEnd()
    list.view.contentOffset.y -= 300
    list.view.layoutIfNeeded()
    let offset = list.view.contentOffset.y
    list.addContentToTheRow(height: 50, isAbove: isAbove, isCentered: isCentered)

    #expect(abs(list.view.contentOffset.y - offset - (isAbove ? 50 : 0)) < 1)
}

@MainActor
@Test("A reader keeps the text below a bar when a reply that ends behind the bar gets buttons")
func readerBelowABarKeepsTheirTextWhenAReplyBehindItGetsButtons() async throws {
    let list = try await ListWithRowsAroundAReply()
    await list.stream(titled(40))
    list.grow([3: 600])
    list.view.contentInset.top = 80
    list.scrollToEnd(of: 2, showing: 100)
    list.scrollToEnd(of: 2, showing: 30)
    let offset = list.view.contentOffset.y
    list.addContentToTheRow(height: 50, isAbove: false, isCentered: true)

    #expect(abs(list.view.contentOffset.y - offset - 50) < 1)
}

@MainActor
@Test("A reader at the end of a chat that opens there stays there when a reply's row gets buttons")
func readerAtTheEndOfAChatThatOpensThereSeesButtonsBelowAReply() async throws {
    let list = try await ListWithRowsAroundAReply()
    await list.stream(titled(40))
    list.view.contentOffset.y = list.end
    list.view.layoutIfNeeded()
    list.grow([1: 16])
    list.addContentToTheRow(height: 50, isAbove: false, isCentered: true)

    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

@MainActor
@Test(
    "A scroll by the app from inside a reply to the end follows it as a row above gets shorter",
    arguments: [false, true]
)
func scrollFromInsideAReplyToTheEndFollowsIt(isFirstScroll: Bool) async throws {
    let list = try await ListWithRowsAroundAReply()
    await list.stream(titled(40))
    if !isFirstScroll {
        list.scrollToEnd()
    }
    list.view.contentOffset.y = list.end - 300
    list.view.layoutIfNeeded()
    if isFirstScroll {
        list.grow([3: 16])
    }

    list.view.contentOffset.y = list.end
    list.grow([1: -16])
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
    await list.stream(titled(44))
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

@MainActor
@Test("A reader keeps their text when a reply grows above its last lines on the screen")
func readerBelowTheLastLinesOfAReplyKeepsTheirText() async throws {
    let list = try await ListWithRowsAroundAReply()
    list.grow([3: 600])
    list.scrollToEnd(of: 2, showing: 20)
    let offset = list.view.contentOffset.y
    let height = list.view.contentSize.height

    var style = TextSize.standard.style
    style.headingPadding[0].top += 72
    await list.change { $0.layout.setStyle(style) }
    let growth = list.view.contentSize.height - height
    #expect(growth > 60)
    #expect(abs(list.view.contentOffset.y - offset - growth) < 1)
}

@MainActor
@Test("A reader keeps their text when a reply shrinks above its last lines on the screen")
func readerBelowTheLastLinesOfAShrinkingReplyKeepsTheirText() async throws {
    let list = try await ListWithRowsAroundAReply()
    var style = TextSize.standard.style
    style.headingPadding[0].top += 72
    await list.change { $0.layout.setStyle(style) }
    list.grow([3: 600])
    list.scrollToEnd(of: 2, showing: 20)
    let offset = list.view.contentOffset.y
    let height = list.view.contentSize.height

    await list.change({ $0.layout.setStyle(TextSize.standard.style) }, rowMovesFirst: true)
    let growth = list.view.contentSize.height - height
    #expect(growth < -60)
    #expect(abs(list.view.contentOffset.y - offset - growth) < 1)
}

@MainActor
@Test(
    "A reply that grows leaves an animated scroll away from the end of a collection view alone",
    arguments: [false, true]
)
func replyLeavesAnAnimatedScrollFromTheEndAlone(rowMovesFirst: Bool) async throws {
    let list = try await ListWithRowsAroundAReply()
    await list.stream(titled(40))
    list.scrollToEnd()
    await list.layOut { $0.update(text: titled(41), isComplete: false) }

    list.view.setContentOffset(.zero, animated: true)
    try #require(list.view.isScrollAnimating)
    list.resizeReply(rowMovesFirst: rowMovesFirst)
    #expect(list.view.isScrollAnimating)
}

@MainActor
@Test(
    "A reader follows the end of a list that puts its offset back once, but not twice",
    arguments: [false, true]
)
func readerFollowsAListThatPutsItsOffsetBack(rowMovesFirst: Bool) async throws {
    let list = try await ListWithRowsAroundAReply()
    await list.stream(titled(40))
    list.scrollToEnd()
    let offset = list.view.contentOffset.y
    await list.layOut { $0.update(text: titled(41), isComplete: false) }
    list.resizeReply(rowMovesFirst: rowMovesFirst)
    try #require(list.view.contentOffset.y > offset)

    list.view.contentOffset.y = offset
    list.view.layoutIfNeeded()
    #expect(abs(list.view.contentOffset.y - list.end) < 1)

    list.view.contentOffset.y = offset
    await list.stream(titled(42))
    #expect(abs(list.view.contentOffset.y - offset) < 1)
}

@MainActor
@Test("A reader follows the end of a list that puts its offset back at the same height again")
func readerFollowsAListThatPutsItsOffsetBackAgain() async throws {
    let list = try await ListWithRowsAroundAReply()
    await list.stream(titled(40))
    list.scrollToEnd()
    for _ in 0..<2 {
        let offset = list.view.contentOffset.y
        await list.layOut { $0.update(text: titled(41), isComplete: false) }
        list.resizeReply()
        try #require(list.view.contentOffset.y > offset)
        list.view.contentOffset.y = offset
        list.view.layoutIfNeeded()
        #expect(abs(list.view.contentOffset.y - list.end) < 1)
        await list.stream(titled(40))
    }
}

@MainActor
@Test("An app can scroll back later to where a list was before it followed the end")
func appScrollsBackAfterAListFollowedTheEnd() async throws {
    let list = try await ListWithRowsAroundAReply()
    await list.stream(titled(40))
    list.scrollToEnd()
    let offset = list.view.contentOffset.y
    await list.stream(titled(41))
    try #require(list.view.contentOffset.y > offset)

    await list.layOut { $0.update(text: titled(42), isComplete: false) }
    list.view.contentOffset.y = offset
    list.resizeReply()
    #expect(abs(list.view.contentOffset.y - offset) < 1)
}

@MainActor
@Test("A reply that stopped a return to the end leaves the next animated scroll alone")
func replyLeavesAnAnimatedScrollAfterAReturnToTheEndAlone() async throws {
    let list = try await ListWithRowsAroundAReply()
    list.scrollToEnd()
    await list.stream(titled(9))
    await list.layOut { $0.update(text: titled(10), isComplete: false) }
    list.view.contentOffset.y = list.end + 40
    list.view.setContentOffset(CGPoint(x: 0, y: list.end), animated: true)
    list.resizeReplyView()
    try #require(!list.view.isScrollAnimating)

    list.view.setContentOffset(.zero, animated: true)
    try #require(list.view.isScrollAnimating)
    list.resizeReplyRow()
    #expect(list.view.isScrollAnimating)
}

extension SelectionTests {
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

/// A collection view with a streaming reply in row 2, whose other rows are empty.
///
/// At its end, row 0 lies above the screen, row 1 at its top edge, and row 3 below the reply.
@MainActor
private final class ListWithRowsAroundAReply {
    let view: UICollectionView
    private let layout = RowLayout()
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
            [surface] cell, _, row in
            if row == 2 {
                surface.frame = cell.contentView.bounds
                cell.contentView.addSubview(surface)
            }
        }
        source = UICollectionViewDiffableDataSource(collectionView: view) {
            $0.dequeueConfiguredReusableCell(using: cell, for: $1, item: $2)
        }
        window.addSubview(view)
        window.isHidden = false
        document.update(text: titled(8), isComplete: false)
        await document.layout.laidOut()
        layout.heights = [200, 400, document.layout.height, 100]
        var snapshot = NSDiffableDataSourceSnapshot<Int, Int>()
        snapshot.appendSections([0])
        snapshot.appendItems(Array(0..<4))
        await source.apply(snapshot, animatingDifferences: false)
        window.layoutIfNeeded()
        try #require(end > 200 && end < 600)
    }

    /// The largest content offset at which the collection view rests.
    var end: CGFloat {
        view.contentSize.height - view.bounds.height
    }

    /// Scrolls to the end once the reply shows, so that its view sees the reader get there.
    func scrollToEnd() {
        view.contentOffset.y = end - 50
        window.layoutIfNeeded()
        view.contentOffset.y = end
        window.layoutIfNeeded()
    }

    /// Scrolls until only the last points of a row show at the top of the screen.
    func scrollToEnd(of row: Int, showing points: CGFloat) {
        view.contentOffset.y = layout.top(ofRow: row + 1) - points
        window.layoutIfNeeded()
    }

    /// Changes the heights of rows by the given points as UIKit does for rows that size themselves.
    ///
    /// UIKit first moves the offset by the growth of the rows that begin above the visible area.
    func grow(_ growth: [Int: CGFloat]) {
        let context = UICollectionViewLayoutInvalidationContext()
        context.contentOffsetAdjustment.y =
            growth
            .filter { layout.top(ofRow: $0.key) <= view.contentOffset.y }
            .reduce(0) { $0 + $1.value }
        for (row, points) in growth {
            layout.heights[row] += points
        }
        layout.invalidateLayout(with: context)
        window.layoutIfNeeded()
    }

    /// Changes the text of the reply and gives its view and its row the new height.
    func stream(_ text: String) async {
        await change { $0.update(text: text, isComplete: false) }
    }

    /// Changes the reply and gives its view and its row the new height.
    func change(_ update: (ReplyDocument) -> Void, rowMovesFirst: Bool = false) async {
        await layOut(update)
        resizeReply(rowMovesFirst: rowMovesFirst)
    }

    /// Changes the reply and waits for its layout, but leaves its view and its row as they are.
    func layOut(_ update: (ReplyDocument) -> Void) async {
        update(document)
        await document.layout.laidOut()
    }

    /// Gives the view of the reply the height of its layout, and then its row.
    ///
    /// The view of a row that sizes itself lays out at its new height before the row takes it. UIKit
    /// can also move the offset for the row before that.
    func resizeReply(rowMovesFirst: Bool = false) {
        if rowMovesFirst {
            surface.frame.size.height = document.layout.height
        } else {
            resizeReplyView()
        }
        resizeReplyRow()
    }

    /// Gives the view of the reply the height of its layout, but not its row.
    func resizeReplyView() {
        surface.frame.size.height = document.layout.height
        surface.layoutIfNeeded()
    }

    /// Makes the row of the reply taller for other content below or above the reply, such as a row
    /// of buttons.
    ///
    /// A cell with a hosting configuration centers the taller content until it takes the new height
    /// itself.
    func addContentToTheRow(height: CGFloat, isAbove: Bool, isCentered: Bool) {
        let top = surface.frame.minY + (isAbove ? height : 0)
        surface.frame.origin.y = isCentered ? top - height / 2 : top
        surface.setNeedsLayout()
        surface.layoutIfNeeded()
        grow([2: height])
        surface.frame.origin.y = top
        surface.setNeedsLayout()
        window.layoutIfNeeded()
    }

    /// Gives the row of the reply the height of its layout.
    func resizeReplyRow() {
        grow([2: document.layout.height - layout.heights[2]])
    }
}

/// A layout that puts rows of given heights below each other.
private final class RowLayout: UICollectionViewLayout {
    var heights: [CGFloat] = []

    override var collectionViewContentSize: CGSize {
        CGSize(width: 320, height: top(ofRow: heights.count))
    }

    /// Returns the distance from the top of the content to a row, or to its end for the number of
    /// rows.
    func top(ofRow row: Int) -> CGFloat {
        heights[..<row].reduce(0, +)
    }

    override func layoutAttributesForItem(
        at indexPath: IndexPath
    ) -> UICollectionViewLayoutAttributes? {
        let attributes = UICollectionViewLayoutAttributes(forCellWith: indexPath)
        let row = indexPath.item
        attributes.frame = CGRect(x: 0, y: top(ofRow: row), width: 320, height: heights[row])
        return attributes
    }

    override func layoutAttributesForElements(
        in rect: CGRect
    ) -> [UICollectionViewLayoutAttributes]? {
        heights.indices
            .compactMap { layoutAttributesForItem(at: IndexPath(item: $0, section: 0)) }
            .filter { $0.frame.intersects(rect) }
    }
}
