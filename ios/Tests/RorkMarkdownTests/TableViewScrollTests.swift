import SwiftUI
import Testing
import UIKit

@testable import RorkMarkdown

@MainActor
@Test("A table view of documents opens at its top", arguments: [0, 10.1])
func tableViewOpensAtItsTop(topInset: CGFloat) async throws {
    let table = try await HostedTable(topInset: topInset)

    #expect(table.view.contentSize.height > table.view.bounds.height)
    #expect(abs(table.view.contentOffset.y + topInset) < 1)
}

@MainActor
@Test("Text added above the reader in a table view leaves its offset alone")
func textAboveTheReaderKeepsTheTableViewOffset() async throws {
    let table = try await HostedTable()
    table.view.contentOffset.y = 300
    try await table.change(row: 0) { "Another paragraph\n\n" + $0 }

    #expect(table.view.contentOffset.y == 300)
}

@MainActor
@Test("A reader at the end of a table view follows it as a document grows")
func readerAtTheEndOfATableViewFollowsIt() async throws {
    let table = try await TableWithDocument()
    table.view.contentOffset.y = table.end
    let end = table.end
    await table.change { $0.update(text: paragraphs(30), isComplete: false) }

    #expect(table.end > end)
    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

@MainActor
@Test("A table view keeps its offset as a document grows if the app follows the end itself")
func tableViewKeepsItsOffsetIfTheAppFollowsTheEnd() async throws {
    let table = try await TableWithDocument(leavesEndToHost: true)
    table.view.contentOffset.y = table.end
    let offset = table.view.contentOffset.y
    await table.change { $0.update(text: paragraphs(30), isComplete: false) }

    #expect(table.end > offset)
    #expect(table.view.contentOffset.y == offset)
}

@MainActor
@Test("A reader at the end of a table view sees each new line of a document in a row")
func readerAtTheEndOfATableViewFollowsADocumentInARow() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6))
    table.view.contentOffset.y = table.end

    for count in 7...9 {
        await table.stream(paragraphs(count))
        #expect(abs(table.view.contentOffset.y - table.end) < 1)
    }
}

@MainActor
@Test("A document does not scroll in every layout pass while a table view ignores its scrolls")
func documentScrollsOnceWhileATableViewIgnoresIt() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6))
    table.view.contentOffset.y = table.end
    await table.stream(paragraphs(7))
    try #require(abs(table.view.contentOffset.y - table.end) < 1)
    table.view.contentInset.bottom = 40
    table.view.ignoresScrolls = true
    await table.layoutDocument(paragraphs(8))
    table.resizeDocumentView()

    #expect(table.view.ignoredScrolls < 10)
}

@MainActor
@Test(
    "A reader follows the end of a table view that moved there before its content changed",
    arguments: [100, -12] as [CGFloat]
)
func readerFollowsATableViewThatMovedBeforeItsContent(growth: CGFloat) async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6))
    table.view.contentOffset.y = table.end + growth
    table.resize(row: 0, to: 400 + growth)
    #expect(abs(table.view.contentOffset.y - table.end) < 1)

    await table.stream(paragraphs(7))
    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

@MainActor
@Test(
    "A reader at the end of a table view stays there while its rows take a new width",
    arguments: [false, true]
)
func readerFollowsATableViewWhoseRowsTakeANewWidth(cellShowsAnotherDocument: Bool) async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6), textAbove: paragraphs(12))
    table.view.contentOffset.y = table.end
    await table.stream(paragraphs(7))
    try #require(abs(table.view.contentOffset.y - table.end) < 1)

    table.view.frame.size.width = 300
    if cellShowsAnotherDocument {
        table.showAnotherDocument(inRow: 0)
    }
    table.resize(row: 0, to: 600)
    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

@MainActor
@Test(
    "A reader at the end of a table view stays there if a cell gets another document after a turn"
)
func readerFollowsATableViewWhoseCellGetsAnotherDocumentAtTheNewWidth() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6), textAbove: paragraphs(12))
    table.view.contentOffset.y = table.end
    await table.stream(paragraphs(7))

    table.view.frame.size.width = 300
    table.resize(row: 0, to: 600)
    try #require(abs(table.view.contentOffset.y - table.end) < 1)
    table.showAnotherDocument(inRow: 0)
    table.resize(row: 0, to: 700)
    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

@MainActor
@Test(
    "A reader at the end of a table view stays there at a new width before any document changed",
    arguments: [false, true]
)
func readerAtTheEndOfATableViewStaysAtANewWidth(cellShowsAnotherDocument: Bool) async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6), textAbove: paragraphs(12))
    table.setScrollAdjustment(false)
    table.view.contentOffset.y = table.end
    table.setScrollAdjustment(true)

    table.view.frame.size = CGSize(width: 300, height: 400)
    if cellShowsAnotherDocument {
        table.showAnotherDocument(inRow: 0)
    }
    table.resize(row: 0, to: 600)
    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

/// The first row keeps a height that its document does not ask for, so the turn lasts for all of its 30
/// frames.
@MainActor
@Test("A reader whom a new width takes to the end of a table view stays there at the next one")
func readerWhomANewWidthTakesToTheEndOfATableViewStaysThere() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6), textAbove: paragraphs(12))
    await table.stream(paragraphs(7))
    table.view.contentOffset.y = table.end - 60
    await table.stream(paragraphs(8))
    try #require(table.view.contentOffset.y < table.end - 60)

    table.view.frame.size.width = 300
    table.resize(row: 1, to: 110)
    try #require(abs(table.view.contentOffset.y - table.end) < 1)
    await showFrames(40)

    table.view.frame.size.width = 320
    table.resize(row: 0, to: 700)
    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

@MainActor
@Test("A reader follows the end of a table view while UIKit scrolls back to it")
func readerFollowsATableViewThatScrollsBackToItsEnd() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6))
    table.view.contentOffset.y = table.end
    for distance in [3, 2.5, 2] {
        table.view.contentOffset.y = table.end + distance
    }
    await table.stream(paragraphs(7))
    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

@MainActor
@Test("A reader follows the end of a table view that grows in the layout pass after its row")
func readerFollowsATableViewThatGrowsAfterItsRow() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6))
    table.view.contentOffset.y = table.end
    await table.layoutDocument(paragraphs(7))
    table.resizeDocumentView()
    table.resizeDocumentCell()
    await table.layoutDocument(paragraphs(7), isComplete: true)
    table.resizeDocument()
    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

