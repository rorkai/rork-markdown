import SwiftUI
import Testing
import UIKit

@testable import RorkMarkdown

/// The tests that turn a collection view.
///
/// They run one at a time, because all views of the process share the time for first layouts and the
/// documents that are laid out ahead.
@Suite(.serialized)
@MainActor
struct CollectionViewWidthTests {
    @Test("A reader just above a document still sees it after a collection view gets another width")
    func readerAboveADocumentKeepsItAtANewWidth() async throws {
        let list = try await ListOfDocuments()
        try await list.scroll(toRow: 1, distanceFromTop: -4)
        list.turn()

        let top = try #require(list.top(ofRow: 1))
        #expect(abs(top - list.view.contentOffset.y - 4) < 1)
    }

    @Test(
        "A reader at the end of a collection view stays there when it gets another width",
        arguments: [DocumentLength.long, .short]
    )
    private func readerAtTheEndOfACollectionViewStaysAtANewWidth(length: DocumentLength)
        async throws
    {
        let list = try await ListOfDocuments(length)
        try await list.scroll(toRow: 5, distanceFromTop: 0)
        await list.scrollToEnd()
        list.turn()
        #expect(abs(list.view.contentOffset.y - list.end) < 1)
    }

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

    @Test("The end of a long document starts a turn within a line of its place for a reader there")
    func endOfADocumentStaysInPlaceWhenATurnStarts() async throws {
        let list = try await ListOfDocuments()
        _ = try await list.showDocument(inRow: 5)
        await list.scrollToEnd()
        let distance = try #require(list.distanceOfLastLineFromBottom)
        list.startTurn()
        let distanceAtStart = try #require(list.distanceOfLastLineFromBottom)
        let lineHeight = UIFont.preferredFont(forTextStyle: .body).lineHeight
        #expect(abs(distanceAtStart - distance) < lineHeight)
    }

    @Test("A reader who holds the end of a long document starts a turn at their place")
    func readerWhoHoldsTheEndStaysInPlaceWhenATurnStarts() async throws {
        let list = try await ListOfDocuments()
        _ = try await list.showDocument(inRow: 5)
        await list.scrollToEnd()
        list.view.scroll = .finger
        let distance = try #require(list.distanceOfFirstLineFromTop)
        list.startTurn()
        #expect(abs(try #require(list.distanceOfFirstLineFromTop) - distance) < 1)
    }

    @Test("The end of a document that fits on the screen after a turn starts it at its place")
    func endOfADocumentThatFitsAfterATurnStartsAtItsPlace() async throws {
        let list = try await ListOfDocuments(.fitsAtTheSmallerWidth, rows: 1, isWide: true)
        try await list.waitForExactHeights()
        await list.scrollToEnd()
        try #require(list.end > 0)
        let distance = try #require(list.distanceOfLastLineFromBottom)
        list.startTurn()
        try #require(list.end < 0)
        #expect(abs(try #require(list.distanceOfLastLineFromBottom) - distance) < 1)
    }

    /// The code below the line gets no taller at the smaller width, so it does not fill the taller list.
    @Test("A line that moves down in a turn starts at its place")
    func lineThatMovesDownInATurnStartsAtItsPlace() async throws {
        let list = try await ListOfDocuments(.endsInCode, isWide: true)
        let layout = try await list.showDocument(inRow: 5)
        await list.scrollToEnd(distance: 20)
        let distance = try #require(list.distanceOfFirstLineFromTop)
        list.startTurn()
        let finalDistance =
            try #require(list.top(ofRow: 5)) + layout.anchor - list.view.contentOffset.y
        try #require(finalDistance > 40)
        #expect(abs(try #require(list.distanceOfFirstLineFromTop) - distance) < 1)
    }

    /// The first line starts a little below its place, because the cell has more room for the text while
    /// it still has its earlier height.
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
    @Test("A list that the app scrolls in a turn starts where it was", arguments: [false, true])
    func listThatTheAppScrollsStartsATurnWhereItWas(performsLayoutFirst: Bool) async throws {
        let list = try await ListOfDocuments()
        _ = try await list.showDocument(inRow: 5)
        await list.scrollToEnd(distance: 400)
        list.startTurn {
            if performsLayoutFirst {
                list.view.layoutIfNeeded()
            }
            list.view.contentOffset.y -= 300
        }
        #expect(try #require(list.distanceOfFirstLineFromTop) < -100)
    }

