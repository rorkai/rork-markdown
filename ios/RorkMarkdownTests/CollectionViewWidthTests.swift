import SwiftUI
import Testing
import UIKit

@testable import RorkMarkdown

@MainActor
@Test("A reader just above a document still sees it after a collection view gets another width")
func readerAboveADocumentKeepsItAtANewWidth() async throws {
    let list = try await ListOfDocuments()
    try await list.scroll(toRow: 1, distanceFromTop: -4)
    list.turn()

    let top = try #require(list.top(ofRow: 1))
    #expect(abs(top - list.view.contentOffset.y - 4) < 1)
}

@MainActor
@Test(
    "A reader at the end of a collection view stays there when it gets another width",
    arguments: [DocumentLength.long, .short]
)
private func readerAtTheEndOfACollectionViewStaysAtANewWidth(length: DocumentLength) async throws {
    let list = try await ListOfDocuments(length)
    try await list.scroll(toRow: 5, distanceFromTop: 0)
    list.view.contentOffset.y = list.end
    list.turn()
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

@MainActor
@Test("A long document gives its row the new height only after a collection view has turned")
func rowTakesItsNewHeightAfterATurn() async throws {
    let list = try await ListOfDocuments()
    let layout = try await list.showDocument(inRow: 1)
    let height = layout.height
    var rowHeight: CGFloat?
    await list.turnWithAnimation {
        rowHeight = list.cell(ofRow: 1)?.bounds.height
    }
    try #require(!layout.keepsHeightsOffScreen)
    await layout.waitForLayout()

    #expect(try #require(rowHeight) - layout.height > (height - layout.height) / 3)
    #expect(list.cell(ofRow: 1)?.takesANewHeightAtOnce == true)
    #expect(!layout.isHeightEstimated)
}

@MainActor
@Test("The end of a long document starts a turn within a line of its place for a reader there")
func endOfADocumentStaysInPlaceWhenATurnStarts() async throws {
    let list = try await ListOfDocuments()
    _ = try await list.showDocument(inRow: 5)
    list.view.contentOffset.y = list.end
    let distance = try #require(list.distanceOfLastLineFromBottom)
    list.startTurn()
    let distanceAtStart = try #require(list.distanceOfLastLineFromBottom)
    let lineHeight = UIFont.preferredFont(forTextStyle: .body).lineHeight
    #expect(abs(distanceAtStart - distance) < lineHeight)
}

@MainActor
@Test("A reader who holds the end of a long document starts a turn at their place")
func readerWhoHoldsTheEndStaysInPlaceWhenATurnStarts() async throws {
    let list = try await ListOfDocuments()
    _ = try await list.showDocument(inRow: 5)
    list.view.contentOffset.y = list.end
    list.view.scroll = .finger
    let distance = try #require(list.distanceOfFirstLineFromTop)
    list.startTurn()
    #expect(abs(try #require(list.distanceOfFirstLineFromTop) - distance) < 1)
}

/// The code below the line gets no taller at the smaller width, so it does not fill the taller list.
@MainActor
@Test("A line that moves down in a turn starts at its place")
func lineThatMovesDownInATurnStartsAtItsPlace() async throws {
    let list = try await ListOfDocuments(.endsInCode, isWide: true)
    let layout = try await list.showDocument(inRow: 5)
    list.view.contentOffset.y = list.end - 20
    let distance = try #require(list.distanceOfFirstLineFromTop)
    list.startTurn()
    let finalDistance = try #require(list.top(ofRow: 5)) + layout.anchor - list.view.contentOffset.y
    try #require(finalDistance > 40)
    #expect(abs(try #require(list.distanceOfFirstLineFromTop) - distance) < 1)
}

/// The first line starts a little below its place, because the cell has more room for the text while
/// it still has its earlier height.
@MainActor
@Test("The first line of a document that fits on the screen starts a turn near its place")
func documentThatFitsStaysAtTheTopWhenATurnStarts() async throws {
    let list = try await ListOfDocuments(.short, rows: 1)
    try await list.waitForExactHeights()
    let height = try #require(list.cell(ofRow: 0)).bounds.height
    try #require(height < list.view.bounds.height)
    let distance = try #require(list.distanceOfFirstLineFromTop)
    list.startTurn()
    let lostHeight = height - (try #require(list.cell(ofRow: 0)).bounds.height)
    try #require(lostHeight > 0)
    #expect(abs(try #require(list.distanceOfFirstLineFromTop) - distance) < lostHeight / 2)
}

/// The views scroll to the new end, so another line is at the top when the turn ends.
@MainActor
@Test("The first line of a list that no longer fits on the screen starts a turn near its place")
func documentThatNoLongerFitsStartsATurnNearItsPlace() async throws {
    let list = try await ListOfDocuments(.fitsAtTheSmallerWidth, rows: 1)
    try await list.waitForExactHeights()
    try #require(list.end < 0)
    let distance = try #require(list.distanceOfTextFromTop)
    list.startTurn()
    let scrolled = list.view.contentOffset.y
    try #require(scrolled > 100)
    #expect(abs(try #require(list.distanceOfTextFromTop) - distance) < scrolled / 4)
}

/// The list animates the scroll, so the line that is at the top afterwards starts above the screen.
@MainActor
@Test("A list that the app scrolls in a turn starts where it was", arguments: [false, true])
func listThatTheAppScrollsStartsATurnWhereItWas(performsLayoutFirst: Bool) async throws {
    let list = try await ListOfDocuments()
    _ = try await list.showDocument(inRow: 5)
    list.view.contentOffset.y = list.end - 400
    list.startTurn {
        if performsLayoutFirst {
            list.view.layoutIfNeeded()
        }
        list.view.contentOffset.y -= 300
    }
    #expect(try #require(list.distanceOfFirstLineFromTop) < -100)
}

/// What ends the turn of a collection view for a document before the animation is over.
private enum EarlyEnd: CaseIterable {
    /// UIKit or the app removes the animation.
    case animationIsRemoved

    /// The view of the document leaves the window.
    case viewLeavesTheWindow

    /// The cell shows another document.
    case cellGetsAnotherDocument

    /// The reader puts a finger on the collection view and lifts it again.
    case fingerLands
}

@MainActor
@Test("A long document takes its new height if a turn ends early", arguments: EarlyEnd.allCases)
private func documentTakesItsNewHeightIfATurnEndsEarly(end: EarlyEnd) async throws {
    let list = try await ListOfDocuments()
    let layout = try await list.showDocument(inRow: 1)
    list.startTurn()
    try #require(layout.keepsHeightsOffScreen)
    switch end {
    case .animationIsRemoved:
        list.view.layer.removeAllAnimations()
    case .viewLeavesTheWindow:
        list.view.removeFromSuperview()
    case .cellGetsAnotherDocument:
        try #require(try list.showOtherDocument(inRow: 1) === layout)
    case .fingerLands:
        list.view.scroll = .finger
    }
    await mainRunLoopSleeps(times: 2)
    try #require(!layout.keepsHeightsOffScreen || end == .cellGetsAnotherDocument)
    list.view.scroll = nil
    await layout.waitForLayout()
    #expect(layout.width > 320)
    #expect(!layout.isHeightEstimated)
}

@MainActor
@Test(
    "A long document takes its new height at once if the reader scrolls when a turn begins",
    arguments: Scroll.allCases
)
private func documentTakesItsNewHeightAtOnceInAScroll(scroll: Scroll) async throws {
    let list = try await ListOfDocuments()
    let layout = try await list.showDocument(inRow: 1)
    list.view.scroll = scroll
    list.startTurn()
    #expect(!layout.keepsHeightsOffScreen)
}

@MainActor
@Test("A long document has its earlier height again after a second turn during the first")
func documentHasItsEarlierHeightAfterASecondTurn() async throws {
    let list = try await ListOfDocuments()
    let layout = try await list.showDocument(inRow: 1)
    let height = layout.height
    list.startTurn()
    list.startTurn()
    #expect(abs(layout.height - height) < height / 10)
    list.view.layer.removeAllAnimations()
    await mainRunLoopSleeps(times: 2)
    try #require(!layout.keepsHeightsOffScreen)
    await layout.waitForLayout()
    #expect(abs(layout.height - height) < 1)
}

@MainActor
@Test("A long document takes its new height at once if the list does not animate to a larger width")
func documentTakesItsNewHeightAtOnce() async throws {
    let list = try await ListOfDocuments()
    let layout = try await list.showDocument(inRow: 1)
    list.turn()
    #expect(!layout.keepsHeightsOffScreen)
    list.startTurn()
    #expect(!layout.keepsHeightsOffScreen)
}

@MainActor
@Test("A long document takes its new height at once if the app sets the content offset")
func documentTakesItsNewHeightAtOnceForAnAppThatScrolls() async throws {
    let list = try await ListOfDocuments(adjustsScroll: false)
    let layout = try await list.showDocument(inRow: 1)
    list.startTurn()
    #expect(!layout.keepsHeightsOffScreen)
}

/// The paragraph has six lines at the new width, so a sixth of its height is one line.
@MainActor
@Test(
    "A reader inside a long document keeps their line when a collection view turns",
    arguments: [false, true]
)
func readerInsideADocumentKeepsTheirLineInATurn(scrollsMeanwhile: Bool) async throws {
    let list = try await ListOfDocuments()
    let height = try await list.showDocument(inRow: 1).height
    try await list.scroll(toRow: 1, distanceFromTop: height - 500)
    var place = try #require(list.placeInText(ofRow: 1))
    await list.turnWithAnimation {
        if scrollsMeanwhile {
            list.view.contentOffset.y += 20
            place = list.placeInText(ofRow: 1) ?? place
        }
    }
    await list.settle()
    let newPlace = try #require(list.placeInText(ofRow: 1))
    #expect(newPlace.paragraph == place.paragraph)
    #expect(abs(newPlace.part - place.part) < 1.0 / 6)
}

/// How much text the documents of a list have.
///
/// ``long`` and ``short`` are taller than the list. A turn to the larger width makes them shorter by
/// more than the list's height, so the reader at the end is past the new end until a view scrolls.
private enum DocumentLength {
    /// So much that a document first shows with an estimated height.
    case long

    /// So little, in a large font, that a document has its exact height in its first frame.
    case short

    /// As much as ``long``, but with a block of code at the end.
    case endsInCode

    /// So little that all of it is on screen at the smaller width, but not at the larger one, where
    /// the list is less tall.
    case fitsAtTheSmallerWidth
}

/// How the reader scrolls a collection view.
private enum Scroll: CaseIterable {
    /// A finger is on the collection view.
    case finger

    /// The finger has lifted, and the collection view slows down.
    case deceleration
}

/// A collection view that says how the reader scrolls it, because a test cannot make a touch.
private final class ScrolledCollectionView: UICollectionView {
    /// How the reader scrolls the collection view, or `nil` if it is at rest.
    var scroll: Scroll?

    override var isTracking: Bool { scroll == .finger }
    override var isDecelerating: Bool { scroll == .deceleration }
}

/// A cell that looks the same under the status bar as below it.
///
/// `ShowingAConversationInACollectionView.md` says why a list without content insets needs it.
private final class MessageCell: UICollectionViewListCell {
    /// Whether the cell was told to measure its content again while animations were off.
    ///
    /// UIKit animates the new height if the cell was only told while they were on.
    private(set) var takesANewHeightAtOnce = false

    override var safeAreaInsets: UIEdgeInsets { .zero }

    override func invalidateIntrinsicContentSize() {
        takesANewHeightAtOnce = takesANewHeightAtOnce || !UIView.areAnimationsEnabled
        super.invalidateIntrinsicContentSize()
    }
}

/// A collection view whose rows size themselves, with a short question above each tall document.
///
/// A test turns it only once, because `docs/Testing.md` says that its cells follow only the first
/// two changes of their height in the test runner.
@MainActor
private final class ListOfDocuments {
    /// The margin above and below the document of each row.
    private static let margin: CGFloat = 60

    let view: ScrolledCollectionView
    private let adjustsScroll: Bool
    private let window: UIWindow
    private let source: UICollectionViewDiffableDataSource<Int, Int>

    init(
        _ length: DocumentLength = .long,
        rows: Int = 6,
        isWide: Bool = false,
        adjustsScroll: Bool = true
    ) async throws {
        self.adjustsScroll = adjustsScroll
        window = try makeWindow()
        view = ScrolledCollectionView(
            frame: CGRect(x: 0, y: 0, width: isWide ? 640 : 320, height: isWide ? 320 : 640),
            collectionViewLayout: UICollectionViewCompositionalLayout.list(
                using: UICollectionLayoutListConfiguration(appearance: .plain)
            )
        )
        view.contentInsetAdjustmentBehavior = .never
        let cell = UICollectionView.CellRegistration<MessageCell, Int> { cell, _, row in
            cell.contentConfiguration = Self.content(
                ofRow: row,
                length,
                adjustsScroll: adjustsScroll
            )
        }
        source = UICollectionViewDiffableDataSource(collectionView: view) {
            $0.dequeueConfiguredReusableCell(using: cell, for: $1, item: $2)
        }
        window.addSubview(view)
        window.isHidden = false
        var snapshot = NSDiffableDataSourceSnapshot<Int, Int>()
        snapshot.appendSections([0])
        snapshot.appendItems(Array(0..<rows))
        await source.apply(snapshot, animatingDifferences: false)
        await settle()
    }

    private static func content(
        ofRow row: Int,
        _ length: DocumentLength,
        adjustsScroll: Bool
    ) -> some UIContentConfiguration {
        UIHostingConfiguration {
            Markdown(text(ofRow: row, length))
                .font(length == .short ? .system(size: 60) : .body)
                .markdownScrollAdjustmentDisabled(!adjustsScroll)
                .dynamicTypeSize(.large)
        }
        .margins(.vertical, margin)
    }

    private static func text(ofRow row: Int, _ length: DocumentLength) -> String {
        let sentence = "The gauge was clean at the visit. "
        let code = { "\n\n```\n" + String(repeating: "print(level)\n", count: $0) + "```" }
        guard length != .fitsAtTheSmallerWidth else {
            return sentence + code(15)
        }
        guard !row.isMultiple(of: 2) else {
            return "Question \(row) about the gauge at the lake?"
        }
        guard length != .short else {
            return String(repeating: sentence, count: 8)
        }
        let sentences = String(repeating: sentence, count: 12)
        let text = (0..<8).map { "Paragraph \($0) of document \(row). " + sentences }
            .joined(separator: "\n\n")
        return length == .endsInCode ? text + code(20) : text
    }

    /// The largest content offset at which the collection view rests.
    var end: CGFloat {
        view.contentSize.height - view.bounds.height
    }

    private var shownSurfaces: [MarkdownSurfaceView] {
        view.visibleCells.flatMap { surfaces(in: $0) }
    }

    /// Returns the cell of a row, or `nil` if the row has none.
    func cell(ofRow row: Int) -> MessageCell? {
        view.cellForItem(at: IndexPath(item: row, section: 0)) as? MessageCell
    }

    private func surface(ofRow row: Int) -> MarkdownSurfaceView? {
        cell(ofRow: row).flatMap { surfaces(in: $0).first }
    }

    /// Scrolls to the top of a row's document and returns its layout.
    func showDocument(inRow row: Int) async throws -> DocumentLayout {
        try await scroll(toRow: row, distanceFromTop: 0)
        return try #require(surface(ofRow: row)?.layout)
    }

    /// Gives the cell of a row the long document two rows below, as a cell that the collection view
    /// uses again gets the document of another row.
    ///
    /// - Returns: The layout of the document that the cell shows then.
    func showOtherDocument(inRow row: Int) throws -> DocumentLayout {
        let shownCell = try #require(cell(ofRow: row))
        shownCell.contentConfiguration = Self.content(
            ofRow: row + 2,
            .long,
            adjustsScroll: adjustsScroll
        )
        window.layoutIfNeeded()
        return try #require(surface(ofRow: row)?.layout)
    }

    /// Returns the content offset of the top of a row's document, or `nil` if the row has no cell.
    func top(ofRow row: Int) -> CGFloat? {
        surface(ofRow: row).map { $0.convert($0.bounds.origin, to: view).y }
    }

    /// The distance from the end of the last document down to the lower edge of the collection
    /// view, where the animations of both begin, or `nil` if the document is not on screen.
    var distanceOfLastLineFromBottom: CGFloat? {
        startOfAnimations.map { $0.visible.upperBound - $0.top - $0.layout.height }
    }

    /// The distance from the upper edge of the collection view down to the line of the last
    /// document that the reader saw there, where the animations of both begin, or `nil` if the
    /// document is not on screen.
    var distanceOfFirstLineFromTop: CGFloat? {
        startOfAnimations.map { $0.top + $0.layout.anchor - $0.visible.lowerBound }
    }

    /// The distance from the upper edge of the collection view down to the top of the last
    /// document, where the animations of both begin, or `nil` if the document is not on screen.
    var distanceOfTextFromTop: CGFloat? {
        startOfAnimations.map { $0.top - $0.visible.lowerBound }
    }

    /// The last document with the content offsets of its top and of the visible area where their
    /// animations begin, or `nil` if the document is not on screen.
    private var startOfAnimations:
        (layout: DocumentLayout, top: CGFloat, visible: ClosedRange<CGFloat>)?
    {
        let lastRow = view.numberOfItems(inSection: 0) - 1
        guard let surface = surface(ofRow: lastRow), let layout = surface.layout else {
            return nil
        }
        let layers = sequence(first: surface.layer) { $0.superlayer }.prefix { $0 !== view.layer }
        let top = layers.reduce(CGFloat(0)) { top, layer in
            let height =
                layer.bounds.height
                + layer.startOfAnimations(of: "bounds.size", \.cgSizeValue.height)
            return top + layer.position.y - height * layer.anchorPoint.y
                + layer.startOfAnimations(of: "position", \.cgPointValue.y)
        }
        let offset =
            view.bounds.minY + view.layer.startOfAnimations(of: "bounds.origin", \.cgPointValue.y)
        let height =
            view.bounds.height
            + view.layer.startOfAnimations(of: "bounds.size", \.cgSizeValue.height)
        return (layout, top, offset...(offset + height))
    }

    /// Returns the first paragraph of a row's document on screen and the part of its height that is
    /// above the screen, or `nil` if the document is not there.
    func placeInText(ofRow row: Int) -> (paragraph: LayoutFragmentID, part: CGFloat)? {
        guard let layout = surface(ofRow: row)?.layout, let top = top(ofRow: row) else {
            return nil
        }
        let place = view.contentOffset.y - top
        return layout.fragments(in: CGRect(x: 0, y: place, width: 1, height: 100)).first.map {
            ($0.id, (place - $0.top) / $0.layout.height)
        }
    }

    /// Swaps the width and the height of the collection view, as turning the phone does.
    func turn() {
        view.frame.size = CGSize(width: view.frame.height, height: view.frame.width)
        window.layoutIfNeeded()
    }

    /// Starts a turn with an animation that ends only when a test removes it.
    ///
    /// - Parameter change: Runs in the animation after the list has its new size.
    func startTurn(change: @escaping @MainActor () -> Void = {}) {
        UIView.animate(withDuration: 3_600) {
            self.turn()
            change()
        }
    }

    /// Turns the collection view with an animation, and returns once it has ended and every view has
    /// taken note of that.
    ///
    /// - Parameter check: Runs while the animation does.
    func turnWithAnimation(check: () -> Void = {}) async {
        await withCheckedContinuation { continuation in
            UIView.animate(withDuration: 0.1) {
                self.turn()
            } completion: { _ in
                continuation.resume()
            }
            check()
        }
        await mainRunLoopSleeps(times: 2)
    }

    /// Scrolls to a distance below the top of a row's document.
    func scroll(toRow row: Int, distanceFromTop distance: CGFloat) async throws {
        view.scrollToItem(at: IndexPath(item: row, section: 0), at: .top, animated: false)
        await settle()
        view.contentOffset.y = try #require(top(ofRow: row)) + distance
        await settle()
    }

    /// Lays the window out before and after the documents on screen have their layouts.
    func settle() async {
        window.layoutIfNeeded()
        for surface in shownSurfaces {
            await surface.layout?.waitForLayout()
        }
        window.layoutIfNeeded()
    }

    /// Lays the window out until every row on screen has the exact height of its document.
    ///
    /// Documents that first show within a few milliseconds of each other share the time for their
    /// first layouts, also across tests. A document that finds none left can first show with an
    /// estimated height. If its row misses the exact height, the view asks for it at the next frame.
    ///
    /// Call this only for short documents. In the test runner, the cell of a long one can stop
    /// following its height, as `docs/Testing.md` says.
    func waitForExactHeights() async throws {
        for _ in 0..<100 where !rowsHaveExactHeights {
            await withCheckedContinuation { continuation in
                NextFrame.main.schedule {
                    continuation.resume()
                }
            }
            window.layoutIfNeeded()
        }
        try #require(rowsHaveExactHeights)
    }

    private var rowsHaveExactHeights: Bool {
        view.visibleCells.allSatisfy { cell in
            let height = surfaces(in: cell).reduce(2 * Self.margin) {
                $0 + ($1.layout?.height ?? 0)
            }
            return abs(cell.bounds.height - height) < 1
        }
    }
}