@MainActor
@Test(
    "A reader follows the end of a table view that grows after the changed document left the screen"
)
func readerFollowsATableViewThatGrowsForAHiddenDocument() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6), textAbove: paragraphs(3))
    table.view.contentOffset.y = table.end
    await table.layoutDocument(paragraphs(5), row: 0)
    table.resizeDocumentView(row: 0)
    await table.layoutDocument(paragraphs(4), row: 0)
    table.resize(row: 0, to: 450)
    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

@MainActor
@Test("A reader follows the end of a table view that puts its offset back before its content grows")
func readerFollowsATableViewThatPutsItsOffsetBack() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6))
    let offset = table.end
    table.view.contentOffset.y = offset
    await table.layoutDocument(paragraphs(7))
    table.resizeDocument()
    try #require(table.view.contentOffset.y > offset)

    table.view.bounds.origin.y = offset
    table.resize(row: 0, to: 420)
    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

@MainActor
@Test("A bounce at the end of a table view moves with the end when a document grows")
func bounceOfATableViewMovesWithItsEnd() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6))
    table.view.contentOffset.y = table.end
    await table.stream(paragraphs(7))
    table.view.isBouncing = true
    let end = table.end
    table.view.contentOffset.y = end + 20

    await table.stream(paragraphs(8))
    #expect(table.end > end + 20)
    #expect(abs(table.view.contentOffset.y - table.end - 20) < 1)
}

@MainActor
@Test("A bounce of a table view ends at the new end if the table view moved there itself")
func bounceOfATableViewEndsWhereItMoved() async throws {
    let table = try await TableWithDocument()
    let end = table.end
    table.view.contentOffset.y = end
    table.view.isBouncing = true
    table.view.contentOffset.y = end + 80
    await table.change {
        $0.update(text: paragraphs(19), isComplete: false)
    } beforeResize: {
        table.view.bounds.origin.y = table.nextEnd
    }

    #expect(table.end > end && table.end < end + 80)
    #expect(table.view.contentOffset.y == table.end)
}

@MainActor
@Test("A document that grows leaves an animated scroll away from the end of a table view alone")
func documentLeavesAnAnimatedScrollFromTheEndOfATableViewAlone() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6))
    table.view.contentOffset.y = table.end
    await table.stream(paragraphs(7))
    await table.layoutDocument(paragraphs(8))

    table.view.setContentOffset(.zero, animated: true)
    try #require(table.view.isScrollAnimating)
    table.resizeDocument()
    #expect(table.view.isScrollAnimating)
}

@MainActor
@Test(
    "A table view stays still under a finger, and follows its end again unless the finger left it",
    arguments: [0, 60, -40] as [CGFloat]
)
func tableViewFollowsItsEndAfterATouch(drag: CGFloat) async throws {
    let table = try await TableWithDocument()
    table.view.contentOffset.y = table.end
    let end = table.end
    table.view.touchDown()
    table.view.contentOffset.y = end + drag
    await table.change { $0.update(text: paragraphs(30), isComplete: false) }
    #expect(table.view.contentOffset.y == end + drag)
    table.view.isTouched = false
    await table.change { $0.update(text: paragraphs(40), isComplete: false) }

    #expect(end + drag > 0)
    #expect(table.end > end)
    #expect(table.view.contentOffset.y == (drag < 0 ? end + drag : table.end))
}

@MainActor
@Test("A reader at the end of a table view stays there when the app adds a row below a document")
func readerAtTheEndOfATableViewSeesARowBelowTheDocument() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6))
    table.view.contentOffset.y = table.end
    await table.stream(paragraphs(7))
    let end = table.end
    await table.addRow(height: 44)

    try #require(table.end == end + 44)
    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

@MainActor
@Test("A reader stays at the end of a table view with estimated rows when the app adds a row")
func readerAtTheEndOfAHostedTableSeesARowBelowTheDocument() async throws {
    let table = try await HostedTable()
    try await table.scrollToEnd()
    try await table.change(row: HostedTable.rowCount - 1) { $0 + "\n\nMore" }
    try #require(abs(table.view.contentOffset.y - table.end) < 1)
    let end = table.end
    await table.addButtons()

    #expect(table.end > end)
    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

@MainActor
@Test("A reader stays at the end of a table view that gets a row in the same moment as a text")
func readerAtTheEndOfATableViewSeesARowThatComesWithAText() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6))
    await table.addRow(height: 350)
    table.view.contentOffset.y = table.end
    try #require(table.end > 400, "The first row must be above the visible area.")
    table.insertRowWithNextText(height: 44, growthOfFirstRow: 100)
    await table.stream(paragraphs(7))
    await Task {}.value
    table.view.layoutIfNeeded()

    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

@MainActor
@Test("A reader stays at the end of a table view that moves unreported for a taller row above")
func readerStaysAtTheEndOfATableViewThatMovesUnreported() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6))
    table.view.contentOffset.y = table.end
    await table.stream(paragraphs(30))
    await Task {}.value
    try #require(table.end > 400, "The first row must be above the visible area.")
    await table.addRow(height: 44, growthOfFirstRow: 100)
    await Task {}.value
    table.view.layoutIfNeeded()

    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

@MainActor
@Test("A reader stays at the end of a table view that moves before a row above gets shorter")
func readerStaysAtTheEndOfATableViewThatMovesBeforeARowAboveGetsShorter() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6))
    table.view.estimatedRowHeight = 0
    table.view.contentOffset.y = table.end
    await table.stream(paragraphs(30))
    await Task {}.value
    try #require(table.end > 400, "The first row must be above the visible area.")
    table.view.contentSize.height -= 60
    table.resize(row: 0, to: 340)
    try #require(table.view.contentOffset.y < table.end - 1)
    await Task {}.value

    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

/// The document fills the screen, so the reader's place is in the text that goes away.
///
/// The view scrolls once more for its new height, so only a second change above shows whether the views still
/// follow the end.
@MainActor
@Test("A reader stays at the end of a table view if a row above gets shorter after a new text")
func readerStaysAtTheEndOfATableViewAfterATextWasReplaced() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(30), documentFillsScreen: true)
    table.view.estimatedRowHeight = 0
    table.view.contentOffset.y = table.end
    await Task {}.value
    await table.stream("Another text\n\n" + paragraphs(20))
    table.view.contentOffset.y = table.end
    await Task {}.value
    try #require(table.end > 400, "The first row must be above the visible area.")
    for height in [370, 340] as [CGFloat] {
        table.view.contentSize.height -= 30
        table.resize(row: 0, to: height)
        try #require(table.view.contentOffset.y < table.end - 1)
        await Task {}.value
    }

    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