    /// The status bar is gone in landscape, so the line ends the turn higher by the height of the bar.
    ///
    /// At the last place, the content at its old heights is too short for the taller list, so UIKit
    /// first moves the offset up to the end and later back.
    @Test(
        "The first line below the status bar starts a turn at its place",
        arguments: [(false, 700), (true, 700), (true, 860)] as [(Bool, CGFloat)]
    )
    func lineBelowTheBarStartsATurnAtItsPlace(isWide: Bool, place: CGFloat) async throws {
        let barHeight: CGFloat = 60
        let list = try await ListOfDocuments(isWide: isWide, barHeight: barHeight)
        try await list.scroll(toRow: 1, distanceFromTop: place)
        let line = try #require(list.firstLineBelowBar(inRow: 1))
        let distance = try #require(list.distanceFromTop(of: line)).atEnd
        list.startTurn()
        let distances = try #require(list.distanceFromTop(of: line))
        #expect(abs(distances.atStart - distance) < 1)
        #expect(abs(distances.atEnd - distance + (isWide ? -barHeight : barHeight)) < 1)
    }

    /// The list cannot scroll to the line when the turn begins.
    ///
    /// UIKit can give the row of a `MarkdownView` its new height a frame later, and until then the line is
    /// below the end of the row (iOS 26.5 and 27.2 simulators, 2026-12-31).
    @Test("A line in a Markdown view stays at its place when the collection view turns back")
    func lineInAMarkdownViewStaysAtItsPlaceWhenTheListTurnsBack() async throws {
        let list = try await ListOfDocuments(isWide: true, showsMarkdownViews: true)
        try await list.scroll(toRow: 1, distanceFromTop: 700)
        let line = try #require(list.firstLineBelowBar(inRow: 1))
        let distance = try #require(list.distanceFromTop(of: line)).atEnd
        list.startTurn()
        for _ in 0..<4 {
            await showFrames(1)
            await list.settle()
            CATransaction.flush()
        }
        let distances = try #require(list.distanceFromTop(of: line))
        #expect(abs(distances.atStart - distance) < 1)
        #expect(abs(distances.atEnd - distance) < 1)
    }

    /// Both turns have just begun, so their animations together put the line where it was.
    @Test("A line is back at its place when the collection view turns back during a turn")
    func lineIsBackAtItsPlaceAfterASecondTurn() async throws {
        let list = try await ListOfDocuments(barHeight: 60)
        try await list.scroll(toRow: 1, distanceFromTop: 700)
        let line = try #require(list.firstLineBelowBar(inRow: 1))
        let distance = try #require(list.distanceFromTop(of: line)).atEnd
        list.startTurn()
        list.startTurn()
        let distances = try #require(list.distanceFromTop(of: line))
        #expect(abs(distances.atStart - distance) < 1)
        #expect(abs(distances.atEnd - distance) < 1)
    }

    @Test("The documents of a collection view do not cover each other when a turn starts")
    func documentsStartATurnApart() async throws {
        let list = try await ListOfDocuments(isWide: true)
        let height = try await list.showDocument(inRow: 1).height
        try await list.scroll(toRow: 1, distanceFromTop: height - 250)
        list.startTurn()
        let texts = list.textsAtStart
        try #require(texts.count > 1)
        for (text, next) in zip(texts, texts.dropFirst()) {
            #expect(text.upperBound < next.lowerBound)
        }
    }

