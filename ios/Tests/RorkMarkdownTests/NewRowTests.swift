import SwiftUI
import Testing
import UIKit

@testable @_spi(TextEngine) import RorkMarkdown

@MainActor
@Test(
    "A page of finished documents leaves a reader at the end in place",
    arguments: ListKind.allCases
)
func pageOfFinishedDocumentsLeavesTheReaderInPlace(kind: ListKind) async throws {
    let list = try await ListOfDocuments(kind: kind)
    let distance = list.distanceFromTop(ofRow: 7)
    await list.addRows((0..<6).map { MarkdownDocument(paragraphs(1 + $0 % 4)) }, laysOutLater: true)

    #expect(abs(list.distanceFromTop(ofRow: 7) - distance) < 1)
}

/// The first step passes rows whose documents have no heights yet, and some rows still wait for theirs after
/// the third one.
@MainActor
@Test(
    "A page of finished documents leaves a reader in place whom the app has just taken to the end",
    arguments: ListKind.allCases,
    [3, 8]
)
func pageLeavesTheReaderInPlaceAfterAJump(kind: ListKind, steps: Int) async throws {
    let list = try await ListOfDocuments(kind: kind, barHeight: 120, cells: .document, steps: steps)
    let distance = list.distanceFromTop(ofRow: 15)
    await list.addRows((0..<6).map { MarkdownDocument(paragraphs(1 + $0 % 4)) }, laysOutLater: true)

    #expect(abs(list.distanceFromTop(ofRow: 15) - distance) < 1)
}

/// The rows at the end have their heights by then, but no cells until the next layout pass.
@MainActor
@Test(
    "A page leaves a reader in place whom the app has taken from the top back to the end",
    arguments: ListKind.allCases,
    [0, 40]
)
func pageLeavesTheReaderInPlaceAfterAJumpBack(kind: ListKind, barHeight: CGFloat) async throws {
    let list = try await ListOfDocuments(kind: kind, barHeight: barHeight)
    list.view.contentOffset.y = 0
    await list.settle()
    list.view.contentOffset.y = list.end
    await list.settle()
    try #require(abs(list.view.contentOffset.y - list.end) < 1)
    let distance = list.distanceFromTop(ofRow: 7)
    await list.addRows((0..<6).map { MarkdownDocument(paragraphs(1 + $0 % 4)) }, laysOutLater: true)

    #expect(abs(list.distanceFromTop(ofRow: 7) - distance) < 1)
}

/// The last row gets its earlier cell back, which still shows the document, so no view reports anything.
@MainActor
@Test(
    "A page leaves a reader in place if the last row gets its earlier cell back after a jump",
    arguments: ListKind.allCases
)
func pageLeavesTheReaderInPlaceIfTheLastRowGetsItsCellBack(kind: ListKind) async throws {
    let list = try await ListOfDocuments(kind: kind, hasCellPerRow: true)
    list.view.contentOffset.y = 0
    await list.settle()
    list.view.contentOffset.y = list.end
    await list.settle()
    let distance = list.distanceFromTop(ofRow: 7)
    await list.addRows((0..<6).map { MarkdownDocument(paragraphs(1 + $0 % 4)) }, laysOutLater: true)

    #expect(abs(list.distanceFromTop(ofRow: 7) - distance) < 1)
}

/// A collection view gives a reused cell the height of its next row before the app gives it the document.
@MainActor
@Test(
    "A page leaves a reader in place after a jump past rows of other heights",
    arguments: ListKind.allCases
)
func pageLeavesTheReaderInPlaceAfterAJumpPastOtherHeights(kind: ListKind) async throws {
    let list = try await ListOfDocuments(kind: kind, hasShortRows: true)
    for _ in 0..<2 {
        list.view.contentOffset.y = 0
        await list.settle()
        list.view.contentOffset.y = list.end
        await list.settle()
    }
    let distance = list.distanceFromTop(ofRow: 13)
    await list.addRows((0..<6).map { MarkdownDocument(paragraphs(1 + $0 % 4)) }, laysOutLater: true)

    #expect(abs(list.distanceFromTop(ofRow: 13) - distance) < 1)
}

/// The rows can take other heights than their estimates in the layout pass after the jump.
///
/// The reader is then past the end until UIKit has scrolled back, or above it until the views scroll. How much the
/// heights differ depends on the time that the texts take, so the test sets the distance itself. In SwiftUI cells,
/// the rows can still take up to 36 points less, so the distance is larger there.
@MainActor
@Test(
    "A page leaves a reader in place who is not exactly at the end after a jump",
    arguments: ListKind.allCases,
    [(CellKind.markdownView, -4), (.markdownView, 0), (.markdownView, 36), (.document, -60)]
)
func pageLeavesTheReaderInPlaceRightAfterAJump(
    kind: ListKind,
    start: (cells: CellKind, distancePastEnd: CGFloat)
) async throws {
    let list = try await ListOfDocuments(kind: kind, cells: start.cells, hasCellPerRow: true)
    list.view.contentOffset.y = 0
    await list.settle()
    list.view.contentOffset.y = list.end
    list.view.contentOffset.y += max(0, start.distancePastEnd)
    list.view.contentInset.bottom -= min(0, start.distancePastEnd)
    CATransaction.flush()
    let row = list.rowCount - 1
    let distance = list.distanceFromTop(ofRow: row)
    await list.addRows((0..<6).map { MarkdownDocument(paragraphs(1 + $0 % 4)) }, laysOutLater: true)

    #expect(abs(list.distanceFromTop(ofRow: row) - distance) < 1)
}