/// A list shows another document in a cell that it uses again, as it does while the reader scrolls
/// to the end of a feed.
@MainActor
@Test("A table view keeps its offset if the app adds a row after a cell has shown another document")
func tableViewKeepsItsOffsetAfterACellShowedAnotherDocument() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(30), documentFillsScreen: true)
    table.view.estimatedRowHeight = 0
    table.view.contentOffset.y = table.end
    await Task {}.value
    table.showAnotherDocument(inRow: 1)
    await table.stream("Another text\n\n" + paragraphs(20))
    let offset = table.end
    table.view.contentOffset.y = offset
    await table.addRow(height: 100)

    #expect(table.view.contentOffset.y == offset)
}

/// Without `reloadData`, another document is a change to the conversation, and its end is not where the reader was.
@MainActor
@Test("A table view keeps its offset if a cell shows a longer document in place of a grown one")
func tableViewKeepsItsOffsetIfACellShowsALongerDocument() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(30), documentFillsScreen: true)
    table.view.contentOffset.y = table.end
    await table.stream(paragraphs(31))
    let offset = table.view.contentOffset.y
    await table.showAnotherDocument(inRow: 1, text: "Another text\n\n" + paragraphs(60))
    table.resizeDocument()

    try #require(table.end > offset + 100)
    #expect(table.view.contentOffset.y == offset)
}

/// A table view hides the cells of rows that left the screen, and the content may never grow for a document
/// that gets its height there.
@MainActor
@Test("A new footer leaves a reader at the end in place if a hidden document has got its height")
func footerLeavesTheReaderInPlaceAfterAHiddenDocumentGotItsHeight() async throws {
    let table = try await TableWithDocumentInARow(
        text: paragraphs(30),
        textAbove: paragraphs(3),
        documentFillsScreen: true
    )
    table.view.estimatedRowHeight = 0
    table.view.contentOffset.y = table.end
    await Task {}.value
    await table.layoutDocument(paragraphs(2), row: 0)
    table.resizeDocumentView(row: 0)
    let offset = table.view.contentOffset.y
    try #require(offset == table.end && table.hidesDocument(inRow: 0))
    await table.addFooter(height: 100)

    #expect(table.end == offset + 100)
    #expect(table.view.contentOffset.y == offset)
}

/// The reader's place is in the row above, so the new text does not count as one that replaces theirs.
@MainActor
@Test("A reader who came to the end follows the row there if it takes its height afterwards")
func readerFollowsTheRowAtTheEndThatTakesItsHeightLater() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6))
    table.view.estimatedRowHeight = 0
    table.view.contentOffset.y = table.end
    await Task {}.value
    await table.layoutDocument("Another text\n\n" + paragraphs(8))
    table.resizeDocumentView()
    let offset = table.view.contentOffset.y
    table.resizeDocument()
    await Task {}.value

    #expect(table.end > offset + 1)
    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

/// The row has a height from before the text had its lines.
///
/// It takes the exact one after the last scroll of the text, as when the app opens the table at its end. Once the
/// reader has touched it, they stay in place, because a tap can also open a section in the row.
@MainActor
@Test(
    "A reader stays at the end of a table view whose row takes another height without a new text",
    arguments: [false, true]
)
func readerStaysAtTheEndAsARowTakesItsExactHeight(isTapped: Bool) async throws {
    let table = try await TableWithDocumentInARow(
        text: paragraphs(30),
        documentFillsScreen: true
    )
    table.resizeRowOfDocument(missing: 100)
    table.view.contentOffset.y = table.end
    await Task {}.value
    let end = table.end
    if isTapped {
        table.view.tap()
        await Task {}.value
    }
    table.awaitHeightOfRow()
    table.resizeRowOfDocument(missing: 0)
    await Task {}.value

    try #require(table.end == end + 100)
    #expect(abs(table.view.contentOffset.y - (isTapped ? end : table.end)) < 1)
}

@MainActor
@Test("A reader whom shorter content takes to the end of a table view stays there")
func readerStaysAtTheEndOfATableViewThatScrollsByItself() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6))
    table.view.contentOffset.y = table.end
    await table.stream(paragraphs(30))
    await Task {}.value
    table.view.contentOffset.y -= 60
    table.view.animationInNextResize = 0
    table.view.contentSize.height -= 60
    try #require(table.view.animationInNextResize == nil)
    #expect(!table.view.isScrollAnimating)
    await table.stream(paragraphs(31))

    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

/// UIKit goes back to the end at once, and then moves by the height that the content has lost once more (iOS 26.5
/// simulator, 2027-01-02).
@MainActor
@Test("A reader follows a growing text after a table view has moved twice for a shorter row")
func readerFollowsATableViewThatMovesTwiceForARow() async throws {
    let table = try await TableWithDocumentInARow(
        text: paragraphs(30),
        documentFillsScreen: true
    )
    table.view.contentOffset.y = table.end
    await table.stream(paragraphs(31))
    await Task {}.value
    try #require(abs(table.view.contentOffset.y - table.end) < 1)
    table.view.contentSize.height -= 100
    table.view.contentOffset.y = table.end
    table.view.contentOffset.y -= 100
    await table.stream(paragraphs(32))
    await Task {}.value

    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

/// UIKit rounds the offset to a pixel, which can be a fraction of a point past the end.
@MainActor
@Test("A reader whom a table view scrolls back to its end stays there", arguments: [0, 0.1])
func readerStaysAtTheEndOfATableViewThatScrollsBackToIt(roundingError: CGFloat) async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6))
    table.view.contentOffset.y = table.end
    await table.stream(paragraphs(30))
    await Task {}.value
    table.view.contentOffset.y -= 30
    table.view.animationInNextResize = 0
    table.view.contentSize.height -= 60
    for distance in [20, 0.8] {
        table.moveAsAnimation(to: table.end + distance)
        try #require(table.view.isScrollAnimating)
    }
    table.moveAsAnimation(to: table.end + roundingError)
    #expect(!table.view.isScrollAnimating)
}