    /// The end of the document is outside its cell until the cell takes the new height.
    ///
    /// The cell takes it only if it stays on the screen.
    @Test("The row of a reader at the end of a document stays on the screen in a turn")
    func rowStaysOnScreenInATurn() async throws {
        let list = try await ListOfDocuments(isWide: true)
        let height = try await list.showDocument(inRow: 1).height
        try await list.scroll(toRow: 1, distanceFromTop: height - 60)
        await list.turnWithAnimation()
        #expect(list.view.indexPathsForVisibleItems.contains(IndexPath(item: 1, section: 0)))
    }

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
        }
        await mainRunLoopSleeps(times: 2)
        try #require(!layout.keepsHeightsOffScreen || end == .cellGetsAnotherDocument)
        await layout.waitForLayout()
        #expect(layout.width > 320)
        #expect(!layout.isHeightEstimated)
    }

    @Test(
        "A long document keeps its height in a turn that begins while the reader scrolls",
        arguments: Scroll.allCases
    )
    private func documentKeepsItsHeightInATurnDuringAScroll(scroll: Scroll) async throws {
        let list = try await ListOfDocuments()
        let layout = try await list.showDocument(inRow: 1)
        list.view.scroll = scroll
        list.startTurn()
        #expect(layout.keepsHeightsOffScreen)
    }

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

    @Test(
        "A long document takes its new height at once if the list does not animate to a larger width"
    )
    func documentTakesItsNewHeightAtOnce() async throws {
        let list = try await ListOfDocuments()
        let layout = try await list.showDocument(inRow: 1)
        list.turn()
        #expect(!layout.keepsHeightsOffScreen)
        list.startTurn()
        #expect(!layout.keepsHeightsOffScreen)
    }

    @Test("A long document takes its new height at once if the app sets the content offset")
    func documentTakesItsNewHeightAtOnceForAnAppThatScrolls() async throws {
        let list = try await ListOfDocuments(adjustsScroll: false)
        let layout = try await list.showDocument(inRow: 1)
        list.startTurn()
        #expect(!layout.keepsHeightsOffScreen)
    }

    /// The paragraph has six lines at the new width, so a sixth of its height is one line.
    @Test("A reader inside a long document keeps their line when the app scrolls during a turn")
    func readerInsideADocumentKeepsTheirLineIfTheAppScrollsInATurn() async throws {
        let list = try await ListOfDocuments()
        let height = try await list.showDocument(inRow: 1).height
        try await list.scroll(toRow: 1, distanceFromTop: height - 500)
        var place = try #require(list.placeInText(ofRow: 1))
        await list.turnWithAnimation {
            list.view.contentOffset.y += 20
            place = list.placeInText(ofRow: 1) ?? place
        }
        await list.settle()
        let newPlace = try #require(list.placeInText(ofRow: 1))
        #expect(newPlace.paragraph == place.paragraph)
        #expect(abs(newPlace.part - place.part) < 1.0 / 6)
    }

    @Test(
        "The first line on the screen is at the same place after a collection view has turned",
        arguments: [300, 700, 1_100, 1_500]
    )
    func firstLineIsAtItsPlaceAfterATurn(place: CGFloat) async throws {
        let list = try await ListOfDocuments()
        try await list.scroll(toRow: 1, distanceFromTop: place)
        let line = try #require(list.firstLineBelowBar(inRow: 1))
        let distance = try #require(list.distanceFromTop(of: line)).atEnd
        await list.turnWithAnimation()
        await list.settle()
        #expect(abs(try #require(list.distanceFromTop(of: line)).atEnd - distance) < 1)
    }

    /// The rows above take new heights in the turn, so UIKit moves the offset as if the reader's document
    /// moved with them.
    @Test(
        "A reader just above a document keeps its first line in place when a collection view turns",
        arguments: [-60, -50, -40, -15]
    )
    func readerAboveADocumentKeepsItsFirstLineInATurn(place: CGFloat) async throws {
        let barHeight: CGFloat = 60
        let list = try await ListOfDocuments(isWide: true, barHeight: barHeight)
        try await list.scroll(toRow: 3, distanceFromTop: place)
        let line = try #require(list.firstLineBelowBar(inRow: 3))
        let distance = try #require(list.distanceFromTop(of: line)).atEnd
        await list.turnWithAnimation()
        await list.settle()
        let newDistance = try #require(list.distanceFromTop(of: line)).atEnd
        #expect(abs(newDistance - distance - barHeight) < 1)
    }

    /// UIKit moves the offset for the rows above that get shorter, and the documents report the same change.
    @Test("A reader at the end keeps their line in a turn until they lift their finger")
    func readerAtTheEndKeepsTheirLineUnderAFingerInATurn() async throws {
        let list = try await ListOfDocuments(showsMarkdownViews: true)
        try await list.scroll(toRow: 5, distanceFromTop: 0)
        await list.scrollToEnd()
        let line = try #require(list.firstLineBelowBar(inRow: 5))
        let distance = try #require(list.distanceFromTop(of: line)).atEnd
        list.view.touchDown()
        await list.turnWithAnimation()
        await list.settle()
        #expect(abs(try #require(list.distanceFromTop(of: line)).atEnd - distance) < 1)
        list.view.touchUp()
        await list.settle()
        #expect(abs(list.end - list.view.contentOffset.y) < 1)
    }

    @Test("A reader at the end is there after a turn that begins while the list decelerates")
    func readerAtTheEndStaysThereWhileTheListDecelerates() async throws {
        let list = try await ListOfDocuments(showsMarkdownViews: true)
        try await list.scroll(toRow: 5, distanceFromTop: 0)
        await list.scrollToEnd()
        list.view.scroll = .deceleration
        await list.turnWithAnimation()
        await list.settle()
        #expect(abs(list.end - list.view.contentOffset.y) < 1)
    }

    /// The fling makes its step between the layout of the new size and the first frame of the turn.
    @Test(
        "A line starts a turn where the reader's scroll has taken it",
        arguments: Scroll.allCases
    )
    private func lineStartsATurnWhereAScrollHasTakenIt(scroll: Scroll) async throws {
        let list = try await ListOfDocuments(showsMarkdownViews: true)
        try await list.scroll(toRow: 3, distanceFromTop: 700)
        let line = try #require(list.firstLineBelowBar(inRow: 3))
        let distance = try #require(list.distanceFromTop(of: line)).atEnd
        list.view.scroll = scroll
        list.startTurn(scrollingBy: -20)
        #expect(abs(try #require(list.distanceFromTop(of: line)).atStart - distance - 20) < 1)
    }

    /// UIKit moves the offset for the rows above only in a later layout pass of the same frame.
    @Test(
        "The text moves with the reader's scroll in the frame of a turn",
        arguments: Scroll.allCases
    )
    private func textMovesWithAScrollInTheFrameOfATurn(scroll: Scroll) async throws {
        let list = try await ListOfDocuments(showsMarkdownViews: true)
        try await list.scroll(toRow: 3, distanceFromTop: 700)
        let line = try #require(list.firstLineBelowBar(inRow: 3))
        let distance = try #require(list.distanceFromTop(of: line)).atEnd
        list.view.scroll = scroll
        await list.turnWithAnimation {
            list.view.contentOffset.y -= 20
        }
        await list.settle()
        #expect(abs(try #require(list.distanceFromTop(of: line)).atEnd - distance - 20) < 1)
    }

    /// Without the keyboard, the list is too tall for the line, so the end of the content is at the bottom
    /// and the line is lower on the screen.
    @Test(
        "A line near the end is back at its place once a keyboard has left and come back in a turn",
        arguments: Keyboard.allCases,
        [0, 2]
    )
    private func lineNearTheEndIsBackWithTheKeyboard(
        keyboard: Keyboard,
        framesWithoutKeyboard: Int
    ) async throws {
        let list = try await ListOfDocuments(isWide: true)
        try await list.scrollNearEnd(above: keyboard)
        let line = try #require(list.firstLineBelowBar(inRow: 5))
        let distance = try #require(list.distanceFromTop(of: line)).atEnd
        try await list.turnWithAnimation(toWidth: 320) {
            await list.settle()
            list.hide(keyboard)
            await showFrames(framesWithoutKeyboard)
            try #require(abs(list.view.contentOffset.y - list.end) < 1)
            list.show(keyboard)
        }
        #expect(abs(try #require(list.distanceFromTop(of: line)).atEnd - distance) < 1)
    }

    @Test(
        "A reader at the end is back there once a keyboard has left and come back in a turn",
        arguments: Keyboard.allCases,
        [0, 2]
    )
    private func readerAtTheEndIsBackThereWithTheKeyboard(
        keyboard: Keyboard,
        framesWithoutKeyboard: Int
    ) async throws {
        let list = try await ListOfDocuments(isWide: true)
        try await list.scrollNearEnd(above: keyboard)
        await list.scrollToEnd(distance: 0)
        try await list.turnWithAnimation(toWidth: 320) {
            await list.settle()
            list.hide(keyboard)
            await showFrames(framesWithoutKeyboard)
            list.show(keyboard)
        }
        #expect(abs(list.view.contentOffset.y - list.end) < 1)
    }

    /// iOS can take the keyboard away right before the turn.
    ///
    /// The end of the content is then at the bottom, but the reader did not go there.
    @Test(
        "A line near the end is at its place after a turn that a keyboard has left right before",
        arguments: Keyboard.allCases
    )
    private func lineNearTheEndStaysIfTheKeyboardLeavesBeforeATurn(keyboard: Keyboard) async throws
    {
        let list = try await ListOfDocuments(isWide: true)
        try await list.scrollNearEnd(above: keyboard)
        let line = try #require(list.firstLineBelowBar(inRow: 5))
        let distance = try #require(list.distanceFromTop(of: line)).atEnd
        for _ in 0..<2 {
            list.hide(keyboard, part: 0.5)
            await mainRunLoopSleeps(times: 1)
        }
        try #require(abs(list.view.contentOffset.y - list.end) < 1)
        try await list.turnWithAnimation(toWidth: 320) {
            await list.settle()
            list.show(keyboard)
        }
        #expect(abs(try #require(list.distanceFromTop(of: line)).atEnd - distance) < 1)
    }

    /// The keyboard goes away once the first turn is over, right before the turn back.
    ///
    /// The end of the content already holds the line lower on the screen then.
    @Test(
        "A line near the end is at its place after a turn back that a keyboard has left right before",
        arguments: Keyboard.allCases
    )
    private func lineNearTheEndIsBackIfTheKeyboardLeavesBeforeTheTurnBack(
        keyboard: Keyboard
    ) async throws {
        let list = try await ListOfDocuments(isWide: true)
        let width = list.view.frame.width
        try await list.scrollNearEnd(above: keyboard)
        let line = try #require(list.firstLineBelowBar(inRow: 5))
        let distance = try #require(list.distanceFromTop(of: line)).atEnd
        try await list.turnWithAnimation(toWidth: 320) {
            await list.settle()
            list.hide(keyboard)
        }
        await showFrames(3)
        try #require(abs(list.view.contentOffset.y - list.end) < 1)
        list.hide(keyboard, part: 0.5)
        await mainRunLoopSleeps(times: 1)
        try #require(abs(list.view.contentOffset.y - list.end) < 1)
        try await list.turnWithAnimation(toWidth: width) {
            await showFrames(2)
            list.show(keyboard, part: 1.5)
        }
        await list.settle()
        #expect(abs(try #require(list.distanceFromTop(of: line)).atEnd - distance) < 1)
    }

    @Test(
        "A reader who came to the end as a keyboard left stays there in a turn over a second later",
        arguments: [[1.1, 0], [0.6, 0.6]]
    )
    func readerAtTheEndSinceAKeyboardLeftStaysThere(pauses: [Double]) async throws {
        let list = try await ListOfDocuments(isWide: true)
        try await list.scrollNearEnd(above: .height)
        for pause in pauses {
            list.hide(.height, part: 0.5)
            await mainRunLoopSleeps(times: 1)
            try await Task.sleep(for: .seconds(pause))
        }
        try await list.turnWithAnimation(toWidth: 320) {
            await list.settle()
            list.show(.height)
        }
        #expect(abs(list.view.contentOffset.y - list.end) < 1)
    }
}