/// A table view guesses the heights of the rows above again for the new ones, and moves its cells before its offset.
///
/// It lays out the views in the cells in between, and a view whose text has just taken its height scrolls then. The
/// table view asks for the new cells shortly before, so the test asks the views for a scroll there. The new texts
/// have their heights already, so that no layout in the background decides which view scrolls when.
@MainActor
@Test("A page leaves a reader in place while a table view moves its rows for it")
func pageLeavesTheReaderInPlaceWhileATableViewMovesItsRows() async throws {
    let list = try await ListOfDocuments(
        kind: .tableView,
        barHeight: 120,
        cells: .document,
        steps: 3
    )
    let distance = list.distanceFromTop(ofRow: 15)
    list.willReturnCell = { [view = list.view] in
        for surface in view.surfaces {
            surface.returnToScrollAnchor()
        }
    }
    await list.addRows((0..<6).map { MarkdownDocument(paragraphs(1 + $0 % 4)) })

    #expect(abs(list.distanceFromTop(ofRow: 15) - distance) < 1)
}

/// The app adds a finished question, which moves nobody, and then an answer that grows.
///
/// UIKit estimates the rows again for each new one and does not report every move of the offset for that.
@MainActor
@Test(
    "A reader follows a growing text in a new row below another new row of a table view",
    arguments: [(CellKind.markdownView, true, 40), (.document, false, 200)]
)
func readerFollowsATextBelowAQuestionInATableView(
    cells: CellKind,
    hasShortRows: Bool,
    barHeight: CGFloat
) async throws {
    let list = try await ListOfDocuments(
        kind: .tableView,
        barHeight: barHeight,
        cells: cells,
        hasCellPerRow: true,
        hasShortRows: hasShortRows,
        steps: 3
    )
    await list.addRows([MarkdownDocument("A question")])
    for _ in 0..<4 {
        await list.settle()
    }
    try #require(list.end - list.view.contentOffset.y > 1)
    await list.addGrowingAnswer()

    #expect(abs(list.end - list.view.contentOffset.y) < 1)
}

/// The app shows the whole text again with `reconfigureRows` for each piece, and does not say that it grows.
///
/// UIKit takes two scrolls of the views back while it does that, and reports only the second one.
@MainActor
@Test("A reader follows a growing text that an app shows again for each piece in a table view")
func readerFollowsATextThatTheAppShowsAgain() async throws {
    let list = try await ListOfDocuments(kind: .tableView, barHeight: 120, cells: .text)
    let answer = MarkdownDocument("The gauge", isComplete: false)
    await list.addRows([answer])
    for visit in 0..<8 {
        answer.append(" was clean at visit \(visit).\n\nIt")
        list.showLastRowAgain()
        await list.settle()
    }

    #expect(abs(list.end - list.view.contentOffset.y) < 1)
}

/// The app adds a finished question, and UIKit measures rows above the screen before the answer comes.
///
/// UIKit does so once the app is idle, which the test runner never is. The test therefore calls the private method
/// of `UITableView` for it, `_prefetchCellAtGlobalRow:aboveVisibleRange:` (iOS 26.5 and 27.2 simulators,
/// 2027-01-02). One of the rows is taller than its estimate and one is shorter.
@MainActor
@Test(
    "A reader follows a growing text after a table view has measured rows above the screen",
    .enabled(
        if: UITableView.methodThatMeasuresRowsAhead != nil,
        "This version of UIKit has no _prefetchCellAtGlobalRow:aboveVisibleRange:"
    )
)
func readerFollowsATextAfterATableViewMeasuredRowsAbove() async throws {
    let list = try await ListOfDocuments(kind: .tableView, barHeight: 120, cells: .document)
    await list.addRows([MarkdownDocument("A question")])
    let distance = list.distanceFromTop(ofRow: 15)
    var growth: [CGFloat] = []
    for distance in 1...3 {
        growth.append(try await list.measureRowAboveScreen(distance: distance))
    }
    try #require(growth.contains { $0 > 1 } && growth.contains { $0 < -1 })
    #expect(abs(list.distanceFromTop(ofRow: 15) - distance) < 1)
    #expect(!list.view.isScrollAnimating)

    await list.addGrowingAnswer()
    #expect(abs(list.end - list.view.contentOffset.y) < 1)
}

/// The app scrolls up before the answer comes, or in the same moment.
@MainActor
@Test(
    "An answer below a question leaves the reader where the app has scrolled up to in a table view",
    arguments: [false, true]
)
func answerLeavesTheReaderWhereTheAppScrolledUpTo(scrollsWithAnswer: Bool) async throws {
    let list = try await ListOfDocuments(kind: .tableView, barHeight: 200, cells: .document)
    await list.addRows([MarkdownDocument("A question")])
    let scrollUp = { (view: UIScrollView) in view.contentOffset.y -= 150 }
    if !scrollsWithAnswer {
        scrollUp(list.view)
        await list.settle()
    }
    await list.addGrowingAnswer(scroll: scrollsWithAnswer ? scrollUp : { _ in })

    #expect(list.end - list.view.contentOffset.y > 100)
}