@MainActor
@Test("A reader stays at the end of a table view that gets a row right after a document has grown")
func readerStaysAtTheEndOfATableViewThatGetsARowAfterADocumentHasGrown() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6))
    table.view.contentOffset.y = table.end
    await table.stream(paragraphs(7))
    await table.stream(paragraphs(30))
    await table.addRow(height: 44)

    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

@MainActor
@Test("A reader stays at the end of a table view that ignores a scroll for a larger text size")
func readerStaysAtTheEndOfATableViewThatIgnoresAScrollForLargerText() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6))
    table.view.contentOffset.y = table.end
    await table.layoutDocument { $0.layout.setStyle(TextSize.largest.style) }
    table.view.contentSize = table.view.contentSize
    table.view.ignoresScrolls = true
    table.resizeDocument()
    table.view.ignoresScrolls = false
    try #require(table.view.contentOffset.y < table.end - 1)
    await Task {}.value

    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

@MainActor
@Test("A reader above the end of a table view stays there when the app adds a row below a document")
func readerAboveTheEndOfATableViewKeepsTheirPlaceWhenARowIsAdded() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6))
    table.view.contentOffset.y = table.end
    await table.stream(paragraphs(7))
    let offset = table.end - 50
    table.view.contentOffset.y = offset
    await table.addRow(height: 44)

    #expect(abs(table.view.contentOffset.y - offset) < 1)
}

@MainActor
@Test("A table view keeps its offset if the app turns the scroll adjustment off as it adds a row")
func tableViewKeepsItsOffsetWithoutScrollAdjustment() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6))
    table.view.contentOffset.y = table.end
    await table.stream(paragraphs(7))
    let offset = table.view.contentOffset.y
    await table.addRow(height: 44) { _ in table.setScrollAdjustment(false) }

    #expect(table.view.contentOffset.y == offset)
}

@MainActor
@Test("An app that adds a row to a table view and scrolls elsewhere stays there")
func appScrollsATableViewAsItAddsARow() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6))
    table.view.contentOffset.y = table.end
    await table.stream(paragraphs(7))
    try #require(table.end > 20)
    await table.addRow(height: 44) {
        $0.scrollToRow(at: IndexPath(row: 0, section: 0), at: .top, animated: false)
    }

    #expect(table.view.contentOffset.y == 0)
}

@MainActor
@Test("An app that scrolls a table view right after it has added a row stays there")
func appScrollsATableViewWithEstimatedRowsAfterItAddsARow() async throws {
    let table = try await HostedTable()
    try await table.scrollToEnd()
    try await table.change(row: HostedTable.rowCount - 1) { $0 + "\n\nMore" }
    try #require(abs(table.view.contentOffset.y - table.end) < 1)
    await table.addButtons { $0.contentOffset.y -= 300 }

    #expect(table.view.numberOfRows(inSection: 0) == HostedTable.rowCount + 1)
    #expect(table.view.contentOffset.y < table.end - 200)
}

@MainActor
@Test("An animated scroll by the app goes on after a table view has started its own")
func appScrollsATableViewWithAnAnimationAfterItScrollsByItself() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6))
    table.view.estimatedRowHeight = 0
    table.view.contentOffset.y = table.end
    await table.stream(paragraphs(30))
    await Task {}.value
    table.view.contentSize.height -= 60
    table.resize(row: 0, to: 340)
    table.view.animationInNextResize = 0
    table.view.contentSize = table.view.contentSize
    table.view.setContentOffset(.zero, animated: true)
    await Task {}.value

    #expect(table.view.isScrollAnimating || table.view.contentOffset.y == 0)
}

@MainActor
@Test("An animated scroll by the app goes on when the content of the table view gets shorter")
func appScrollsATableViewWithAnAnimationAsItsContentGetsShorter() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6))
    table.view.contentOffset.y = table.end
    await table.stream(paragraphs(7))
    await table.addRow(height: 200)
    try #require(abs(table.view.contentOffset.y - table.end) < 1)
    await table.layoutDocument(paragraphs(8))

    table.view.setContentOffset(.zero, animated: true)
    table.view.contentSize.height -= 60
    table.moveAsAnimation(to: table.end + 40)
    table.resizeDocumentView()
    #expect(table.view.isScrollAnimating)
}

@MainActor
@Test("An animated scroll that the app starts as it adds a row to a table view goes on")
func appScrollsATableViewWithAnAnimationAsItAddsARow() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6))
    table.view.contentOffset.y = table.end
    await table.stream(paragraphs(7))
    await table.addRow(height: 44) { $0.setContentOffset(.zero, animated: true) }

    #expect(table.view.isScrollAnimating || table.view.contentOffset.y == 0)
    #expect(table.view.contentOffset.y < table.end - 1)
}

@MainActor
@Test("A reader stays at the end of a table view that moves twice for one change of its height")
func readerStaysAtTheEndOfATableViewThatMovesTwice() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6))
    table.view.contentOffset.y = table.end
    await table.stream(paragraphs(30))
    await Task {}.value
    try #require(table.end > 400)
    table.resize(row: 0, to: 340)
    table.view.contentOffset.y = table.end - 60
    await Task {}.value
    table.view.layoutIfNeeded()

    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

@MainActor
@Test("A reader stays at the end of a table view that puts its offset back once it has added a row")
func readerStaysAtTheEndOfATableViewThatPutsItsOffsetBackAfterARow() async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6), textAbove: paragraphs(3))
    table.view.contentOffset.y = table.end
    await table.stream(paragraphs(7))
    let offset = table.view.contentOffset.y
    table.view.offsetInNextLayout = offset
    await table.addRow(height: 44)

    try #require(table.end == offset + 44)
    try #require(table.view.offsetInNextLayout == nil)
    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

/// With several new rows, the end is more than a screen away, so each scroll takes the cells of other rows.
@MainActor
@Test(
    "A table view that goes back after every scroll stays there after a reload",
    arguments: [0, 4]
)
func tableViewThatHoldsItsOffsetStaysThereAfterAReload(newRowCount: Int) async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6), textAbove: paragraphs(3))
    table.view.contentOffset.y = table.end
    await table.stream(paragraphs(7))
    let offset = table.view.contentOffset.y
    table.view.offsetInNextLayout = offset
    table.view.holdsOffset = true
    table.appendRows(count: newRowCount, height: 400)
    table.view.reloadData()
    await table.stream(paragraphs(8))

    try #require(table.end > offset + 1)
    #expect(table.view.returnsToOffset < 10)
    #expect(table.view.contentOffset.y == offset)
}