/// How a list makes room for a keyboard.
enum Keyboard: CaseIterable {
    /// The list gets shorter.
    case height

    /// The list gets a larger bottom inset.
    case inset
}

/// What ends the turn of a collection view for a document before the animation is over.
private enum EarlyEnd: CaseIterable {
    /// UIKit or the app removes the animation.
    case animationIsRemoved

    /// The view of the document leaves the window.
    case viewLeavesTheWindow

    /// The cell shows another document.
    case cellGetsAnotherDocument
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
        (superview as? ScrolledCollectionView)?.requestCount += 1
        super.invalidateIntrinsicContentSize()
    }
}

/// The documents of one collection view.
@MainActor
private struct Documents {
    /// The margin above and below each document.
    static let margin: CGFloat = 60

    /// The margin at both sides of each document.
    ///
    /// The default one depends on the version of iOS.
    static let sideMargin: CGFloat = 16

    private static var count = 0

    /// A number that the documents of no other collection view have.
    private let number: Int
    private let length: DocumentLength
    private let adjustsScroll: Bool

    /// The documents of rows that show them in a `MarkdownView`, or `nil` if SwiftUI shows them.
    private var documentsInUIKit: [MarkdownDocument]?

    /// Creates the documents.
    ///
    /// - Parameters:
    ///   - length: How much text they have.
    ///   - adjustsScroll: Whether the views keep the reader's place.
    ///   - rowsInUIKit: The number of rows if a `MarkdownView` shows each document, or `nil` if SwiftUI
    ///     does.
    init(_ length: DocumentLength, adjustsScroll: Bool, rowsInUIKit: Int? = nil) {
        Self.count += 1
        number = Self.count
        self.length = length
        self.adjustsScroll = adjustsScroll
        documentsInUIKit = rowsInUIKit.map { rows in
            (0..<rows).map { MarkdownDocument(text(ofRow: $0)) }
        }
    }