/// A chat that opens at its top has no cells at its end yet, so the reader has not seen the earlier end even if the
/// rows come after the jump.
///
/// A table view has only guessed the heights of its rows by then, and it can stay where the jump ended, so that order
/// counts only for a collection view. Close to the end, a collection view can stay there too, as a list of labels does,
/// so only rows that come first count there.
@MainActor
@Test(
    "New rows in the same turn as a jump to the end take the reader to the new end",
    arguments: [
        (ListKind.collectionView, true, false), (.collectionView, false, false),
        (.collectionView, false, true), (.tableView, false, false),
    ]
)
func pageInTheSameTurnAsAJumpTakesTheReaderAlong(
    kind: ListKind,
    jumpsFirst: Bool,
    isCloseToEnd: Bool
) async throws {
    let list = try await ListOfDocuments(kind: kind, cells: .document, hasCellPerRow: true)
    list.view.contentOffset.y = isCloseToEnd ? list.end - 36 : 0
    await list.settle()
    if jumpsFirst {
        list.view.contentOffset.y = list.end
    }
    let page = (0..<6).map { MarkdownDocument(paragraphs(1 + $0 % 4)) }
    await list.addRows(page, laysOutLater: true) { view in
        if !jumpsFirst {
            let end = view.contentSize.height + view.contentInset.bottom - view.bounds.height
            view.contentOffset.y = end
        }
    }

    #expect(abs(list.end - list.view.contentOffset.y) < 1)
}

/// UIKit takes the reader up by the height of the removed row, so the text at the end is lower on the screen when the
/// document comes.
@MainActor
@Test(
    "A finished document leaves a reader in place at the end of a list that has lost its last row",
    arguments: CellKind.allCases,
    [false, true]
)
func documentLeavesTheReaderInPlaceAfterARemovedRow(
    cells: CellKind,
    comesLater: Bool
) async throws {
    let list = try await ListOfDocuments(kind: .collectionView, cells: cells)
    await list.addRows([MarkdownDocument("Somebody is typing")])
    await list.scrollToEnd(steps: 2)
    let row = list.rowCount - 2
    let distance = list.distanceFromTop(ofRow: row) + list.frame(ofRow: row + 1).height
    list.removeLastRow()
    if comesLater {
        await list.settle()
    }
    await list.addRows([MarkdownDocument(paragraphs(6))], laysOutLater: true)

    #expect(abs(list.distanceFromTop(ofRow: row) - distance) < 1)
}

/// The cell of the new row still shows the text of a row that left the screen on the way.
///
/// A collection view that prefetches cells keeps those of such rows for a while, and the next row can get a new one.
@MainActor
@Test(
    "A reused cell leaves a reader at the end in place when it gets the text of another message",
    arguments: ListKind.allCases
)
func reusedCellLeavesTheReaderInPlace(kind: ListKind) async throws {
    let list = try await ListOfDocuments(kind: kind, cells: .text)
    (list.view as? UICollectionView)?.isPrefetchingEnabled = false
    list.view.contentOffset.y = 0
    await list.settle()
    await list.scrollToEnd(steps: 8)
    let distance = list.distanceFromTop(ofRow: 15)
    await list.addRows([MarkdownDocument(paragraphs(12))])

    try #require(list.rowsInReusedCells.contains(16))
    #expect(abs(list.distanceFromTop(ofRow: 15) - distance) < 1)
}

@MainActor
@Test("Finished documents leave a reader in place if the app reloads the list with them")
func reloadWithFinishedDocumentsLeavesTheReaderInPlace() async throws {
    let list = try await ListOfDocuments(kind: .collectionView)
    let distance = list.distanceFromTop(ofRow: 7)
    await list.addRows((0..<6).map { MarkdownDocument(paragraphs(1 + $0 % 4)) }, reloadsData: true)

    #expect(abs(list.distanceFromTop(ofRow: 7) - distance) < 1)
}

@MainActor
@Test(
    "A reader of a grown text goes to the new end if the app reloads the list with new rows",
    arguments: [1, 6],
    [false, true]
)
func reloadAfterAGrowingTextTakesTheReaderAlong(rowCount: Int, isAtRest: Bool) async throws {
    try await reloadAfterAGrowingText(kind: .collectionView, rowCount: rowCount, isAtRest: isAtRest)
}

@MainActor
@Test(
    "A reader of a grown text goes to the new end if the app reloads the table view with new rows",
    arguments: [1, 6],
    [false, true]
)
func reloadOfATableViewTakesTheReaderAlong(rowCount: Int, isAtRest: Bool) async throws {
    try await reloadAfterAGrowingText(kind: .tableView, rowCount: rowCount, isAtRest: isAtRest)
}