@MainActor
@Test(
    "An app that puts the offset of a table view back after a document has grown stays there",
    arguments: [400, 400 + 1 / 3, 400.5] as [CGFloat]
)
func appPutsTheOffsetOfATableViewBack(heightAbove: CGFloat) async throws {
    let table = try await TableWithDocumentInARow(text: paragraphs(6), textAbove: paragraphs(3))
    table.resize(row: 0, to: heightAbove)
    let offset = table.end
    table.view.contentOffset.y = offset
    await table.layoutDocument(paragraphs(7))
    table.resizeDocument()
    try #require(table.view.contentOffset.y > offset)

    table.view.setContentOffset(CGPoint(x: 0, y: offset), animated: false)
    await Task {}.value
    table.view.layoutIfNeeded()
    #expect(abs(table.view.contentOffset.y - offset) < 1)
}

/// Returns text with a number of short paragraphs.
private func paragraphs(_ count: Int) -> String {
    (0..<count).map { "Paragraph \($0)" }.joined(separator: "\n\n")
}

/// A table view that counts as touched while a test says so, because a test cannot make a touch.
private final class TouchedTableView: UITableView {
    var isTouched = false

    /// Whether the table view counts as bouncing back from past its end.
    var isBouncing = false

    override var isTracking: Bool { isTouched }
    override var isDecelerating: Bool { isBouncing }

    /// Starts a touch that lands in the table view and stays there.
    func touchDown() {
        isTouched = true
        for case let recognizer as TouchDownRecognizer in gestureRecognizers ?? [] {
            recognizer.touchesBegan([], with: UIEvent())
        }
    }
}

/// A table view with a document in its header, which is a little taller than the table view and
/// gets the document's height after each change.
@MainActor
private struct TableWithDocument {
    let view = TouchedTableView(frame: CGRect(x: 0, y: 0, width: 320, height: 480))
    private let window: UIWindow
    private let document = DocumentStorage(width: 320, style: TextSize.standard.style)
    private let surface = MarkdownSurfaceView(frame: CGRect(x: 0, y: 0, width: 320, height: 1))

    init(leavesEndToHost: Bool = false) async throws {
        window = try makeWindow()
        view.contentInsetAdjustmentBehavior = .never
        surface.leavesEndToHost = leavesEndToHost
        surface.keepsVisibleContentInPlace = true
        surface.layout = document.layout
        window.addSubview(view)
        window.isHidden = false
        await change { $0.update(text: paragraphs(18), isComplete: false) }
        try #require(end > 0)
    }

    /// The largest content offset at which the table view rests.
    var end: CGFloat {
        max(0, view.contentSize.height - view.bounds.height)
    }

    /// The end of the table view once the header has the height of the document's layout.
    var nextEnd: CGFloat {
        max(0, surface.intrinsicContentSize.height - view.bounds.height)
    }

    /// Changes the document, waits for its layout and gives the header the document's new height.
    func change(
        _ update: (DocumentStorage) -> Void,
        beforeResize: () -> Void = {}
    ) async {
        update(document)
        await document.layout.waitForLayout()
        beforeResize()
        surface.frame.size.height = surface.intrinsicContentSize.height
        view.tableHeaderView = surface
        view.layoutIfNeeded()
        surface.layoutIfNeeded()
    }
}

/// A table view that ignores scrolls while a test says so, as UIKit does while it inserts rows.
///
/// It still reports them. It ignores at most 100, so a view that never stops cannot hang the test.
private final class StillTableView: UITableView {
    var ignoresScrolls = false
    private(set) var ignoredScrolls = 0

    /// Whether the table view counts as bouncing back from past its end.
    var isBouncing = false

    /// The offset that the table view goes back to in the first layout pass after a scroll, as UIKit
    /// does after it has inserted a row, or `nil` to keep its offset.
    var offsetInNextLayout: CGFloat?

    /// Whether the table view goes back to ``offsetInNextLayout`` after every scroll, up to 100 times.
    var holdsOffset = false
    private(set) var returnsToOffset = 0

    /// The offset to which the table view starts an animated scroll in the next change of its content
    /// size, as UIKit does when the content gets shorter, or `nil` to start none.
    var animationInNextResize: CGFloat?

    override var isDecelerating: Bool { isBouncing }

    /// Starts a touch that lands in the table view and has ended already when the views ask for it.
    func tap() {
        for case let recognizer as TouchDownRecognizer in gestureRecognizers ?? [] {
            recognizer.touchesBegan([], with: UIEvent())
        }
    }

    /// The size of the content, which is `dynamic` so that observers also see a size that a test sets.
    override dynamic var contentSize: CGSize {
        get { super.contentSize }
        set {
            super.contentSize = newValue
            if let offset = animationInNextResize {
                animationInNextResize = nil
                setContentOffset(CGPoint(x: 0, y: offset), animated: true)
            }
        }
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        if let offset = offsetInNextLayout, offset != contentOffset.y {
            returnsToOffset += 1
            if !holdsOffset || returnsToOffset == 100 {
                offsetInNextLayout = nil
            }
            setContentOffset(CGPoint(x: 0, y: offset), animated: false)
        }
    }

    override var contentOffset: CGPoint {
        get { super.contentOffset }
        set {
            guard ignoresScrolls, ignoredScrolls < 100 else {
                super.contentOffset = newValue
                return
            }
            ignoredScrolls += 1
        }
    }
}

/// A table view with a streaming document in its second row, which begins on the screen at the end
/// of the table view or fills the screen there.
///
/// The first row is empty or holds another document.
@MainActor
private final class TableWithDocumentInARow: NSObject, UITableViewDataSource, UITableViewDelegate {
    let view = StillTableView(frame: CGRect(x: 0, y: 0, width: 320, height: 480))
    private var heights: [CGFloat] = [400, 0]
    private let window: UIWindow
    private var documents = [
        DocumentStorage(width: 320, style: TextSize.standard.style),
        DocumentStorage(width: 320, style: TextSize.standard.style),
    ]
    private var surfaces: [Int: MarkdownSurfaceView] = [:]