    /// Lays the documents out, so that each row has its exact height if it appears right after this.
    ///
    /// Without that, a long document can first show with an estimated height. A document that is laid
    /// out ahead waits only five seconds for a view. If all tests run at the same time, laying out the
    /// rows can take minutes. The documents therefore start to wait only once all of them are ready.
    ///
    /// - Parameters:
    ///   - rows: The number of rows.
    ///   - listWidth: The width of the collection view.
    func prepare(rows: Int, listWidth: CGFloat) async {
        if let documentsInUIKit {
            for document in documentsInUIKit {
                await document.prepareForDisplay(
                    width: listWidth - 2 * Self.sideMargin,
                    configuration: MarkdownView().configuration,
                    compatibleWith: UITraitCollection.current
                )
            }
            return
        }
        var environment = EnvironmentValues()
        environment.font = font
        environment.dynamicTypeSize = .large
        environment.legibilityWeight = .regular
        var prepared: [RecentBlockLayouts.PreparedText] = []
        for row in 0..<rows {
            let document = await Markdown.preparedText(
                text(ofRow: row),
                width: listWidth - 2 * Self.sideMargin,
                environment: environment
            )
            if let document {
                prepared.append(document)
            }
        }
        prepared.forEach(RecentBlockLayouts.shared.keep)
    }

    /// Returns what the cell of a row shows.
    func content(ofRow row: Int) -> any UIContentConfiguration {
        if let documentsInUIKit {
            return MarkdownRow(
                document: documentsInUIKit[row],
                margins: UIEdgeInsets(
                    top: Self.margin,
                    left: Self.sideMargin,
                    bottom: Self.margin,
                    right: Self.sideMargin
                )
            )
        }
        return UIHostingConfiguration {
            Markdown(text(ofRow: row))
                .font(font)
                .markdownScrollAdjustment(adjustsScroll ? .automatic : .never)
                .dynamicTypeSize(.large)
        }
        .margins(.vertical, Self.margin)
        .margins(.horizontal, Self.sideMargin)
    }

    private var font: Font {
        length == .short ? .system(size: 60) : .body
    }

    /// Returns the text of a row, with as many line breaks at the end as ``number`` says.
    ///
    /// The line breaks do not show. Tests run at the same time, and only one view takes the layout
    /// that is prepared for a text, so no two collection views have the same one.
    private func text(ofRow row: Int) -> String {
        visibleText(ofRow: row) + String(repeating: "\n", count: number)
    }

    private func visibleText(ofRow row: Int) -> String {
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
}

/// The content of a cell that shows a document in a `MarkdownView`.
private struct MarkdownRow: UIContentConfiguration {
    let document: MarkdownDocument
    let margins: UIEdgeInsets