/// The last Markdown view leaves the table view before a new one comes.
@MainActor
@Test("A reader goes to the new end if a reload takes all cells out of the table view")
func reloadThatTakesAllCellsOutTakesTheReaderAlong() async throws {
    let list = try await ListOfDocuments(kind: .tableView)
    let document = MarkdownDocument(isComplete: false)
    await list.addRows([document]) { $0.scrollToEnd() }
    try await list.write(document)
    try await list.finishAnimations()
    for cell in list.view.cellsOfRows {
        cell.removeFromSuperview()
    }
    list.reload(adding: [MarkdownDocument(paragraphs(2))])
    await list.settle()

    #expect(abs(list.end - list.view.contentOffset.y) < 1)
}

/// The next `reloadData` comes before UIKit has put the rows back after the one before.
@MainActor
@Test(
    "A reader stays at the end if the app reloads the table view for each piece of a text",
    arguments: [1, 6],
    CellKind.allCases
)
func reloadForEachPieceKeepsTheReaderAtTheEnd(rowCount: Int, cells: CellKind) async throws {
    let list = try await ListOfDocuments(kind: .tableView, cells: cells)
    var document = MarkdownDocument(isComplete: false)
    await list.addRows([document])
    await list.scrollToEnd(steps: 4)
    for _ in 0..<3 {
        document.append("Some more words that need a line. ")
        if cells == .text {
            list.reload()
        }
        await list.settle()
    }
    try #require(abs(list.end - list.view.contentOffset.y) < 1)
    for step in 0..<20 {
        if step % 5 == 0 {
            document = MarkdownDocument(isComplete: false)
            let others = (1..<rowCount).map { _ in MarkdownDocument(paragraphs(2)) }
            list.reload(adding: others + [document])
        }
        document.append("Some more words that need a line. ")
        list.reload()
        list.view.layoutIfNeeded()
        await Task.yield()
    }
    await list.settle()

    #expect(abs(list.end - list.view.contentOffset.y) < 1)
}

/// A row seems to be 52 points high at first, so all rows seem to fit on a screen of 700 points.
@MainActor
@Test(
    "A reader of a grown text goes to the new end if the app reloads the list once or twice in a row",
    arguments: [1, 2],
    [CGFloat(480), 700]
)
func reloadsInARowTakeTheReaderAlong(calls: Int, height: CGFloat) async throws {
    let list = try await ListOfDocuments(kind: .collectionView, height: height)
    let document = MarkdownDocument(isComplete: false)
    await list.addRows([document]) { $0.scrollToEnd() }
    try await list.write(document)
    try await list.finishAnimations()
    for _ in 0..<calls {
        list.reload(adding: [MarkdownDocument(paragraphs(2))])
        list.view.layoutIfNeeded()
    }
    await list.settle()

    #expect(abs(list.end - list.view.contentOffset.y) < 1)
}

/// The table view then forgets the heights of all rows, so it moves the reader before it shows their row.
@MainActor
@Test("A reader of a grown text goes to the new end if the app reloads the table twice at once")
func reloadsOfATableViewAtOnceTakeTheReaderAlong() async throws {
    let list = try await ListOfDocuments(kind: .tableView)
    let document = MarkdownDocument(isComplete: false)
    await list.addRows([document]) { $0.scrollToEnd() }
    try await list.write(document)
    try await list.finishAnimations()
    for _ in 0..<2 {
        list.reload(adding: [MarkdownDocument(paragraphs(2))])
    }
    await list.settle()

    #expect(abs(list.end - list.view.contentOffset.y) < 1)
}

/// Lets a text grow in the last row, reloads the list with new rows and expects the reader at the new end.
@MainActor
private func reloadAfterAGrowingText(kind: ListKind, rowCount: Int, isAtRest: Bool) async throws {
    let list = try await ListOfDocuments(kind: kind)
    let document = MarkdownDocument(isComplete: false)
    await list.addRows([document]) { $0.scrollToEnd() }
    try await list.write(document)
    if isAtRest {
        try await list.finishAnimations()
    }
    let added = (0..<rowCount).map { _ in MarkdownDocument(paragraphs(2)) }
    await list.addRows(added, reloadsData: true)

    #expect(abs(list.end - list.view.contentOffset.y) < 1)
}

@MainActor
@Test(
    "A reader of a grown text stays at the end if the app reloads the list without the last rows",
    arguments: [1, 2],
    [false, true]
)
func reloadWithoutTheLastRowsLeavesTheReaderAtTheEnd(rowCount: Int, isAtRest: Bool) async throws {
    let list = try await ListOfDocuments(kind: .collectionView)
    let document = MarkdownDocument(isComplete: false)
    await list.addRows([document]) { $0.scrollToEnd() }
    try await list.write(document)
    if isAtRest {
        try await list.finishAnimations()
    }
    list.reload(removingLast: rowCount)
    await list.settle()

    #expect(list.end > 0 && abs(list.end - list.view.contentOffset.y) < 1)
}

@MainActor
@Test(
    "Older documents above a reader at the end leave them there",
    arguments: ListKind.allCases
)
func olderDocumentsLeaveTheReaderAtTheEnd(kind: ListKind) async throws {
    let list = try await ListOfDocuments(kind: kind)
    let older = (0..<6).map { MarkdownDocument(paragraphs(1 + $0 % 4)) }
    await list.addRows(older, aboveOthers: true)

    #expect(abs(list.end - list.view.contentOffset.y) < 1)
}