    init(
        text: String,
        textAbove: String? = nil,
        documentFillsScreen: Bool = false
    ) async throws {
        window = try makeWindow()
        super.init()
        view.contentInsetAdjustmentBehavior = .never
        view.separatorStyle = .none
        for (row, text) in [textAbove, text].enumerated() {
            guard let text else {
                continue
            }
            let surface = MarkdownSurfaceView()
            surface.keepsVisibleContentInPlace = true
            surface.layout = documents[row].layout
            surfaces[row] = surface
            await layoutDocument(text, row: row)
        }
        heights[1] = documents[1].layout.height
        view.dataSource = self
        view.delegate = self
        window.addSubview(view)
        window.isHidden = false
        window.layoutIfNeeded()
        try #require(end > 0 && (end < 400) != documentFillsScreen)
    }

    /// The largest content offset at which the table view rests.
    var end: CGFloat {
        view.contentSize.height - view.bounds.height
    }

    /// Changes the text of the document and gives its view and its row the new height.
    func stream(_ text: String) async {
        await layoutDocument(text)
        resizeDocument()
    }

    /// Changes the text of a document and waits for its layout, but leaves its view and its row as
    /// they are.
    func layoutDocument(_ text: String, isComplete: Bool = false, row: Int = 1) async {
        await layoutDocument(row: row) { $0.update(text: text, isComplete: isComplete) }
    }

    /// Shows another document in a row, as a cell does that the table view gives to another row.
    func showAnotherDocument(inRow row: Int) {
        documents[row] = DocumentStorage(width: 320, style: TextSize.standard.style)
        surfaces[row]?.layout = documents[row].layout
    }

    /// Shows another document in a row that already has its text and its layout.
    func showAnotherDocument(inRow row: Int, text: String) async {
        documents[row] = DocumentStorage(width: 320, style: TextSize.standard.style)
        await layoutDocument(text, isComplete: true, row: row)
        surfaces[row]?.layout = documents[row].layout
    }

    /// Changes a document and waits for its layout, but leaves its view and its row as they are.
    func layoutDocument(row: Int = 1, _ update: (DocumentStorage) -> Void) async {
        update(documents[row])
        await documents[row].layout.waitForLayout()
    }

    /// Gives the view of the document the height of its layout, and then its row.
    ///
    /// The view of a row that sizes itself lays out at its new height before the row takes it.
    func resizeDocument() {
        resizeDocumentView()
        resize(row: 1, to: documents[1].layout.height)
    }

    /// Gives the row of the document a height that misses some points of its layout, but leaves its view as it is.
    func resizeRowOfDocument(missing: CGFloat) {
        resize(row: 1, to: documents[1].layout.height - missing)
    }

    /// Lets the view of the document wait for another height of its row, as it does after it has asked its cell
    /// for that.
    func awaitHeightOfRow() {
        surfaces[1]?.rowHeightCheck.awaitsHeight = true
    }

    /// Gives the view of a document the height of its layout, but not its row.
    func resizeDocumentView(row: Int = 1) {
        surfaces[row]?.frame.size.height = documents[row].layout.height
        window.layoutIfNeeded()
    }

    /// Returns whether the table view keeps the cell of a document that left the screen.
    func hidesDocument(inRow row: Int) -> Bool {
        surfaces[row]?.enclosingCell?.isHidden == true
    }

    /// Adds an empty footer below the rows.
    func addFooter(height: CGFloat) async {
        view.tableFooterView = UIView(frame: CGRect(x: 0, y: 0, width: 320, height: height))
        window.layoutIfNeeded()
        await Task {}.value
        window.layoutIfNeeded()
    }

    /// Gives the cell of the document the height of its layout, but not the content of the table
    /// view.
    func resizeDocumentCell() {
        view.cellForRow(at: IndexPath(row: 1, section: 0))?.frame.size.height =
            documents[1].layout.height
    }

    /// Moves the offset and reports it, as an animated scroll does in each frame.
    func moveAsAnimation(to offset: CGFloat) {
        view.willChangeValue(for: \.contentOffset)
        view.bounds.origin.y = offset
        view.didChangeValue(for: \.contentOffset)
    }

    /// Gives a row another height without a move of the offset.
    func resize(row: Int, to height: CGFloat) {
        heights[row] = height
        UIView.performWithoutAnimation {
            view.performBatchUpdates(nil)
        }
        window.layoutIfNeeded()
    }

    /// Lets the views of the documents set the offset, or makes them leave it alone.
    func setScrollAdjustment(_ isOn: Bool) {
        for surface in surfaces.values {
            surface.keepsVisibleContentInPlace = isOn
            surface.setNeedsLayout()
        }
        window.layoutIfNeeded()
    }

    /// Adds an empty row at the end, and lets the app scroll in the same turn of the main actor.
    func addRow(
        height: CGFloat,
        growthOfFirstRow: CGFloat = 0,
        scroll: (UITableView) -> Void = { _ in }
    ) async {
        insertRow(height: height, growthOfFirstRow: growthOfFirstRow)
        scroll(view)
        await Task {}.value
        window.layoutIfNeeded()
    }

    /// Adds empty rows at the end, which the table view shows after `reloadData`.
    func appendRows(count: Int, height: CGFloat) {
        heights += Array(repeating: height, count: count)
    }

    /// Adds an empty row once the document has its next text, right before its view learns of it.
    func insertRowWithNextText(height: CGFloat, growthOfFirstRow: CGFloat) {
        let layout = documents[1].layout
        layout.onChange = { [weak self, weak layout] _ in
            layout?.onChange = nil
            self?.insertRow(height: height, growthOfFirstRow: growthOfFirstRow)
        }
    }

    private func insertRow(height: CGFloat, growthOfFirstRow: CGFloat) {
        heights[0] += growthOfFirstRow
        heights.append(height)
        UIView.performWithoutAnimation {
            view.performBatchUpdates {
                view.insertRows(at: [IndexPath(row: heights.count - 1, section: 0)], with: .none)
            }
        }
    }

    func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        heights.count
    }

    func tableView(
        _ tableView: UITableView,
        heightForRowAt indexPath: IndexPath
    ) -> CGFloat {
        heights[indexPath.row]
    }

    func tableView(
        _ tableView: UITableView,
        cellForRowAt indexPath: IndexPath
    ) -> UITableViewCell {
        let cell = UITableViewCell(style: .default, reuseIdentifier: "row")
        if let surface = surfaces[indexPath.row] {
            let height = documents[indexPath.row].layout.height
            surface.frame = CGRect(x: 0, y: 0, width: 320, height: height)
            cell.contentView.addSubview(surface)
        }
        return cell
    }
}

/// A table view with a document in each row, some of them taller than the table view.
@MainActor
private final class HostedTable {
    static let rowCount = 6