    func makeContentView() -> any UIView & UIContentView {
        MarkdownRowView(self)
    }

    func updated(for state: any UIConfigurationState) -> MarkdownRow {
        self
    }
}

/// A view that shows a ``MarkdownRow``.
private final class MarkdownRowView: UIView, UIContentView {
    var configuration: any UIContentConfiguration {
        didSet {
            markdownView.document = (configuration as? MarkdownRow)?.document
        }
    }

    private let markdownView = MarkdownView()

    init(_ row: MarkdownRow) {
        configuration = row
        super.init(frame: .zero)
        markdownView.document = row.document
        markdownView.translatesAutoresizingMaskIntoConstraints = false
        addSubview(markdownView)
        NSLayoutConstraint.activate([
            markdownView.topAnchor.constraint(equalTo: topAnchor, constant: row.margins.top),
            markdownView.leadingAnchor.constraint(
                equalTo: leadingAnchor,
                constant: row.margins.left
            ),
            markdownView.trailingAnchor.constraint(
                equalTo: trailingAnchor,
                constant: -row.margins.right
            ),
            markdownView.bottomAnchor.constraint(
                equalTo: bottomAnchor,
                constant: -row.margins.bottom
            ),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("MarkdownRowView is created in code only.")
    }
}

/// A collection view that says how the reader scrolls it, because a test cannot make a touch.
private final class ScrolledCollectionView: UICollectionView {
    /// How the reader scrolls the collection view, or `nil` if it is at rest.
    var scroll: Scroll?

    /// How often a cell asked the collection view to measure it again.
    var requestCount = 0

    private let rows: Int
    private var source: UICollectionViewDiffableDataSource<Int, Int>?

    private let finger = UITouch()

    override var isTracking: Bool { scroll == .finger }
    override var isDecelerating: Bool { scroll == .deceleration }

    /// Puts a finger on the collection view.
    func touchDown() {
        scroll = .finger
        for case let recognizer as TouchDownRecognizer in gestureRecognizers ?? [] {
            recognizer.touchesBegan([finger], with: UIEvent())
        }
    }

    /// Lifts the finger.
    func touchUp() {
        scroll = nil
        for case let recognizer as TouchDownRecognizer in gestureRecognizers ?? [] {
            recognizer.touchesEnded([finger], with: UIEvent())
        }
    }

    /// Creates a collection view that has no rows until ``addRows()``.
    ///
    /// Each row has a cell registration of its own. A cell that showed another document before does
    /// not take one that is laid out ahead.
    ///
    /// - Parameters:
    ///   - documents: The documents of the rows.
    ///   - rows: The number of rows, each with one document.
    ///   - isWide: Whether the collection view is in landscape.
    ///   - barHeight: The height of the bar that covers the top of the collection view in portrait.
    init(_ documents: Documents, rows: Int, isWide: Bool, barHeight: CGFloat) {
        self.rows = rows
        super.init(
            frame: CGRect(x: 0, y: 0, width: isWide ? 640 : 320, height: isWide ? 320 : 640),
            collectionViewLayout: UICollectionViewCompositionalLayout.list(
                using: UICollectionLayoutListConfiguration(appearance: .plain)
            )
        )
        contentInsetAdjustmentBehavior = .never
        contentInset.top = isWide ? 0 : barHeight
        let cells = (0..<rows).map { _ in
            UICollectionView.CellRegistration<MessageCell, Int> { cell, _, row in
                cell.contentConfiguration = documents.content(ofRow: row)
            }
        }
        source = UICollectionViewDiffableDataSource(collectionView: self) {
            $0.dequeueConfiguredReusableCell(using: cells[$2], for: $1, item: $2)
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("ScrolledCollectionView is created in code only.")
    }

    /// Shows the rows.
    func addRows() {
        var snapshot = NSDiffableDataSourceSnapshot<Int, Int>()
        snapshot.appendSections([0])
        snapshot.appendItems(Array(0..<rows))
        source?.apply(snapshot, animatingDifferences: false)
    }
}

/// A collection view whose rows size themselves, with a short question above each tall document.
///
/// A test turns it only once, because in the test runner a collection view measures its cells again
/// only twice.
@MainActor
private final class ListOfDocuments {
    /// A line in the document of a row.
    struct Line {
        let row: Int
        let fragment: LayoutFragmentID

        /// The offset in the fragment's text where the line starts.
        let start: Int
    }

    let view: ScrolledCollectionView
    private let documents: Documents
    private let rows: Int
    private let barHeight: CGFloat
    private let window: UIWindow

    /// Creates a collection view on screen.
    ///
    /// - Parameters:
    ///   - length: How much text the documents have.
    ///   - rows: The number of rows, each with one document.
    ///   - isWide: Whether the collection view starts in landscape.
    ///   - barHeight: The height of the bar that covers the top of the collection view in portrait.
    ///   - adjustsScroll: Whether the views keep the reader's place.
    ///   - showsMarkdownViews: Whether a `MarkdownView` in UIKit shows each document, and not SwiftUI.
    /// - Throws: An error that fails the test if the test runner has no window scene.
    init(
        _ length: DocumentLength = .long,
        rows: Int = 6,
        isWide: Bool = false,
        barHeight: CGFloat = 0,
        adjustsScroll: Bool = true,
        showsMarkdownViews: Bool = false
    ) async throws {
        documents = Documents(
            length,
            adjustsScroll: adjustsScroll,
            rowsInUIKit: showsMarkdownViews ? rows : nil
        )
        self.rows = rows
        self.barHeight = barHeight
        window = try makeWindow()
        view = ScrolledCollectionView(documents, rows: rows, isWide: isWide, barHeight: barHeight)
        window.isHidden = false
        window.addSubview(view)
        await documents.prepare(rows: rows, listWidth: view.bounds.width)
        view.addRows()
        await settle()
    }

    /// The largest content offset at which the collection view rests.
    var end: CGFloat {
        view.contentSize.height + view.contentInset.bottom - view.bounds.height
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
        shownCell.contentConfiguration = documents.content(ofRow: row + 2)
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
        guard let surface = surface(ofRow: view.numberOfItems(inSection: 0) - 1),
            let layout = surface.layout
        else {
            return nil
        }
        return (layout, topAtStart(of: surface), visibleAreaAtStart)
    }

    /// The content offsets of the texts on screen where their animations begin, from top to bottom.
    var textsAtStart: [ClosedRange<CGFloat>] {
        shownSurfaces
            .map { surface in
                let top = topAtStart(of: surface)
                return top...(top + (surface.layout?.height ?? 0))
            }
            .sorted { $0.lowerBound < $1.lowerBound }
    }

    /// The content offsets of the visible area where its animations begin.
    private var visibleAreaAtStart: ClosedRange<CGFloat> {
        let offset =
            view.bounds.minY + view.layer.startOfAnimations(of: "bounds.origin", \.cgPointValue.y)
        let height =
            view.bounds.height
            + view.layer.startOfAnimations(of: "bounds.size", \.cgSizeValue.height)
        return offset...(offset + height)
    }

    /// Returns the content offset of the top of a document where its animations begin.
    private func topAtStart(of surface: MarkdownSurfaceView) -> CGFloat {
        let layers = sequence(first: surface.layer) { $0.superlayer }.prefix { $0 !== view.layer }
        return layers.reduce(CGFloat(0)) { top, layer in
            let height =
                layer.bounds.height
                + layer.startOfAnimations(of: "bounds.size", \.cgSizeValue.height)
            return top + layer.position.y - height * layer.anchorPoint.y
                + layer.startOfAnimations(of: "position", \.cgPointValue.y)
        }
    }

    /// Returns the first line of a row's document that starts below the bar at the top, or `nil` if
    /// the document is not on screen.
    func firstLineBelowBar(inRow row: Int) -> Line? {
        guard let layout = surface(ofRow: row)?.layout, let top = top(ofRow: row) else {
            return nil
        }
        let place = view.contentOffset.y + view.contentInset.top - top
        for fragment in layout.fragments(in: CGRect(x: 0, y: place, width: 1, height: 200)) {
            let lines = fragment.layout.lines
            if let line = lines.firstIndex(where: { fragment.top + $0.bounds.minY >= place }) {
                let start = fragment.layout.offset(closestTo: 0, onLine: line)
                return Line(row: row, fragment: fragment.id, start: start)
            }
        }
        return nil
    }

    /// Returns the distances from the upper edge of the collection view down to a line, where the
    /// animations of both begin and where they end, or `nil` if the line is not laid out.
    func distanceFromTop(of line: Line) -> (atStart: CGFloat, atEnd: CGFloat)? {
        guard let surface = surface(ofRow: line.row), let top = top(ofRow: line.row),
            let fragment = surface.layout?.allFragments().first(where: { $0.id == line.fragment })
        else {
            return nil
        }
        let distance = fragment.top + fragment.layout.caretRect(at: line.start).minY
        return (
            topAtStart(of: surface) + distance - visibleAreaAtStart.lowerBound,
            top + distance - view.contentOffset.y
        )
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

    /// Swaps the width and the height of the collection view and shows or hides the bar, as turning
    /// the phone does.
    func turn() {
        view.frame.size = CGSize(width: view.frame.height, height: view.frame.width)
        view.contentInset.top = view.frame.width > view.frame.height ? 0 : barHeight
        window.layoutIfNeeded()
    }

    /// Starts a turn with an animation that ends only when a test removes it, and commits it.
    ///
    /// The views replace UIKit's animations of the rows in the commit.
    ///
    /// - Parameters:
    ///   - distance: The distance that the reader scrolls before the first frame of the animation.
    ///   - change: Runs in the animation after the list has its new size.
    func startTurn(
        scrollingBy distance: CGFloat = 0,
        change: @escaping @MainActor () -> Void = {}
    ) {
        UIView.animate(withDuration: 3_600) {
            self.turn()
            change()
        }
        if distance != 0 {
            view.contentOffset.y += distance
        }
        CATransaction.flush()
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

    /// Gives the collection view another width with an animation that lasts until a change is done, and
    /// returns once every view has taken note of its end.
    ///
    /// On a busy machine, the change can take longer than a turn of the phone. An animation with the
    /// duration of a real turn could end before it.
    ///
    /// - Parameters:
    ///   - width: The new width.
    ///   - change: Runs while the animation does. It must not call ``settle()`` at a larger width, because
    ///     a long document lays out the text off the screen only after the animation.
    /// - Throws: The error of `change`.
    func turnWithAnimation(toWidth width: CGFloat, change: () async throws -> Void) async throws {
        UIView.animate(withDuration: 3_600) {
            self.view.frame.size.width = width
            self.window.layoutIfNeeded()
        }
        do {
            defer { removeAnimations() }
            try await change()
        }
        await showFrames(2)
        await mainRunLoopSleeps(times: 2)
    }

    private static let keyboardHeight: CGFloat = 440

    /// Shows a keyboard below the content and scrolls to 40 points above the end.
    func scrollNearEnd(above keyboard: Keyboard) async throws {
        view.frame.size.height = 640
        show(keyboard)
        try await scroll(toRow: rows - 1, distanceFromTop: 0)
        await scrollToEnd(distance: 40)
    }

    /// Makes room for a keyboard below the content.
    func show(_ keyboard: Keyboard, part: CGFloat = 1) {
        switch keyboard {
        case .height: view.frame.size.height -= part * Self.keyboardHeight
        case .inset: view.contentInset.bottom += part * Self.keyboardHeight
        }
        window.layoutIfNeeded()
    }

    /// Takes the room of a keyboard back, or a part of it.
    func hide(_ keyboard: Keyboard, part: CGFloat = 1) {
        switch keyboard {
        case .height: view.frame.size.height += part * Self.keyboardHeight
        case .inset: view.contentInset.bottom -= part * Self.keyboardHeight
        }
        window.layoutIfNeeded()
    }

    /// Scrolls to a distance below the top of a row's document, which has its exact height then.
    ///
    /// UIKit measures the cells of a collection view again at most twice between two commits of the
    /// app. The test runner has no app, so the collection view does it only twice in its life (iOS
    /// 26.5 and 27.2 simulators, 2026-12-26). The turn needs both, so no cell may ask before it.
    func scroll(toRow row: Int, distanceFromTop distance: CGFloat) async throws {
        if cell(ofRow: row) == nil {
            await documents.prepare(rows: rows, listWidth: view.bounds.width)
            view.scrollToItem(at: IndexPath(item: row, section: 0), at: .top, animated: false)
            await settle()
        }
        try #require(cell(ofRow: row).map(hasExactHeight) == true)
        try #require(view.requestCount == 0)
        view.contentOffset.y = try #require(top(ofRow: row)) + distance
        await rest()
    }

    /// Scrolls to a distance above the end of the content.
    func scrollToEnd(distance: CGFloat = 0) async {
        for _ in 0..<20 where abs(view.contentOffset.y - end + distance) > 0.01 {
            view.contentOffset.y = end - distance
            await rest()
        }
    }

    /// Waits until the collection view has nothing left to lay out or to animate.
    ///
    /// A cell that follows a new height animates it, and that animation would run on in a turn.
    private func rest() async {
        var calmPasses = 0
        for _ in 0..<100 where calmPasses < 3 {
            let place = view.contentOffset
            let size = view.contentSize
            await settle()
            CATransaction.flush()
            await mainRunLoopSleeps(times: 1)
            let hadAnimations = removeAnimations()
            let isCalm = !hadAnimations && place == view.contentOffset && size == view.contentSize
            calmPasses = isCalm ? calmPasses + 1 : 0
        }
    }

    /// Ends the animations of the content offset, the cells, and everything in the cells.
    ///
    /// - Returns: Whether there were any.
    @discardableResult
    private func removeAnimations() -> Bool {
        var layers = [view.layer]
        var hadAnimations = false
        while let layer = layers.popLast() {
            hadAnimations = hadAnimations || layer.animationKeys() != nil
            layer.removeAllAnimations()
            layers += layer.sublayers ?? []
        }
        return hadAnimations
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
        view.visibleCells.allSatisfy(hasExactHeight)
    }

    private func hasExactHeight(_ cell: UICollectionViewCell) -> Bool {
        let layouts = surfaces(in: cell).compactMap(\.layout)
        let height = layouts.reduce(2 * Documents.margin) { $0 + $1.height }
        return layouts.allSatisfy { !$0.isHeightEstimated } && abs(cell.bounds.height - height) < 1
    }
}