/// Without a bar at the bottom, all new rows are below the screen and have no cell.
@MainActor
@Test(
    "A reader above new rows is back at their text after the phone turned and turned back",
    arguments: [0, 40],
    [260, 480]
)
func readerAboveNewRowsIsBackAfterTwoTurns(barHeight: CGFloat, width: CGFloat) async throws {
    let list = try await ListOfDocuments(kind: .collectionView, barHeight: barHeight)
    await list.addRows((0..<6).map { MarkdownDocument(paragraphs(1 + $0 % 4)) })
    let distance = list.distanceFromTop(ofRow: 7)
    await list.setWidth(width)
    await list.setWidth(320)

    #expect(abs(list.distanceFromTop(ofRow: 7) - distance) < 1)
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
        $0.scrollToEnd()
    }
    try await list.write(answer)

    #expect(abs(list.end - list.view.contentOffset.y) < 1)
}

/// No text has grown in the list before.
@MainActor
@Test("A reader at the end goes to the end of a new text after the app has emptied the last row")
func newTextInAnEmptiedRowTakesTheReaderAlong() async throws {
    let list = try await ListOfDocuments(kind: .collectionView)
    await list.addRows([MarkdownDocument(paragraphs(1))]) { $0.scrollToEnd() }
    try await list.finishAnimations()
    let answer = MarkdownDocument(isComplete: false)
    try await list.emptyLastRow(with: answer)
    try await list.write(answer, endsText: false)

    #expect(abs(list.end - list.view.contentOffset.y) < 1)
}

/// The list scrolls to the end that it had when the scroll began.
///
/// A table view does the same in an app. In the test runner, it ends the scroll as soon as a row takes
/// another height.
@MainActor
@Test("An answer that grows during an animated scroll to the end takes the reader along after it")
func answerTakesTheReaderAlongAfterAnAnimatedScroll() async throws {
    let list = try await ListOfDocuments(kind: .collectionView)
    let answer = MarkdownDocument(paragraphs(1), isComplete: false)
    await list.addRows([answer])
    list.view.contentOffset.y -= 100
    await list.settle()
    list.view.scrollToEnd(animated: true)
    let scroll = AnimatedScroll(to: list.end, in: list)
    try #require(list.view.isScrollAnimating)
    await scroll.move(toPart: 0.5)
    try await list.write(answer)
    await scroll.finish()

    #expect(abs(list.end - list.view.contentOffset.y) < 1)
}

@MainActor
@Test(
    "The answer leaves the reader at an earlier row that the app scrolled to with an animation",
    arguments: ListKind.allCases
)
func answerLeavesTheReaderAtAnEarlierRow(kind: ListKind) async throws {
    let list = try await ListOfDocuments(kind: kind)
    let answer = MarkdownDocument(isComplete: false)
    await list.addRows([answer]) { $0.scrollToEnd() }
    let target = list.view.contentOffset.y + list.distanceFromTop(ofRow: 7)
    list.view.setContentOffset(CGPoint(x: 0, y: target), animated: true)
    let scroll = AnimatedScroll(to: target, in: list)
    try #require(list.view.isScrollAnimating)
    await scroll.move(toPart: 0.1)
    try await list.write(answer, isOnScreen: false)
    await scroll.finish()

    #expect(abs(list.distanceFromTop(ofRow: 7)) < 1)
}

/// A list that loads its next page when its last row comes on screen would otherwise load every page.
@MainActor
@Test(
    "Finished rows that arrive during an animated scroll to the end leave the reader above them",
    arguments: ListKind.allCases
)
func rowsDuringAnAnimatedScrollLeaveTheReaderAboveThem(kind: ListKind) async throws {
    let list = try await ListOfDocuments(kind: kind)
    var scroll: AnimatedScroll?
    await list.addRows([MarkdownDocument(paragraphs(1))]) {
        $0.scrollToEnd(animated: true)
        scroll = AnimatedScroll(to: list.end, in: list)
    }
    try #require(list.view.isScrollAnimating)
    await scroll?.move(toPart: 0.9)
    await list.addRows((0..<6).map { MarkdownDocument(paragraphs(1 + $0 % 4)) })
    await scroll?.finish()
    let distance = list.distanceFromTop(ofRow: 8)
    await list.settle()

    #expect(abs(list.distanceFromTop(ofRow: 8) - distance) < 1)
    #expect(list.end - list.view.contentOffset.y > 400)
}

/// A table view makes a cell for the answer below the screen too, unlike a collection view.
@MainActor
@Test(
    "A table view follows an answer below a finished question without a scroll of the app",
    arguments: [true, false]
)
func tableViewFollowsAnAnswerBelowAQuestion(comesTogether: Bool) async throws {
    let list = try await ListOfDocuments(kind: .tableView)
    let question = MarkdownDocument("One more question")
    let answer = MarkdownDocument(isComplete: false)
    if comesTogether {
        await list.addRows([question, answer])
    } else {
        await list.addRows([question])
        await list.addRows([answer])
    }
    try await list.write(answer)

    #expect(abs(list.end - list.view.contentOffset.y) < 1)
}