    let view = UITableView(frame: CGRect(x: 0, y: 0, width: 320, height: 480))
    private var texts: [String]
    private let window: UIWindow
    private var source: UITableViewDiffableDataSource<Int, Int>?

    init(topInset: CGFloat = 0) async throws {
        texts = (0..<Self.rowCount).map { row in
            (0..<20).map { "Paragraph \($0) of document \(row)" }.joined(separator: "\n\n")
        }
        window = try makeWindow()
        view.contentInsetAdjustmentBehavior = .never
        view.contentInset.top = topInset
        view.register(UITableViewCell.self, forCellReuseIdentifier: "document")
        source = UITableViewDiffableDataSource(tableView: view) { [weak self] table, path, row in
            let cell = table.dequeueReusableCell(withIdentifier: "document", for: path)
            let text = row < Self.rowCount ? self?.texts[row] : nil
            cell.contentConfiguration = UIHostingConfiguration {
                if let text {
                    Markdown(text, isComplete: false)
                } else {
                    Text("Copy").frame(height: 44)
                }
            }
            return cell
        }
        window.addSubview(view)
        window.isHidden = false
        var snapshot = NSDiffableDataSourceSnapshot<Int, Int>()
        snapshot.appendSections([0])
        snapshot.appendItems(Array(0..<Self.rowCount))
        await source?.apply(snapshot, animatingDifferences: false)
        try await settle()
    }

    /// Changes the text of a row on screen and waits until its document has its new height.
    ///
    /// It does not check the height of the row. In the test runner a row follows only the first two
    /// height changes of its document, as `docs/Testing.md` says. It then keeps the height for the
    /// earlier text and is too short for the new one, which an app does not do.
    func change(row: Int, _ update: (String) -> String) async throws {
        let height = try #require(documentHeight(inRow: row))
        texts[row] = update(texts[row])
        applySnapshot { $0.reconfigureItems([row]) }
        try await settle { (self.documentHeight(inRow: row) ?? height) != height }
    }

    /// Returns the height of the document in a row, or `nil` if the row is not on screen.
    private func documentHeight(inRow row: Int) -> CGFloat? {
        view.cellForRow(at: IndexPath(row: row, section: 0)).flatMap {
            surfaces(in: $0).first?.intrinsicContentSize.height
        }
    }

    /// The largest content offset at which the table view rests.
    var end: CGFloat {
        view.contentSize.height - view.bounds.height
    }

    /// Scrolls to the last document twice, because the rows above it only have their real heights
    /// once they have been on screen.
    func scrollToEnd() async throws {
        for _ in 0..<2 {
            view.scrollToRow(
                at: IndexPath(row: Self.rowCount - 1, section: 0),
                at: .bottom,
                animated: false
            )
            try await settle()
        }
    }

    /// Adds a row of buttons below the documents, and lets the app scroll in the same turn of the
    /// main actor.
    func addButtons(scroll: (UITableView) -> Void = { _ in }) async {
        applySnapshot { $0.appendItems([Self.rowCount]) }
        scroll(view)
        for _ in 0..<3 {
            await Task {}.value
            window.layoutIfNeeded()
        }
    }

    private func applySnapshot(change: (inout NSDiffableDataSourceSnapshot<Int, Int>) -> Void) {
        if var snapshot = source?.snapshot() {
            change(&snapshot)
            source?.apply(snapshot, animatingDifferences: false)
        }
    }

    /// Lays the window out until a condition holds and every document on screen shows whole.
    ///
    /// A document that gets another height in a layout pass asks its cell to measure it again at
    /// the next frame, so each round lasts until then.
    func settle(until condition: () -> Bool = { true }) async throws {
        for _ in 0..<100 {
            window.layoutIfNeeded()
            for surface in shownSurfaces {
                await surface.layout?.waitForLayout()
            }
            window.layoutIfNeeded()
            await withCheckedContinuation { continuation in
                NextFrame.main.schedule {
                    continuation.resume()
                }
            }
            window.layoutIfNeeded()
            if condition(), showsWholeDocuments {
                return
            }
        }
        try #require(condition() && showsWholeDocuments)
    }

    private var showsWholeDocuments: Bool {
        let shown = shownSurfaces
        return !shown.isEmpty
            && shown.allSatisfy { abs($0.bounds.height - $0.intrinsicContentSize.height) < 1 }
    }

    private var shownSurfaces: [MarkdownSurfaceView] {
        view.visibleCells.flatMap { surfaces(in: $0) }
    }
}

@MainActor
@Test(
    "A reader at the end of a table view with lines sees the row that replaces the last one",
    arguments: [false, true]
)
func readerAtTheEndOfATableViewWithLinesSeesANewLastRow(measuresRowsAgain: Bool) async throws {
    let table = try await TableWithLines(
        texts: (0..<8).map { "Row \($0)\n\n" + paragraphs(6) },
        measuresRowsAgain: measuresRowsAgain
    )
    let shown = try #require(table.view.visibleCells.last.flatMap { surfaces(in: $0).first })
    try #require(shown.bounds.height > shown.intrinsicContentSize.height)

    await table.replaceLastRow(with: "A short question")

    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

@MainActor
@Test("A reader at the end of a table view sees the first line of a reply that starts empty")
func readerAtTheEndOfATableViewSeesTheFirstLineOfAReply() async throws {
    let texts = (0..<8).map { "Row \($0)\n\n" + paragraphs(6) }
    let table = try await TableWithLines(texts: texts + [""], isLastComplete: false)
    let end = table.end
    await table.addToLastRow("The first words")

    #expect(table.end > end)
    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

/// The row has its height before its new view has one, and the reader comes back to the end after that.
///
/// The row above can get taller meanwhile, which changes the height of the content.
@MainActor
@Test(
    "A reader at the end of a table view sees the first line of a reply that has got a new view",
    arguments: [false, true]
)
func readerAtTheEndOfATableViewSeesTheFirstLineInANewView(rowAboveGrows: Bool) async throws {
    let table = try await TableWithLines(
        texts: (0..<8).map { "Row \($0)\n\n" + paragraphs(6) } + [""],
        isLastComplete: false,
        bottomInset: 100
    )
    table.view.contentOffset.y -= 50
    await table.showLastRowInNewView()
    if rowAboveGrows {
        await table.add("\n\nAnother line", toRow: 7)
    }
    let end = table.end
    table.view.contentOffset.y = end
    await table.addToLastRow("The first words")

    #expect(table.end > end)
    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

@MainActor
@Test("A reader at the end of a table view sees a line that the app adds to a finished document")
func readerAtTheEndOfATableViewSeesANewLineOfAFinishedDocument() async throws {
    let table = try await TableWithLines(
        texts: (0..<8).map { "Row \($0)\n\n" + paragraphs(6) }
    )
    let end = table.end
    await table.addToLastRow("\n\nAnother line")

    #expect(table.end > end)
    #expect(abs(table.view.contentOffset.y - table.end) < 1)
}

/// The table view has only estimated the rows above, and it estimates them again for the new row.
///
/// That moves the offset, but not the text on the screen.
@MainActor
@Test("The text at the end of a table view stays in place if the app only adds a row")
func textAtTheEndOfATableViewStaysIfTheAppAddsARow() async throws {
    let table = try await TableWithLines(
        texts: (0..<8).map { "Row \($0)\n\n" + paragraphs(6) },
        bottomInset: 100
    )
    let distance = table.distanceFromTop(ofRow: 7)
    await table.addRow("A short question")

    try #require(table.showsLastRow)
    #expect(abs(table.distanceFromTop(ofRow: 7) - distance) < 1)
}

/// A table view with separator lines and a ``MarkdownView`` in each row, whose reader is at the end.
///
/// The rows size themselves, so UIKit makes them taller than their documents for the lines.
@MainActor
private final class TableWithLines: NSObject, UITableViewDataSource {
    let view = UITableView(frame: CGRect(x: 0, y: 0, width: 320, height: 480))
    private var documents: [MarkdownDocument]
    private let window: UIWindow

    /// Shows a text in each row.
    ///
    /// If `measuresRowsAgain` is `false`, a row keeps its first height. If `isLastComplete` is `false`, the
    /// text of the last row is still being written.
    init(
        texts: [String],
        measuresRowsAgain: Bool = true,
        isLastComplete: Bool = true,
        bottomInset: CGFloat = 0
    ) async throws {
        documents = texts.enumerated().map { row, text in
            MarkdownDocument(text, isComplete: isLastComplete || row < texts.count - 1)
        }
        window = try makeWindow()
        super.init()
        view.contentInsetAdjustmentBehavior = .never
        view.contentInset.bottom = bottomInset
        view.selfSizingInvalidation = measuresRowsAgain ? .enabled : .disabled
        view.register(Cell.self, forCellReuseIdentifier: "row")
        view.dataSource = self
        window.addSubview(view)
        window.isHidden = false
        for _ in 0..<3 {
            view.scrollToRow(at: lastRow, at: .bottom, animated: false)
            await settle()
        }
        try #require(end > 0 && abs(view.contentOffset.y - end) < 1)
    }

    /// The largest content offset at which the table view rests.
    var end: CGFloat {
        view.contentSize.height + view.contentInset.bottom - view.bounds.height
    }

    /// Removes the last row and adds another one in a second update, before the table view lays out its
    /// rows.
    func replaceLastRow(with text: String) async {
        let path = lastRow
        documents.removeLast()
        view.deleteRows(at: [path], with: .none)
        documents.append(MarkdownDocument(text))
        view.insertRows(at: [path], with: .none)
        await settle()
    }

    /// Adds a row with a finished document at the end.
    func addRow(_ text: String) async {
        documents.append(MarkdownDocument(text))
        view.insertRows(at: [lastRow], with: .none)
        await settle()
    }

    /// Adds text to the end of the document in the last row.
    func addToLastRow(_ text: String) async {
        await add(text, toRow: documents.count - 1)
    }

    /// Adds text to the end of the document in a row.
    func add(_ text: String, toRow row: Int) async {
        documents[row].text += text
        await settle()
    }

    /// Lets the cell of the last row show its document in a new view.
    func showLastRowInNewView() async {
        (view.cellForRow(at: lastRow) as? Cell)?.replaceView()
        await settle()
    }

    /// Returns how far below the top of the table view a row begins, which is less than 0 if the row
    /// begins above it.
    func distanceFromTop(ofRow row: Int) -> CGFloat {
        view.rectForRow(at: IndexPath(row: row, section: 0)).minY - view.contentOffset.y
    }

    var showsLastRow: Bool {
        view.cellForRow(at: lastRow) != nil
    }

    private var lastRow: IndexPath {
        IndexPath(row: documents.count - 1, section: 0)
    }

    /// Lays the window out before and after the documents on screen have their layouts, and lets the
    /// views compare their heights with those of their rows at the next frame.
    private func settle() async {
        for _ in 0..<4 {
            window.layoutIfNeeded()
            for surface in view.visibleCells.flatMap({ surfaces(in: $0) }) {
                await surface.layout?.waitForLayout()
            }
            await withCheckedContinuation { continuation in
                NextFrame.main.schedule { continuation.resume() }
            }
        }
        window.layoutIfNeeded()
    }

    func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        documents.count
    }

    func tableView(
        _ tableView: UITableView,
        cellForRowAt indexPath: IndexPath
    ) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: "row", for: indexPath)
        (cell as? Cell)?.markdownView.document = documents[indexPath.row]
        return cell
    }

    /// A cell whose view keeps to the edges of the content with Auto Layout.
    private final class Cell: UITableViewCell {
        private(set) var markdownView = MarkdownView()

        override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
            super.init(style: style, reuseIdentifier: reuseIdentifier)
            addView()
        }

        @available(*, unavailable)
        required init?(coder: NSCoder) {
            fatalError("The cell is created in code only.")
        }

        /// Shows the document in a new view, which has no height yet.
        func replaceView() {
            let document = markdownView.document
            markdownView.removeFromSuperview()
            markdownView = MarkdownView()
            markdownView.document = document
            addView()
        }

        private func addView() {
            markdownView.preferredMaxLayoutWidth = 320
            markdownView.translatesAutoresizingMaskIntoConstraints = false
            contentView.addSubview(markdownView)
            NSLayoutConstraint.activate([
                markdownView.leadingAnchor.constraint(equalTo: contentView.leadingAnchor),
                markdownView.trailingAnchor.constraint(equalTo: contentView.trailingAnchor),
                markdownView.topAnchor.constraint(equalTo: contentView.topAnchor),
                markdownView.bottomAnchor.constraint(equalTo: contentView.bottomAnchor),
            ])
        }
    }
}