/// If the content gets shorter then, UIKit returns to the end with an animation, which the test runner does
/// not play.
@MainActor
@Test(
    "A list stays at the end of finished rows that the app scrolled to",
    arguments: ListKind.allCases
)
func listStaysAtTheEndThatTheAppScrolledTo(kind: ListKind) async throws {
    let list = try await ListOfDocuments(kind: kind)
    await list.addRows((0..<6).map { MarkdownDocument(paragraphs(1 + $0 % 4)) }) {
        $0.scrollToEnd()
    }

    #expect(list.view.contentOffset.y > list.end - 1)
}

/// UIKit would take the cell away from a row without a height, and the text would never show.
@MainActor
@Test(
    "A row without a text takes the height of one that comes later",
    arguments: ListKind.allCases
)
func rowWithoutTextTakesTheHeightOfALaterText(kind: ListKind) async throws {
    let list = try await ListOfDocuments(kind: kind)
    let document = MarkdownDocument(isComplete: false)
    await list.addRows([document]) { $0.scrollToEnd() }
    let height = list.frame(ofRow: 8).height
    #expect(height > 0 && height < 1)
    try await list.write(document)

    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

private func paragraphs(_ count: Int) -> String {
    let sentences = String(repeating: "The gauge was clean at the visit. ", count: 9)
    return (0..<count).map { "Paragraph \($0). " + sentences }.joined(separator: "\n\n")
}

extension UITableView {
    /// The private method that measures one row off the screen, or `nil` if this version of UIKit has none.
    fileprivate nonisolated static var methodThatMeasuresRowsAhead: Method? {
        class_getInstanceMethod(
            self,
            NSSelectorFromString("_prefetchCellAtGlobalRow:aboveVisibleRange:")
        )
    }
}

/// The class of a list with rows that size themselves.
enum ListKind: CaseIterable {
    case collectionView
    case tableView
}

/// What a cell shows, which is a ``MarkdownView`` or a ``Markdown`` view with a document or with its text.
enum CellKind: CaseIterable {
    case markdownView
    case document
    case text
}

/// The steps of an animated scroll that the app has begun.
///
/// The test app has no scene, so UIKit moves no offset there. UIKit moves the target with the first row on
/// screen if rows above it take other heights, and so do these steps.
@MainActor
private struct AnimatedScroll {
    let list: ListOfDocuments
    let targetBelowRow: CGFloat

    init(to target: CGFloat, in list: ListOfDocuments) {
        self.list = list
        targetBelowRow = target - list.view.contentOffset.y - list.distanceFromTop(ofRow: 7)
    }

    /// The offset at which the scroll stops.
    private var target: CGFloat {
        list.view.contentOffset.y + list.distanceFromTop(ofRow: 7) + targetBelowRow
    }

    /// Moves the list by a part of the way that it still has to go.
    func move(toPart part: CGFloat) async {
        list.view.contentOffset.y += (target - list.view.contentOffset.y) * part
        await list.settle()
    }

    /// Makes the last step.
    func finish() async {
        list.view.contentOffset.y = target
        list.view.stopScrollingAndZooming()
        await list.settle()
    }
}

/// A list with a ``MarkdownView`` or a ``Markdown`` view in each row, whose reader is at its end.
///
/// No document has grown since. A bar can cover the bottom of the list. A new row then begins behind it and
/// has a cell at once.
@MainActor
private final class ListOfDocuments: NSObject, UITableViewDataSource, UICollectionViewDataSource {
    let view: UIScrollView
    private var documents: [MarkdownDocument]

    /// The documents whose rows take the exact heights a moment after they come on screen.
    private var laterDocuments: [MarkdownDocument] = []
    private let window: UIWindow
    private let cells: CellKind
    private let hasCellPerRow: Bool

    /// Runs each time a table view asks for a cell.
    var willReturnCell: () -> Void = {}

    /// The number of rows that can have a kind of cell of their own.
    private static let cellKindCount = 24

    /// Shows the documents and scrolls to the end in several steps.
    ///
    /// The rows take their heights on the way. In SwiftUI cells, the list shows 16 documents of several lengths
    /// instead of 8. They have no layout before the first step, which
    /// passes most of them. In the test runner, the last row can be too short even after 8 steps, and then takes
    /// its height with the next new row (iOS 27.2 simulator, 2026-12-31). If `hasCellPerRow` is `true`, no two
    /// rows share a cell. If `hasShortRows` is `true`, the list shows 14 documents, and every second one is a
    /// single line between long ones.
    init(
        kind: ListKind,
        height: CGFloat = 480,
        barHeight: CGFloat = 40,
        cells: CellKind = .markdownView,
        hasCellPerRow: Bool = false,
        hasShortRows: Bool = false,
        steps: Int = 8
    ) async throws {
        let isHosted = cells != .markdownView
        self.cells = cells
        self.hasCellPerRow = hasCellPerRow
        let counts =
            hasShortRows
            ? (0..<14).map { $0 % 2 == 0 ? 0 : 14 + $0 % 5 * 4 }
            : (0..<(isHosted ? 16 : 8)).map { isHosted ? 1 + $0 % 4 : 3 }
        documents = counts.enumerated().map {
            MarkdownDocument("Row \($0.offset)\n\n" + paragraphs($0.element))
        }
        window = try makeWindow()
        let frame = CGRect(x: 0, y: 0, width: 320, height: height)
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
        view.contentInset.bottom = barHeight
        if let table = view as? UITableView {
            table.separatorStyle = .none
            for row in 0..<Self.cellKindCount {
                table.register(TableCell.self, forCellReuseIdentifier: "row \(row)")
                table.register(UITableViewCell.self, forCellReuseIdentifier: "hosted \(row)")
            }
            table.dataSource = self
        } else if let list = view as? UICollectionView {
            for row in 0..<Self.cellKindCount {
                list.register(ListCell.self, forCellWithReuseIdentifier: "row \(row)")
                list.register(
                    UICollectionViewListCell.self,
                    forCellWithReuseIdentifier: "hosted \(row)"
                )
            }
            list.dataSource = self
        }
        for document in documents where !isHosted {
            await prepare(document)
        }
        window.addSubview(view)
        window.isHidden = false
        await scrollToEnd(steps: steps)
        try #require(end > height && abs(view.contentOffset.y - end) < 1)
    }

    /// The rows that got a cell with the content of another document, in the lists with SwiftUI cells.
    private(set) var rowsInReusedCells: Set<Int> = []

    /// The number of rows.
    var rowCount: Int {
        documents.count
    }

    /// The largest content offset at which the list rests.
    var end: CGFloat {
        view.contentSize.height + view.contentInset.bottom - view.bounds.height
    }

    /// Adds rows below the others or above them, as an update or with `reloadData`, and lets the app scroll in
    /// the same moment.
    func addRows(
        _ added: [MarkdownDocument],
        aboveOthers: Bool = false,
        laysOutLater: Bool = false,
        reloadsData: Bool = false,
        scroll: (UIScrollView) -> Void = { _ in }
    ) async {
        if laysOutLater {
            laterDocuments += added
        } else {
            for document in added {
                await prepare(document)
            }
        }
        let first = aboveOthers ? 0 : documents.count
        let paths = added.indices.map { IndexPath(row: first + $0, section: 0) }
        documents.insert(contentsOf: added, at: first)
        if reloadsData {
            reload()
        } else {
            (view as? UITableView)?.insertRows(at: paths, with: .none)
            (view as? UICollectionView)?.insertItems(at: paths)
        }
        scroll(view)
        await settle()
    }

    /// Lets a table view measure a row above the screen, as UIKit does when the app is idle.
    ///
    /// - Parameter distance: The number of rows from the first one on the screen up to the measured one.
    /// - Returns: The height that the content gains.
    /// - Throws: An error if UIKit has no method for it or no row is on the screen.
    func measureRowAboveScreen(distance: Int) async throws -> CGFloat {
        typealias Measure = @convention(c) (UITableView, Selector, Int, Bool) -> Void
        let table = try #require(view as? UITableView)
        let first = try #require(table.indexPathsForVisibleRows?.first).row
        let method = try #require(UITableView.methodThatMeasuresRowsAhead)
        let measure = unsafeBitCast(method_getImplementation(method), to: Measure.self)
        let height = table.contentSize.height
        measure(table, method_getName(method), first - distance, true)
        let growth = table.contentSize.height - height
        await settle()
        return growth
    }

    /// Lets a table view show the last row again without another cell.
    func showLastRowAgain() {
        let path = IndexPath(row: documents.count - 1, section: 0)
        (view as? UITableView)?.reconfigureRows(at: [path])
    }

    /// Adds a row with a text that is still being written, and lets it grow by several paragraphs.
    ///
    /// The app can scroll in the same moment as it adds the row.
    func addGrowingAnswer(scroll: (UIScrollView) -> Void = { _ in }) async {
        let answer = MarkdownDocument("The gauge", isComplete: false)
        await addRows([answer], scroll: scroll)
        for visit in 0..<6 {
            answer.append(" was clean at visit \(visit).\n\nIt")
            await settle()
        }
        for _ in 0..<4 {
            await settle()
        }
    }

    /// Removes the last row of a collection view in an update of its own.
    func removeLastRow() {
        documents.removeLast()
        let path = IndexPath(row: documents.count, section: 0)
        (view as? UICollectionView)?.deleteItems(at: [path])
    }

    /// Scrolls to the end in several steps, because the rows take their heights on the way.
    func scrollToEnd(steps: Int) async {
        for _ in 0..<steps {
            await settle()
            view.contentOffset.y = max(0, end)
        }
        await settle()
    }

    /// Removes the last rows, adds others at the end and calls `reloadData` without a layout pass.
    func reload(adding added: [MarkdownDocument] = [], removingLast count: Int = 0) {
        documents.removeLast(count)
        documents += added
        (view as? UITableView)?.reloadData()
        (view as? UICollectionView)?.reloadData()
    }

    /// Shows a document without a text in the last row of a collection view, without an update of the list,
    /// and waits until the row has lost its height.
    func emptyLastRow(with document: MarkdownDocument) async throws {
        await prepare(document)
        let row = documents.count - 1
        documents[row] = document
        let cell = view.cellOfRow(at: IndexPath(row: row, section: 0))
        try #require(cell as? ListCell).markdownView.document = document
        for _ in 0..<60 where frame(ofRow: row).height >= 1 {
            await settle()
        }
        try #require(frame(ofRow: row).height < 1)
    }

    /// Waits until the animations of earlier updates no longer move a row.
    ///
    /// `reloadData` keeps the cells that such an animation moves and hides all others (iOS 26.5 and 27.2
    /// simulators, 2026-12-31).
    func finishAnimations() async throws {
        let cells = { [view] in
            view.subviews.filter { $0 is UICollectionViewCell || $0 is UITableViewCell }
        }
        for _ in 0..<600 where cells().contains(where: { $0.layer.animationKeys() != nil }) {
            await settle()
        }
        try #require(cells().allSatisfy { $0.layer.animationKeys() == nil })
    }

    /// Gives the list another width.
    func setWidth(_ width: CGFloat) async {
        view.frame.size.width = width
        await settle()
    }

    /// Writes an answer of several lines into the last row and ends it if `endsText` is `true`.
    ///
    /// A row of a collection view takes its height only on screen, so the check waits for that.
    func write(
        _ answer: MarkdownDocument,
        isOnScreen: Bool = true,
        endsText: Bool = true
    ) async throws {
        answer.storage?.layout.synchronousBudget = .seconds(10)
        answer.append(String(repeating: "Some more words that need a line. ", count: 12))
        await settle()
        if endsText {
            answer.finish()
            await settle()
        }
        let height = try #require(answer.storage?.layout.height)
        for _ in 0..<60 where isOnScreen && frame(ofRow: documents.count - 1).height < height {
            await settle()
        }
        try #require(height > 100)
        try #require(!isOnScreen || frame(ofRow: documents.count - 1).height >= height)
    }

    /// Lays a document out, and lets all its later layouts end at once.
    ///
    /// A row that sizes itself does not take later heights of its view in the test runner (iOS 26.5
    /// simulator, 2026-12-23). In a new process, the usual time on the main actor would not be enough for
    /// the first texts.
    private func prepare(_ document: MarkdownDocument) async {
        await document.prepareForDisplay(
            width: 320,
            configuration: MarkdownView().configuration,
            compatibleWith: window.traitCollection
        )
        document.storage?.layout.synchronousBudget = .seconds(10)
    }

    /// Returns how far below the top of the list a row begins, which is less than 0 if the row begins
    /// above it.
    func distanceFromTop(ofRow row: Int) -> CGFloat {
        frame(ofRow: row).minY - view.contentOffset.y
    }

    /// Returns the frame of a row in the content.
    func frame(ofRow row: Int) -> CGRect {
        let path = IndexPath(row: row, section: 0)
        return (view as? UITableView)?.rectForRow(at: path)
            ?? (view as? UICollectionView)?.layoutAttributesForItem(at: path)?.frame ?? .zero
    }

    /// Waits for the next frame.
    func waitForFrame() async {
        await withCheckedContinuation { continuation in
            NextFrame.main.schedule { continuation.resume() }
        }
    }

    /// Lets the list take the exact heights of the documents on screen, in several frames.
    func settle() async {
        for _ in 0..<4 {
            window.layoutIfNeeded()
            for document in documents {
                await document.storage?.layout.waitForLayout()
            }
            await Task.yield()
            await waitForFrame()
        }
        window.layoutIfNeeded()
    }

    func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        documents.count
    }

    func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(
            withIdentifier: identifierOfCell(inRow: indexPath.row),
            for: indexPath
        )
        if let cell = cell as? TableCell {
            show(documents[indexPath.row], in: cell.markdownView)
        } else {
            if cell.contentConfiguration != nil {
                rowsInReusedCells.insert(indexPath.row)
            }
            cell.contentConfiguration = content(for: documents[indexPath.row])
        }
        willReturnCell()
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
        let cell = collectionView.dequeueReusableCell(
            withReuseIdentifier: identifierOfCell(inRow: indexPath.item),
            for: indexPath
        )
        if let cell = cell as? ListCell {
            show(documents[indexPath.item], in: cell.markdownView)
        } else if let cell = cell as? UICollectionViewListCell {
            if cell.contentConfiguration != nil {
                rowsInReusedCells.insert(indexPath.item)
            }
            cell.contentConfiguration = content(for: documents[indexPath.item])
        }
        return cell
    }

    private func content(for document: MarkdownDocument) -> any UIContentConfiguration {
        UIHostingConfiguration {
            if cells == .text {
                Markdown(document.text)
            } else {
                Markdown(document)
            }
        }
    }

    private func identifierOfCell(inRow row: Int) -> String {
        "\(cells == .markdownView ? "row" : "hosted") \(hasCellPerRow ? row : 0)"
    }

    private func show(_ document: MarkdownDocument, in markdownView: MarkdownView) {
        markdownView.document = document
        if laterDocuments.contains(where: { $0 === document }) {
            document.storage?.layout.synchronousBudget = .zero
        }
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

extension UIScrollView {
    /// Scrolls to the end as the article on collection views shows it.
    fileprivate func scrollToEnd(animated: Bool = false) {
        layoutIfNeeded()
        let end = CGRect(x: 0, y: contentSize.height - 1, width: 1, height: 1)
        scrollRectToVisible(end, animated: animated)
    }
}

extension UIView {
    /// The views below this one that show a text.
    fileprivate var surfaces: [MarkdownSurfaceView] {
        (self as? MarkdownSurfaceView).map { [$0] } ?? subviews.flatMap(\.surfaces)
    }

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
