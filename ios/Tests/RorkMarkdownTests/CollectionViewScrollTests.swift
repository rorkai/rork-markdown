import Testing
import UIKit

@testable import RorkMarkdown

/// The standard style with 40 points more above each heading, so that a document gets shorter above
/// the reader when it takes the standard style again.
@MainActor
private let styleWithSpaceAboveHeadings = {
    var style = TextSize.standard.style
    style.headingPadding[0].top += 40
    return style
}()

@MainActor
@Test("A reader inside a document keeps their text while the document grows below or above it")
func readerInsideAGrowingDocumentKeepsTheirText() async throws {
    let list = try await ListWithDocument()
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

/// UIKit does not always measure a row again in the frame of a new width.
///
/// The row then has a height that the document no longer needs.
@MainActor
@Test("A reader keeps their paragraph at a new width before and after the row has its height")
func readerKeepsTheirParagraphBeforeTheRowHasItsHeight() async throws {
    let list = try await ListWithDocument()
    let paragraph = try await list.showLongParagraph(at: 12)
    list.setWidthOnly(240)
    let place = try #require(list.top(of: paragraph))
    try #require(place > paragraph.top + 100)
    #expect(abs(list.view.contentOffset.y - place) < 1)

    await list.giveRowItsHeight()
    let latestPlace = try #require(list.top(of: paragraph))
    #expect(abs(list.view.contentOffset.y - latestPlace) < 1)
}

/// The row is too short for the paragraph until it has its new height.
@MainActor
@Test(
    "A reader near the end keeps their paragraph once its row is tall enough at a new width",
    arguments: [0, 2_000]
)
func readerNearTheEndKeepsTheirParagraphOnceTheRowIsTallEnough(heightBelow: CGFloat) async throws {
    let list = try await ListWithDocument()
    list.addSpaceBelowTheDocument(height: heightBelow)
    let paragraph = try await list.showLongParagraph(at: 34)
    list.setWidthOnly(240)
    #expect(abs(list.view.contentOffset.y - paragraph.top) < 1)

    await list.giveRowItsHeight()
    let place = try #require(list.top(of: paragraph))
    #expect(abs(list.view.contentOffset.y - place) < 1)
}

@MainActor
@Test("A list stays at its row if text arrives at a new width before the row is tall enough")
func listStaysAtItsRowIfTextArrivesBeforeTheRowIsTallEnough() async throws {
    let list = try await ListWithDocument()
    list.addSpaceBelowTheDocument(height: 2_000)
    let paragraph = try await list.showLongParagraph(at: 34)
    list.setWidthOnly(240)
    await list.update { $0.update(text: longParagraphs(41), isComplete: false) }
    #expect(abs(list.view.contentOffset.y - paragraph.top) < 1)

    await list.giveRowItsHeight()
    let place = try #require(list.top(of: paragraph))
    #expect(abs(list.view.contentOffset.y - place) < 1)
}

/// The document starts below the top of the screen, so its growth moves no text at the place.
@MainActor
@Test("A reader at the end is there again once the row below the top has its height at a new width")
func readerAtTheEndIsThereAgainOnceTheRowHasItsHeight() async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(longParagraphs(2))
    list.scrollToEnd()
    try #require(list.distanceFromTop(ofRow: 2) > 0)
    list.view.touchDown()
    list.view.isTouched = false
    list.setWidth(240)
    await showFrames(2)
    let end = list.end
    list.resizeDocument()
    try #require(list.end > end + 20)
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

@MainActor
@Test("A reader at the end of a collection view follows it as a document grows")
func readerAtTheEndOfACollectionViewFollowsIt() async throws {
    let list = try await ListWithDocument()
    list.view.contentOffset.y = list.end

    for count in 41...44 {
        let end = list.end
        await list.change { $0.update(text: titled(count), isComplete: false) }
        #expect(list.end > end)
        #expect(abs(list.view.contentOffset.y - list.end) < 1)
    }
}

@MainActor
@Test(
    "A reader inside a document keeps their text if the document changes twice before its row grows"
)
func documentThatChangesTwiceBeforeItsRowGrowsKeepsTheText() async throws {
    let list = try await ListWithDocument()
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
    let list = try await ListWithDocument()
    list.view.contentOffset.y = list.end

    list.growAboveTheDocument()
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
    await list.change { $0.update(text: titled(41), isComplete: false) }
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

@MainActor
@Test("A document in a hidden cell of a collection view does not move the reader")
func documentInAHiddenCellKeepsTheOffset() async throws {
    let list = try await ListWithDocument()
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
    let list = try await ListWithDocument()
    list.view.contentOffset.y = list.end / 2
    await list.setWidth(300)
    let offset = list.view.contentOffset.y

    list.growAboveTheDocument(by: 2_000, movesOffset: false)
    #expect(abs(list.view.contentOffset.y - offset - 2_000) < 1)
}

@MainActor
@Test("A reader at the end stays there at a new width before any document has changed")
func readerAtTheEndStaysAtANewWidthBeforeAnyChange() async throws {
    let list = try await ListWithDocument()
    list.surface.keepsVisibleContentInPlace = false
    list.view.contentOffset.y = list.end
    list.surface.keepsVisibleContentInPlace = true
    list.view.layoutIfNeeded()

    list.view.frame.size.width = 260
    list.surface.frame.size.width = 260
    list.growAboveTheDocument(by: 200, movesOffset: false)
    await list.setWidth(260)
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

@MainActor
@Test("A reader in a document that keeps its width stays there when the collection view gets wider")
func readerInADocumentThatKeepsItsWidthStaysAtANewWidth() async throws {
    let list = try await ListWithDocument()
    list.view.contentOffset.y = list.end / 2
    let offset = list.view.contentOffset.y

    list.view.frame.size.width = 400
    list.growAboveTheDocument(by: 200, movesOffset: false)
    #expect(abs(list.view.contentOffset.y - offset - 200) < 1)
}

@MainActor
@Test(
    "A reader at the end still follows a document after rows around it changed their heights",
    arguments: [
        [0: 16], [1: 16], [3: 16], [0: 16, 3: 16],
        [0: -16], [1: -16], [3: -16], [0: -16, 3: 16],
    ] as [[Int: CGFloat]]
)
func readerAtTheEndFollowsADocumentAfterRowsChanged(growth: [Int: CGFloat]) async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd()

    list.grow(growth)
    await list.stream(titled(12))
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
    #expect(!list.view.isScrollAnimating)

    await list.stream(titled(16))
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

@MainActor
@Test("A reader at the end sees each new line of a document that begins on the screen")
func readerAtTheEndFollowsADocumentThatBeginsOnScreen() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd()

    for count in 9...12 {
        await list.stream(titled(count))
        #expect(abs(list.view.contentOffset.y - list.end) < 1)
    }
}

/// The scroll first stops at the end of the content, because the rows are only estimated.
///
/// UIKit finishes it as they take their heights, and it can go to the new end first.
@MainActor
@Test(
    "A document that the app scrolls to stays at the top as the rows take their exact heights",
    arguments: [0, 40]
)
func documentThatTheAppScrollsToStaysAtTheTop(firstStep: CGFloat) async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd()
    list.grow([3: firstStep], andMoveOffsetBy: firstStep)
    let distance = list.distanceFromTop(ofRow: 2)
    try #require(distance > 0)

    list.grow([3: 1_000], andMoveOffsetBy: distance)
    #expect(abs(list.distanceFromTop(ofRow: 2)) < 1)
    await list.stream(titled(9))
    #expect(abs(list.distanceFromTop(ofRow: 2)) < 1)
}

@MainActor
@Test("A document that the app scrolls to stays at the top if the reader followed the end before")
func documentThatTheAppScrollsToFromTheEndStaysAtTheTop() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd()
    list.grow([3: 20])
    list.view.contentOffset.y = list.end
    let distance = list.distanceFromTop(ofRow: 2)
    try #require(distance > 0)

    list.grow([3: 1_000], andMoveOffsetBy: distance)
    await list.stream(titled(9))
    #expect(abs(list.distanceFromTop(ofRow: 2)) < 1)
}

@MainActor
@Test("A reader follows the end after the app scrolls to the last row and the rows grow")
func readerFollowsTheEndAfterTheAppScrollsToTheLastRow() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd()

    list.grow([3: 20], andMoveOffsetBy: 20)
    try #require(abs(list.view.contentOffset.y - list.end) < 1)
    try #require(list.distanceFromTop(ofRow: 2) > 0)
    await list.stream(titled(9))
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

@MainActor
@Test("A reader follows the end after a row grows below them and the app scrolls to the new end")
func readerFollowsTheEndThatTheAppScrollsToAfterARowGrew() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd()

    await list.layoutDocument { $0.update(text: titled(9), isComplete: false) }
    list.grow([3: 20])
    try #require(list.end - list.view.contentOffset.y > 19)
    list.view.contentOffset.y -= 10
    list.view.contentOffset.y = list.end
    list.resizeDocument()
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

@MainActor
@Test(
    "A reader follows the end as a row above them grows and a row or a footer comes below",
    arguments: [false, true]
)
func readerFollowsTheEndAsARowAboveGrowsAndContentComesBelow(addsRow: Bool) async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd()

    if addsRow {
        list.addRow(height: 52)
        list.grow([1: 44])
    } else {
        list.grow([1: 44], addingBelow: 52)
    }
    try #require(list.distanceFromTop(ofRow: 2) > 0)
    await list.stream(titled(9))
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

/// The row is not on screen, but the rows on screen stay in place as the list moves its offset for it.
@MainActor
@Test("A reader follows the end of an answer as a row far above grows and a footer comes below")
func readerFollowsTheEndAsARowFarAboveGrowsAndAFooterComesBelow() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd()
    await list.stream(titled(16))
    list.grow([0: 44], addingBelow: 52)
    #expect(abs(list.view.contentOffset.y - list.end) < 1)

    await list.stream(titled(24))
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

@MainActor
@Test("A reader who scrolls away from the end of a collection view stays there as rows grow")
func readerWhoLeftTheEndStaysAsRowsGrow() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd()
    list.view.contentOffset.y -= 60
    let offset = list.view.contentOffset.y

    list.grow([0: 16, 3: 16])
    await list.stream(titled(12))
    #expect(abs(list.view.contentOffset.y - offset - 16) < 1)
}

@MainActor
@Test(
    "A reader inside a document keeps their text when its row gets other content below or above it",
    arguments: [false, true],
    [false, true]
)
func readerInsideADocumentKeepsTheirTextWhenItsRowGetsOtherContent(
    isAbove: Bool,
    isCentered: Bool
) async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(titled(40))
    list.scrollToEnd()
    list.view.contentOffset.y -= 300
    list.view.layoutIfNeeded()
    let offset = list.view.contentOffset.y
    list.addContentToTheRow(height: 50, isAbove: isAbove, isCentered: isCentered)

    #expect(abs(list.view.contentOffset.y - offset - (isAbove ? 50 : 0)) < 1)
}

@MainActor
@Test("A reader at the last lines of a document keeps them when its row gets buttons")
func readerAtTheEndOfADocumentKeepsItsLastLinesAboveButtons() async throws {
    let list = try await ListWithRowsAroundADocument(hasDocumentBelow: true)
    await list.stream(titled(40))
    list.grow([3: 600])
    list.scrollToEnd()
    list.scrollToEnd(of: 2, showing: 20)

    list.addContentToTheRow(height: 50, isAbove: false, isCentered: true)
    #expect(abs(list.distanceFromTop(ofRow: 3) - 70) < 1)
}

/// The row above ends behind the bar, and its text covers the lower edge of the bar.
@MainActor
@Test("A reader keeps their text if the row above gets another height before its text does")
func readerKeepsTheirTextBelowARowWithALongerText() async throws {
    let list = try await ListWithRowsAroundADocument(hasDocumentBelow: true)
    await list.stream(titled(40))
    list.scrollToEnd()
    list.grow([3: 600])
    list.separateRows(by: 80)
    list.view.contentInset.top = 100
    list.grow([2: -60])
    list.scrollToEnd(of: 2, showing: 150)
    try #require(list.distanceOfDocumentFromTop + list.heightOfDocument > 100)

    list.grow([2: -19])
    #expect(abs(list.distanceFromTop(ofRow: 3) - 150) < 1)
}

/// The row above ends behind the bar, and its text covers the lower edge of the bar.
@MainActor
@Test("A row without a document stays in place in a turn below a row with a longer text")
func rowStaysInPlaceInATurnBelowARowWithALongerText() async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(titled(40))
    list.scrollToEnd()
    list.grow([3: 600])
    list.view.contentInset.top = 100
    list.grow([2: -60])
    list.scrollToEnd(of: 2, showing: 70)
    try #require(list.distanceOfDocumentFromTop + list.heightOfDocument > 100)

    list.setSize(CGSize(width: 480, height: 320))
    list.grow([2: -100], movingOffsetFor: [])
    #expect(abs(list.distanceFromTop(ofRow: 3) - 70) < 1)
}

@MainActor
@Test("A hidden document in the row does not keep the reader's text from staying in place")
func hiddenDocumentDoesNotHoldThePlace() async throws {
    let list = try await ListWithRowsAroundADocument(hasDocumentBelow: true)
    await list.stream(titled(40))
    list.scrollToEnd()
    list.addContentToTheRow(height: 16, isAbove: true, isCentered: false)
    list.scrollToTop(of: 2)
    list.hideDocumentBelowInRowOfDocument()

    list.addContentToTheRow(height: 40, isAbove: true, isCentered: false)
    #expect(abs(list.distanceOfDocumentFromTop - 16) < 1)
}

@MainActor
@Test("A document stays at the top of the screen while it streams")
func documentAtTheTopStaysThereWhileItStreams() async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(titled(40))
    list.scrollToEnd()
    list.addContentToTheRow(height: 16, isAbove: true, isCentered: false)
    list.scrollToTop(of: 2)
    for count in 41...44 {
        await list.stream(titled(count))
        #expect(abs(list.distanceFromTop(ofRow: 2)) < 1)
    }
}

@MainActor
@Test(
    "A document stays at the top of the screen while another document is in a cell without a row there"
)
func documentAtTheTopStaysThereNextToACellWithoutARow() async throws {
    let list = try await ListWithRowsAroundADocument(hasDocumentBelow: true)
    await list.change { $0.layout.setStyle(styleWithSpaceAboveHeadings) }
    await list.stream(titled(40))
    list.scrollToEnd()
    list.addContentToTheRow(height: 16, isAbove: true, isCentered: false)
    list.scrollToTop(of: 2)
    list.moveDocumentBelowToCellWithoutRow()

    await list.change { $0.layout.setStyle(TextSize.standard.style) }
    list.grow([1: -60], movingOffsetFor: [])
    #expect(abs(list.distanceFromTop(ofRow: 2)) < 1)
}

@MainActor
@Test("A document stays at the top of the screen as it gets shorter and then the row above it does")
func documentAtTheTopStaysThereWhenItAndTheRowAboveGetShorter() async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.change { $0.layout.setStyle(styleWithSpaceAboveHeadings) }
    await list.stream(titled(40))
    list.scrollToEnd()
    list.addContentToTheRow(height: 16, isAbove: true, isCentered: false)
    list.scrollToTop(of: 2)

    await list.change { $0.layout.setStyle(TextSize.standard.style) }
    #expect(abs(list.distanceFromTop(ofRow: 2)) < 1)

    list.grow([1: -60], movingOffsetFor: [])
    #expect(abs(list.distanceFromTop(ofRow: 2)) < 1)
}

@MainActor
@Test("A document stays at the top of the screen as it gets its last text and buttons at once")
func documentAtTheTopStaysThereWhenItGetsTextAndButtons() async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(titled(40))
    list.scrollToEnd()
    list.addContentToTheRow(height: 16, isAbove: true, isCentered: false)
    list.scrollToTop(of: 2)

    await list.layoutDocument { $0.update(text: titled(44), isComplete: true) }
    list.resizeDocumentView()
    list.addContentToTheRow(height: 50, isAbove: false, isCentered: false)
    #expect(abs(list.distanceFromTop(ofRow: 2)) < 1)
}

@MainActor
@Test("A document that got shorter stays at the top of the screen as it ends and gets buttons")
func documentThatGotShorterStaysAtTheTopWhenItGetsButtons() async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.change { $0.layout.setStyle(styleWithSpaceAboveHeadings) }
    await list.stream(titled(40))
    list.scrollToEnd()
    list.addContentToTheRow(height: 16, isAbove: true, isCentered: false)
    list.scrollToTop(of: 2)
    await list.change { $0.layout.setStyle(TextSize.standard.style) }

    await list.layoutDocument { $0.update(text: titled(40), isComplete: true) }
    list.addContentToTheRow(height: 50, isAbove: false, isCentered: true)
    #expect(abs(list.distanceFromTop(ofRow: 2)) < 1)
}

@MainActor
@Test("A reader in the second of two documents in a row keeps their text when both grow above it")
func readerInsideTheSecondOfTwoDocumentsInARowKeepsTheirText() async throws {
    let list = try await ListWithRowsAroundADocument(hasDocumentBelow: true)
    await list.stream(titled(40))
    list.scrollToEnd()
    list.moveDocumentBelowIntoRowOfDocument()
    list.view.contentOffset.y -= 300
    list.view.layoutIfNeeded()
    let offset = list.view.contentOffset.y

    var style = TextSize.standard.style
    style.headingPadding[0].top += 40
    await list.growBothDocumentsOfRow { $0.layout.setStyle(style) }
    #expect(abs(list.view.contentOffset.y - offset - 80) < 1)
}

@MainActor
@Test(
    "A reader in the first of two documents in a row keeps their text while the cell centers both"
)
func readerInsideTheFirstOfTwoCenteredDocumentsKeepsTheirText() async throws {
    let list = try await ListWithRowsAroundADocument(hasDocumentBelow: true)
    await list.stream(titled(40))
    list.scrollToEnd()
    await list.layoutDocumentBelow { $0.update(text: titled(40), isComplete: true) }
    list.moveDocumentBelowIntoRowOfDocument()
    list.scrollToTop(of: 2)
    list.view.contentOffset.y += 300
    list.view.layoutIfNeeded()
    let offset = list.view.contentOffset.y

    for count in 41...43 {
        await list.layoutDocument { $0.update(text: titled(count), isComplete: false) }
        list.resizeSecondDocumentOfRowInCenter()
        #expect(abs(list.view.contentOffset.y - offset) < 1)
    }
}

@MainActor
@Test(
    "A document stays below a bar when UIKit moves the offset for both or one of two changed rows",
    arguments: [[2, 3], [2]] as [Set<Int>]
)
func documentBelowABarStaysThereWhenTwoRowsChange(rowsThatMoveOffset: Set<Int>) async throws {
    let list = try await ListWithRowsAroundADocument(hasDocumentBelow: true)
    var style = TextSize.standard.style
    style.headingPadding[0].top += 40
    await list.change { $0.layout.setStyle(style) }
    await list.stream(titled(40))
    list.grow([3: 600])
    list.view.contentInset.top = 80
    list.scrollToEnd(of: 2, showing: 100)
    list.scrollToEnd(of: 2, showing: 80)
    await list.layoutDocumentBelow { $0.layout.setStyle(style) }
    list.resizeBothDocuments()

    await list.layoutDocument { $0.layout.setStyle(TextSize.standard.style) }
    await list.layoutDocumentBelow { $0.layout.setStyle(TextSize.standard.style) }
    list.resizeBothDocuments(alongWith: [1: -60], movingOffsetFor: rowsThatMoveOffset)
    #expect(abs(list.distanceFromTop(ofRow: 3) - 80) < 1)
}

@MainActor
@Test(
    "A document stays below a bar when it and a document behind the bar grow",
    arguments: GrowthOrder.allCases,
    [false, true]
)
private func documentBelowABarStaysThereWhenADocumentBehindItGrowsToo(
    order: GrowthOrder,
    growsBehindTheBar: Bool
) async throws {
    let list = try await ListWithRowsAroundADocument(hasDocumentBelow: true)
    await list.stream(titled(40))
    list.grow([3: 600])
    list.view.contentInset.top = 80
    list.scrollToEnd(of: 2, showing: 100)
    list.scrollToEnd(of: 2, showing: 80)

    var style = TextSize.standard.style
    style.headingPadding[0].top += 40
    await list.layoutDocument {
        if growsBehindTheBar {
            $0.update(text: titled(41), isComplete: false)
        } else {
            $0.layout.setStyle(style)
        }
    }
    await list.layoutDocumentBelow { $0.layout.setStyle(style) }
    switch order {
    case .bothAtOnce, .bothRowsFirst:
        list.resizeBothDocuments(rowsMoveFirst: order == .bothRowsFirst)
    case .documentBehindTheBarTwice:
        list.resizeDocumentView()
        await list.layoutDocument { $0.update(text: titled(43), isComplete: false) }
        list.resizeBothDocuments()
    case .documentBehindTheBarFirst:
        list.resizeDocument()
        #expect(abs(list.distanceFromTop(ofRow: 3) - 80) < 1)
        list.resizeDocumentBelow()
    case .documentBelowTheBarFirst:
        list.resizeDocumentBelow()
        #expect(abs(list.distanceFromTop(ofRow: 3) - 80) < 1)
        list.resizeDocument()
    }
    #expect(abs(list.distanceFromTop(ofRow: 3) - 80) < 1)
}

@MainActor
@Test(
    "A reader at the last lines of a document keeps them when it and the next document grow",
    arguments: [false, true]
)
func readerAtTheEndOfADocumentKeepsItsLastLines(rowsMoveFirst: Bool) async throws {
    let list = try await ListWithRowsAroundADocument(hasDocumentBelow: true)
    await list.stream(titled(40))
    list.grow([3: 600])
    list.view.contentInset.top = 80
    list.scrollToEnd(of: 2, showing: 120)
    list.scrollToEnd(of: 2, showing: 100)
    let height = list.heightOfDocument

    var style = TextSize.standard.style
    style.headingPadding[0].top += 40
    await list.layoutDocument {
        $0.layout.setStyle(style)
        $0.update(text: titled(41), isComplete: false)
    }
    await list.layoutDocumentBelow { $0.layout.setStyle(style) }
    list.resizeBothDocuments(rowsMoveFirst: rowsMoveFirst)
    let addedText = list.heightOfDocument - height - 40
    #expect(addedText > 0)
    #expect(abs(list.distanceFromTop(ofRow: 3) - 100 - addedText) < 1)
}

@MainActor
@Test(
    "A document stays below a bar after a document behind the bar grew and its row lost other content"
)
func documentBelowABarStaysThereAfterTheRowBehindItGrewAndShrank() async throws {
    let list = try await ListWithRowsAroundADocument(hasDocumentBelow: true)
    await list.stream(titled(40))
    await list.layoutDocumentBelow { $0.layout.setStyle(styleWithSpaceAboveHeadings) }
    list.grow([3: 600])
    list.view.contentInset.top = 80
    list.scrollToEnd(of: 2, showing: 100)
    list.addContentToTheRow(height: 100, isAbove: false, isCentered: false)
    let height = list.heightOfDocument
    await list.stream(titled(42))
    list.addContentToTheRow(
        height: height - list.heightOfDocument,
        isAbove: false,
        isCentered: false
    )
    list.scrollToEnd(of: 2, showing: 100)
    list.scrollToEnd(of: 2, showing: 80)

    await list.layoutDocumentBelow { $0.layout.setStyle(TextSize.standard.style) }
    list.resizeDocumentBelow()
    #expect(abs(list.distanceFromTop(ofRow: 3) - 80) < 1)
}

@MainActor
@Test("A reader inside a document keeps their text when it changes again before its row has grown")
func readerInsideADocumentThatChangesBeforeItsRowGrowsKeepsTheirText() async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(titled(40))
    list.scrollToEnd()
    list.view.contentOffset.y -= 300
    list.view.layoutIfNeeded()
    let offset = list.view.contentOffset.y

    let height = list.heightOfDocument
    await list.layoutDocument { $0.update(text: titled(44), isComplete: false) }
    list.resizeDocumentView()
    var style = TextSize.standard.style
    style.headingPadding[0].top += 40
    await list.layoutDocument { $0.layout.setStyle(style) }
    list.grow([2: list.heightOfDocument - height])
    list.resizeDocument()
    #expect(abs(list.view.contentOffset.y - offset - 40) < 1)
}

@MainActor
@Test("A reader stays in place when the document they read goes to a cell without a row")
func readerStaysWhenTheirDocumentGoesToACellWithoutARow() async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.change { $0.layout.setStyle(styleWithSpaceAboveHeadings) }
    await list.stream(titled(40))
    list.scrollToEnd()
    list.view.contentOffset.y -= 300
    list.view.layoutIfNeeded()
    await list.change { $0.layout.setStyle(TextSize.standard.style) }
    let offset = list.view.contentOffset.y

    list.moveDocumentToCellWithoutRow()
    list.moveDocumentView(by: 30)
    #expect(list.view.contentOffset.y == offset)
}

@MainActor
@Test("A scroll by the app stays when a document grows by the same distance before the next layout")
func scrollByTheAppStaysWhenADocumentGrowsByItsDistance() async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(titled(40))
    list.scrollToEnd()
    list.view.contentOffset.y -= 300
    list.view.layoutIfNeeded()
    let end = list.end
    await list.stream(titled(41))
    let growth = list.end - end

    await list.layoutDocument { $0.update(text: titled(42), isComplete: false) }
    let offset = list.view.contentOffset.y + growth
    list.view.contentOffset.y = offset
    list.resizeDocument()
    #expect(abs(list.view.contentOffset.y - offset) < 1)
}

/// After the animation of a turn, the views ask for heights that they kept until then.
@MainActor
@Test("A reader keeps their text when its cell and the next one grow before the list moves")
func readerKeepsTheirTextWhenCellsGrowBeforeTheList() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToTop(of: 2)
    await list.stream(titled(40))
    list.scrollToEnd(of: 2, showing: 450)
    try #require(list.view.contentOffset.y < list.end && list.distanceFromTop(ofRow: 3) < 480)
    let distance = list.distanceOfDocumentFromTop

    var style = TextSize.standard.style
    style.headingPadding[0].top += 40
    await list.layoutDocument { $0.layout.setStyle(style) }
    list.takeLateHeights(growthBelow: 30)
    #expect(abs(list.distanceOfDocumentFromTop - distance + 40) < 1)
}

/// UIKit scrolls back to the reader's row in steps after `reloadData`.
///
/// One of them can be as long as the rows below grow in the same moment (iOS 26.5 simulator, 2026-12-31).
@MainActor
@Test("A scroll away from a document stays when a row below grows by the same distance")
func scrollAwayFromADocumentStaysWhenARowBelowGrowsByItsDistance() async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(titled(40))
    list.scrollToTop(of: 3)
    list.view.contentOffset.y -= 600
    await list.stream(titled(41))
    let offset = list.view.contentOffset.y

    list.grow([3: 1_000], andMoveOffsetBy: 1_000)
    #expect(abs(list.view.contentOffset.y - offset - 1_000) < 1)
}

/// UIKit scrolls back to the reader's row later, once the rows on the way have their heights.
@MainActor
@Test("A reload with a new row does not take a list to its end as its rows grow")
func reloadWithANewRowDoesNotTakeAListToItsEnd() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd()

    await list.reloadData(addingRowWithHeight: 300)
    list.returnToPlace()
    #expect(list.view.contentOffset.y < list.end - 1)
}

@MainActor
@Test(
    "A reader inside a document stays there when another view shows the start of the same document",
    arguments: [false, true]
)
func readerInsideADocumentThatAnotherViewShowsStays(rowAboveGrows: Bool) async throws {
    let list = try await ListWithDocument()
    await list.change { $0.layout.setStyle(styleWithSpaceAboveHeadings) }
    list.view.contentOffset.y = list.end / 2
    await list.change { $0.layout.setStyle(TextSize.standard.style) }
    let offset = list.view.contentOffset.y

    list.showDocumentInAnotherView()
    if rowAboveGrows {
        list.growAboveTheDocument()
        #expect(abs(list.view.contentOffset.y - offset - 50) < 1)
        return
    }
    for count in 42...44 {
        await list.change { $0.update(text: titled(count), isComplete: false) }
        #expect(abs(list.view.contentOffset.y - offset) < 1)
    }
}

@MainActor
@Test(
    "The row above a document that grows stays off the screen while the cell centers the document",
    arguments: [false, true]
)
func rowAboveAGrowingDocumentStaysOffTheScreen(getsShorterFirst: Bool) async throws {
    let list = try await ListWithRowsAroundADocument()
    if getsShorterFirst {
        await list.change { $0.layout.setStyle(styleWithSpaceAboveHeadings) }
    }
    await list.stream(titled(40))
    list.scrollToEnd()
    list.scrollToTop(of: 2)
    list.view.contentOffset.y += 12
    list.view.layoutIfNeeded()
    if getsShorterFirst {
        await list.change { $0.layout.setStyle(TextSize.standard.style) }
    } else {
        await list.stream(titled(44))
    }

    await list.layoutDocument { $0.update(text: titled(48), isComplete: false) }
    list.resizeDocumentViewInCenter()
    #expect(abs(list.distanceFromTop(ofRow: 2) + 12) < 1)
    list.resizeDocumentRow()
    #expect(abs(list.distanceFromTop(ofRow: 2) + 12) < 1)
}

@MainActor
@Test(
    "A reader at the buttons of a document keeps them and the next document when the first one grows"
)
func readerBetweenTwoDocumentsKeepsTheirPlace() async throws {
    let list = try await ListWithRowsAroundADocument(hasDocumentBelow: true)
    await list.stream(titled(40))
    list.grow([3: 600])
    list.scrollToEnd()
    list.scrollToEnd(of: 2, showing: 100)
    list.addContentToTheRow(height: 50, isAbove: false, isCentered: false)
    list.scrollToEnd(of: 2, showing: 30)

    await list.stream(titled(41))
    #expect(abs(list.distanceFromTop(ofRow: 3) - 30) < 1)
}

@MainActor
@Test(
    "A reader inside a document that starts over stays at their offset when the row above it grows"
)
func readerInsideADocumentThatStartsOverKeepsTheirOffset() async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.change { $0.layout.setStyle(styleWithSpaceAboveHeadings) }
    await list.stream(titled(40))
    list.scrollToEnd()
    list.view.contentOffset.y -= 500
    list.view.layoutIfNeeded()
    await list.change { $0.layout.setStyle(TextSize.standard.style) }

    await list.stream("Another answer.\n\n" + titled(40))
    let offset = list.view.contentOffset.y
    list.grow([1: 60], movingOffsetFor: [])
    #expect(list.view.contentOffset.y == offset)
}

/// UIKit prepares the cells of new rows before the collection view has these rows.
@MainActor
@Test("A list stays at its top if a document changes before it has a row and the rows then grow")
func documentThatChangesBeforeItHasARowLeavesTheListAtItsTop() async throws {
    let list = try await ListWithEstimatedRows()
    list.view.preparesCell = true
    list.showDocumentInFirstRow()
    await list.updateDocument(titled(9))
    list.setHeights([1_000, 100])
    await list.updateDocument(titled(10))
    list.setHeights([1_000, 200])
    #expect(list.view.contentOffset.y == 0)
}

/// UIKit centers a cell without a row at the estimated place of the row, so a long one reaches above
/// the top of the list.
@MainActor
@Test("A list stays at its top if a document first shows in a cell that reaches above the list")
func documentInACellThatReachesAboveTheListLeavesItAtItsTop() async throws {
    let words = String(repeating: "Thermoregulation characteristics ", count: 12)
    let text = Array(repeating: words, count: 6).joined(separator: "\n\n")
    let list = try await ListWithEstimatedRows(text, hasTimeForLayout: false)
    list.setHeights([100, 1_600])
    list.view.preparesCell = true
    list.showDocumentInFirstRow(topOfCell: -900)
    list.view.preparesCell = false
    list.showDocumentInFirstRow(topInCell: 1)
    let growth = await list.layOutDocument()
    try #require(growth > 0)
    #expect(list.view.contentOffset.y == 0)
}

/// UIKit finishes the scroll once the rows have their exact heights, and then sets the size of the
/// content again.
@MainActor
@Test("A list stays at its end if the app scrolls there before any document in it has changed")
func listThatTheAppScrollsToItsEndBeforeAnyChangeStaysThere() async throws {
    let list = try await ListWithEstimatedRows()
    list.showDocumentInFirstRow()
    list.setHeights([400, 1_000])
    list.view.contentOffset.y = 920
    list.setHeights([400, 1_000])
    #expect(list.view.contentOffset.y == 920)
}

@MainActor
@Test("A document in a cell that a collection view has no row for yet does not move the reader")
func documentInACellWithoutARowKeepsTheOffset() async throws {
    let list = try await ListWithDocument()
    list.view.contentOffset.y = list.end / 2
    let offset = list.view.contentOffset.y

    list.moveDocumentToCellWithoutRow()
    var style = TextSize.standard.style
    style.headingPadding[0].top += 40
    await list.changeView { $0.layout.setStyle(style) }
    list.view.layoutIfNeeded()
    #expect(list.view.contentOffset.y == offset)
}

@MainActor
@Test(
    "A reader keeps the text below a bar when a document that ends behind the bar gets buttons",
    arguments: [false, true]
)
func readerBelowABarKeepsTheirTextWhenADocumentBehindItGetsButtons(growsBefore: Bool) async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(titled(40))
    list.grow([3: 600])
    list.view.contentInset.top = 80
    list.scrollToEnd(of: 2, showing: 100)
    list.scrollToEnd(of: 2, showing: 30)
    if growsBefore {
        var style = TextSize.standard.style
        style.headingPadding[0].top += 40
        await list.change { $0.layout.setStyle(style) }
    }
    let offset = list.view.contentOffset.y
    list.addContentToTheRow(height: 50, isAbove: false, isCentered: true)

    #expect(abs(list.view.contentOffset.y - offset - 50) < 1)
}

@MainActor
@Test(
    "A reader at the end of a chat that opens there stays there when a document's row gets buttons"
)
func readerAtTheEndOfAChatThatOpensThereSeesButtonsBelowADocument() async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(titled(40))
    list.view.contentOffset.y = list.end
    list.view.layoutIfNeeded()
    list.grow([1: 16])
    list.addContentToTheRow(height: 50, isAbove: false, isCentered: true)

    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

@MainActor
@Test(
    "A scroll by the app from inside a document to the end follows it as a row above gets shorter",
    arguments: [false, true]
)
func scrollFromInsideADocumentToTheEndFollowsIt(isFirstScroll: Bool) async throws {
    let list = try await ListWithRowsAroundADocument()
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
@Test("A reader keeps their text when a document grows above its last lines on the screen")
func readerBelowTheLastLinesOfADocumentKeepsTheirText() async throws {
    let list = try await ListWithRowsAroundADocument()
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
@Test("A reader keeps their text when a document shrinks above its last lines on the screen")
func readerBelowTheLastLinesOfAShrinkingDocumentKeepsTheirText() async throws {
    let list = try await ListWithRowsAroundADocument()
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
    "A document that grows leaves an animated scroll away from the end of a collection view alone",
    arguments: [false, true]
)
func documentLeavesAnAnimatedScrollFromTheEndAlone(rowMovesFirst: Bool) async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(titled(40))
    list.scrollToEnd()
    await list.layoutDocument { $0.update(text: titled(41), isComplete: false) }

    list.view.setContentOffset(.zero, animated: true)
    try #require(list.view.isScrollAnimating)
    list.resizeDocument(rowMovesFirst: rowMovesFirst)
    #expect(list.view.isScrollAnimating)
}

@MainActor
@Test(
    "A reader follows the end of a list that puts its offset back before a row takes its height",
    arguments: [false, true]
)
func readerFollowsAListThatPutsItsOffsetBack(rowMovesFirst: Bool) async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(titled(40))
    list.scrollToEnd()
    list.putsOffsetBack = true
    for paragraphs in 41...43 {
        let undoneMoves = list.undoneMoves
        await list.change(
            { $0.update(text: titled(paragraphs), isComplete: false) },
            rowMovesFirst: rowMovesFirst
        )
        try #require(list.undoneMoves == undoneMoves + 1)
        #expect(abs(list.view.contentOffset.y - list.end) < 1)
    }
}

/// No Markdown view knows the growth of the row above, and no document has changed.
@MainActor
@Test("A reader stays at the end of a list that puts its offset back for a row at a new width")
func readerStaysAtTheEndOfAListThatPutsItsOffsetBackAtANewWidth() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd()
    list.setWidth(300)
    list.putsOffsetBack = true
    list.grow([1: 150, 2: 30])
    try #require(list.undoneMoves == 1)

    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

@MainActor
@Test("A reader follows the end of a list that puts its offset back at the same height again")
func readerFollowsAListThatPutsItsOffsetBackAgain() async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(titled(40))
    list.scrollToEnd()
    list.putsOffsetBack = true
    for undoneMoves in 1...2 {
        await list.stream(titled(41))
        try #require(list.undoneMoves == undoneMoves)
        #expect(abs(list.view.contentOffset.y - list.end) < 1)
        await list.stream(titled(40))
    }
}

/// UIKit can report the height of the content again in between, as a change that changes nothing.
@MainActor
@Test(
    "A reader stays at the end when a list undoes a scroll by a height that its content loses",
    arguments: [false, true]
)
func readerStaysAtTheEndOfAListThatUndoesAScroll(reportsHeightAgain: Bool) async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd()
    let offset = list.view.contentOffset.y
    await list.stream(titled(9))
    let growth = list.view.contentOffset.y - offset
    try #require(growth > 0)

    list.view.contentOffset.y = offset
    if reportsHeightAgain {
        list.reportHeightAgain()
    }
    list.grow([3: -growth])
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
    await list.stream(titled(10))
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

/// UIKit does so inside `reconfigureItems`, before the list lays out its rows again.
///
/// An app scrolls back after that layout pass, and a reader does so with a finger on the list.
@MainActor
@Test(
    "A reader follows a growing text if the list takes a scroll back, but not if the app or the reader does",
    arguments: [(false, false, CGFloat(50)), (true, false, 0), (false, true, 0)]
)
func readerFollowsAListThatTakesItsScrollBack(
    laysOutRows: Bool,
    isTouched: Bool,
    distance: CGFloat
) async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd()
    await list.stream(titled(9))
    await showFrames(1)
    let offset = list.view.contentOffset.y
    list.view.contentInset.bottom += 50
    list.returnToPlace(laysOutRows: laysOutRows)
    try #require(list.view.contentOffset.y == offset + 50)
    if isTouched {
        list.view.touchDown()
    }
    list.view.contentOffset.y = offset
    if isTouched {
        list.view.touchUp()
    }
    await showFrames(2)
    await list.stream(titled(9) + " a")

    #expect(list.view.contentOffset.y == offset + distance)
}

/// The scroll of the app and the move of UIKit for the rows are then two moves, although the content kept its
/// height in between.
@MainActor
@Test(
    "A text stays in place when rows above grow after the app has scrolled up from the end",
    arguments: [[0: 300], [1: 150, 2: 30]]
)
func textStaysInPlaceWhenRowsGrowAfterAScrollOfTheApp(growth: [Int: CGFloat]) async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(titled(40))
    list.scrollToEnd()
    list.view.contentOffset.y -= 300
    list.reportHeightAgain()
    let text = try #require(list.firstTextOnScreen)
    let distance = try #require(list.distanceFromTop(ofText: text))
    list.grow(growth)
    await list.stream(titled(41))

    #expect(abs(try #require(list.distanceFromTop(ofText: text)) - distance) < 1)
}

@MainActor
@Test(
    "An app can scroll back at once by the height that a document gained",
    arguments: [8, 40],
    [false, true]
)
func appScrollsBackByTheGrowthOfADocument(paragraphs: Int, rowMovesFirst: Bool) async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(titled(paragraphs))
    list.scrollToEnd()
    let offset = list.view.contentOffset.y
    await list.layoutDocument { $0.update(text: titled(paragraphs + 1), isComplete: false) }
    list.resizeDocument(rowMovesFirst: rowMovesFirst)
    try #require(list.view.contentOffset.y > offset)

    list.view.contentOffset.y = offset
    list.view.layoutIfNeeded()
    #expect(abs(list.view.contentOffset.y - offset) < 1)
    await list.stream(titled(paragraphs + 2))
    #expect(abs(list.view.contentOffset.y - offset) < 1)
}

@MainActor
@Test("An app can scroll back later to where a list was before it followed the end")
func appScrollsBackAfterAListFollowedTheEnd() async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(titled(40))
    list.scrollToEnd()
    let offset = list.view.contentOffset.y
    await list.stream(titled(41))
    try #require(list.view.contentOffset.y > offset)

    await list.layoutDocument { $0.update(text: titled(42), isComplete: false) }
    list.view.contentOffset.y = offset
    list.resizeDocument()
    #expect(abs(list.view.contentOffset.y - offset) < 1)
}

@MainActor
@Test("A reader at the end follows rows that change height again while a list takes a new width")
func readerAtTheEndFollowsRowsAtANewWidth() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd()
    list.setWidth(300)
    list.grow([3: 100])
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
    list.grow([3: -60])
    #expect(abs(list.view.contentOffset.y - list.end) < 1)

    await list.change { _ in }
    let offset = list.view.contentOffset.y
    list.grow([3: 100])
    #expect(list.view.contentOffset.y == offset)
}

/// UIKit does not always move the offset for a row above that takes its exact height.
///
/// The views would do it then for any other reader.
@MainActor
@Test(
    "Only the app moves a list to its end if it glides there while a document above takes its height",
    arguments: [true, false]
)
func appGlidesToTheEndWhileADocumentAboveGrows(listMovesForTheRow: Bool) async throws {
    let list = try await ListWithRowsAroundADocument(leavesEndToHost: true)
    await list.stream(titled(40))
    list.scrollToEnd()
    let start = list.view.contentOffset.y
    list.grow([3: 300])
    try #require(list.view.contentOffset.y == start && list.end > start + 299)

    for step in 0..<12 {
        list.view.contentOffset.y += (list.end - list.view.contentOffset.y) / 4
        list.resizeDocument()
        let offset = list.view.contentOffset.y
        var growth: CGFloat = 0
        if step == 4 {
            let height = list.heightOfDocument
            var style = TextSize.standard.style
            style.headingPadding[0].top += 40
            await list.layoutDocument { $0.layout.setStyle(style) }
            list.resizeDocumentView()
            growth = list.heightOfDocument - height
            try #require(growth > 1)
            list.grow([2: growth], movingOffsetFor: listMovesForTheRow ? [2] : [])
        }
        list.resizeDocument()
        await mainRunLoopSleeps(times: 1)
        let distance = list.view.contentOffset.y - offset
        #expect(abs(distance - (listMovesForTheRow ? growth : 0)) < 1)
    }
    #expect(list.end - list.view.contentOffset.y < 20)
}

/// The view of the document first scrolls only to the end of the content, which does not have the new height
/// of the row yet.
@MainActor
@Test("A line near the end stays in place at a new width if the layout never moves the offset")
func lineNearTheEndStaysIfTheLayoutLeavesTheOffset() async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(longParagraphs(6))
    list.scrollToEnd(of: 2, showing: 420)
    try #require(list.end - list.view.contentOffset.y > 20)
    let text = try #require(list.firstTextOnScreen)
    let distance = try #require(list.distanceFromTop(ofText: text))

    list.setWidth(200)
    await list.layoutDocument { _ in }
    list.resizeDocumentView()
    list.grow([2: list.growthOfDocumentBeforeItsRow], andMoveOffsetBy: 0)
    #expect(abs(try #require(list.distanceFromTop(ofText: text)) - distance) < 1)
}

/// The list moves for the first row before the view takes the new width, and the view then scrolls back.
///
/// The second row grows by other content too, so the document does not tell the distance.
@MainActor
@Test("A line stays in place in a turn if a list moves once for each of two rows above it")
func lineStaysIfAListMovesOnceForEachRowInATurn() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.view.contentInset.top = 80
    await list.stream(longParagraphs(6))
    list.scrollToEnd(of: 1, showing: 40)
    let text = try #require(list.firstTextOnScreen)
    let distance = try #require(list.distanceFromTop(ofText: text))

    list.layoutSynchronously()
    list.setWidth(240, afterRowAboveGrowsBy: 300)
    list.resizeDocumentView()
    try #require(abs(try #require(list.distanceFromTop(ofText: text)) - distance) < 1)
    let growth = list.growthOfDocumentBeforeItsRow + 44
    list.grow([2: growth], andMoveOffsetBy: growth)
    #expect(abs(try #require(list.distanceFromTop(ofText: text)) - distance) < 1)
}

/// UIKit can measure the rows on screen in any order, and the list moves for each of them before the cells take
/// their new frames.
///
/// The view takes the new width before or after the move for the row of its document.
@MainActor
@Test(
    "A line stays in place in a turn if a list measures a row after the one below it",
    arguments: [1, 2]
)
func lineStaysIfAListMeasuresARowAfterTheOneBelowIt(rowsBeforeView: Int) async throws {
    let list = try await ListWithRowsAroundADocument()
    try await list.showTwoRowsAboveTheText()
    let text = try #require(list.firstTextOnScreen)
    let distance = try #require(list.distanceFromTop(ofText: text))

    list.measure([(0, 300), (2, 200), (1, 44)], atWidth: 240, rowsBeforeView: rowsBeforeView)
    list.layoutCells()
    #expect(abs(try #require(list.distanceFromTop(ofText: text)) - distance) < 1)
}

/// With an open keyboard, a list in landscape shows only a few lines.
///
/// The row of the line can then leave the screen as it gets shorter, and the document above it takes the new
/// width first. The app can add a row below the line in the same update.
@MainActor
@Test(
    "A line stays in place if rows come above it just before its row leaves the screen in a turn",
    arguments: [[], [150]] as [[CGFloat]]
)
func lineStaysIfRowsComeAboveItBeforeItsRowLeavesTheScreen(rowsBelow: [CGFloat]) async throws {
    let heightAtNextWidth = await heightOfLongParagraphs(6, atWidth: 480)
    let list = try await ListWithRowsAroundADocument()
    await list.showTheStartOfTheTextInAShortList()
    let text = try #require(list.firstTextOnScreen)
    let distance = try #require(list.distanceFromTop(ofText: text))

    list.startTurn(toWidth: 300)
    list.resizeDocument()
    list.addRows(above: [500, 700], below: rowsBelow, movingOffsetBy: 1_200)
    try #require(abs(try #require(list.distanceFromTop(ofText: text)) - distance) < 1)
    let growth = heightAtNextWidth - list.heightOfDocument
    try #require(growth < -list.view.bounds.height)
    list.view.frame.size.width = 480
    list.grow([list.rowOfDocument: growth], andMoveOffsetBy: growth)
    list.setWidth(480)
    list.resizeDocument()
    #expect(abs(try #require(list.distanceFromTop(ofText: text)) - distance) < 1)
}

@MainActor
@Test("A scroll by the app counts in a turn if it is as long as new rows above and below the line")
func scrollByTheHeightOfAllNewRowsCountsInATurn() async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.showTheStartOfTheTextInAShortList()
    let text = try #require(list.firstTextOnScreen)
    let distance = try #require(list.distanceFromTop(ofText: text))

    list.startTurn(toWidth: 300)
    list.resizeDocument()
    list.addRows(above: [500, 700], below: [150], movingOffsetBy: 1_350)
    let offset = list.view.contentOffset.y
    list.setWidth(299)
    #expect(list.view.contentOffset.y == offset)
    #expect(abs(try #require(list.distanceFromTop(ofText: text)) - distance + 150) < 1)
}

@MainActor
@Test("A scroll by the app counts in a turn if it is as long as an earlier move for a row")
func scrollAsLongAsAnEarlierMoveForARowCountsInATurn() async throws {
    let list = try await ListWithRowsAroundADocument()
    try await list.showTwoRowsAboveTheText()

    list.measure([(0, 300), (2, 200), (1, 44)], atWidth: 240, rowsBeforeView: 1)
    let offset = list.view.contentOffset.y
    list.view.contentOffset.y += 44
    list.layoutCells()
    #expect(abs(list.view.contentOffset.y - offset - 44) < 1)
}

/// The list has the new heights of both rows by then.
@MainActor
@Test("A scroll by the app counts in a turn if it is as long as the second of two rows above grows")
func scrollByTheGrowthOfTheSecondRowCountsInATurn() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.view.contentInset.top = 80
    await list.stream(longParagraphs(6))
    list.scrollToEnd(of: 1, showing: 40)
    list.setWidth(240)
    await list.layoutDocument { _ in }
    list.resizeDocumentView()
    let growth = list.growthOfDocumentBeforeItsRow + 44
    let offset = list.view.contentOffset.y
    list.grow([1: 300, 2: growth], andMoveOffsetBy: growth)
    #expect(abs(list.view.contentOffset.y - offset - growth) < 1)
}

@MainActor
@Test("A scroll by the app counts in a turn if it comes before a row above grows by as much")
func scrollInATurnCountsBeforeARowGrowsByAsMuch() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.view.contentInset.top = 80
    await list.stream(longParagraphs(6))
    list.scrollToEnd(of: 1, showing: 60)
    list.setWidth(240)
    await list.layoutDocument { _ in }
    list.resizeDocumentView()
    let growth = list.growthOfDocumentBeforeItsRow
    let offset = list.view.contentOffset.y + growth
    list.view.contentOffset.y = offset
    #expect(list.view.contentOffset.y == offset)
    let text = try #require(list.firstTextOnScreen)
    let distance = try #require(list.distanceFromTop(ofText: text))

    list.grow([1: 300, 2: growth])
    #expect(abs(try #require(list.distanceFromTop(ofText: text)) - distance) < 1)
}

/// A turn of the phone with the keyboard open gives a collection view two new widths.
@MainActor
@Test("A line below a bar stays there if a streamed document gets text between two new widths")
func lineBelowABarStaysIfTheDocumentGetsTextBetweenTwoWidths() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.view.contentInset.top = 80
    await list.stream(longParagraphs(20))
    list.scrollToEnd(of: 2, showing: 1_200)
    let text = try #require(list.firstTextOnScreen)
    let distance = try #require(list.distanceFromTop(ofText: text))

    list.setWidth(280)
    await list.change { _ in }
    list.updateDocument(longParagraphs(21))
    list.setWidth(240)
    await list.change { _ in }
    #expect(abs(try #require(list.distanceFromTop(ofText: text)) - distance) < 1)
}

/// The margins of a list can change until the turn ends.
///
/// New text makes the place an offset in between.
@MainActor
@Test(
    "A line below a bar stays there if its document gets text in a turn and then another width",
    arguments: [1_160, 1_140, 1_120] as [CGFloat]
)
func lineBelowABarStaysIfItsDocumentGetsTextAndThenAnotherWidth(showing: CGFloat) async throws {
    let list = try await ListWithRowsAroundADocument()
    list.view.contentInset.top = 80
    await list.stream(longParagraphs(20))
    list.scrollToEnd(of: 2, showing: showing)
    let text = try #require(list.firstTextOnScreen)
    let distance = try #require(list.distanceFromTop(ofText: text))

    list.setWidth(640)
    await list.change { _ in }
    for count in 21...22 {
        await list.layoutDocument { $0.update(text: longParagraphs(count), isComplete: false) }
        list.resizeDocumentView()
        list.grow([2: list.growthOfDocumentBeforeItsRow])
        list.layoutCells()
    }
    for width in [560, 480] as [CGFloat] {
        list.setDocumentWidth(width)
        await list.change { _ in }
    }
    #expect(abs(try #require(list.distanceFromTop(ofText: text)) - distance) < 1)
}

/// The margins of a list can change with its width, and its rows then get a width in between first.
@MainActor
@Test("A line stays in place if its document gets text after its cell centered it at another width")
func lineStaysAfterItsCellCenteredTheDocumentAtAnotherWidth() async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(longParagraphs(20))
    list.scrollToEnd(of: 2, showing: 1_200)
    let text = try #require(list.firstTextOnScreen)
    let distance = try #require(list.distanceFromTop(ofText: text))

    list.layoutSynchronously()
    let heightInBetween = await heightOfLongParagraphs(20, atWidth: 400)
    let height = await heightOfLongParagraphs(20, atWidth: 440)
    list.centerDocument(atWidth: 400, height: heightInBetween, rowHeight: height)
    list.takeWidth(440, rowHeight: height)
    list.centerDocument(atWidth: 440, height: height, rowHeight: height)
    list.layoutCells()
    await mainRunLoopSleeps(times: 1)
    await list.layoutDocument { $0.update(text: longParagraphs(21), isComplete: false) }
    list.resizeDocumentViewInCenter()
    let heightAfter = await heightOfLongParagraphs(21, atWidth: 440)
    list.grow([2: heightAfter - height])
    list.centerDocument(atWidth: 440, height: heightAfter, rowHeight: heightAfter)
    list.layoutCells()
    #expect(abs(try #require(list.distanceFromTop(ofText: text)) - distance) < 1)
}

/// The document above gets taller at the smaller width, as in a turn to portrait, and shorter at the larger one.
@MainActor
@Test(
    "A line stays in place if its document gets text right after the one above took a new width",
    arguments: [240, 360] as [CGFloat]
)
func lineStaysIfItsDocumentGetsTextAsTheListTakesANewWidth(width: CGFloat) async throws {
    let list = try await ListWithRowsAroundADocument()
    list.view.contentInset.top = 80
    await list.stream(longParagraphs(20))
    await list.addDocumentAbove(longParagraphs(6))
    list.scrollToEnd(of: 2, showing: 60)
    let text = try #require(list.firstTextOnScreen)
    let distance = try #require(list.distanceFromTop(ofText: text))

    list.layoutSynchronously()
    list.takeWidth(width) {
        list.updateDocument(longParagraphs(21))
    }
    list.layoutCells()
    await list.change { _ in }
    #expect(abs(try #require(list.distanceFromTop(ofText: text)) - distance) < 1)
}

/// Some layouts set the size of the content in every pass, also if it is the same.
@MainActor
@Test("An app can glide to the end in steps of less than a point")
func appGlidesToTheEndInSmallSteps() async throws {
    let list = try await ListWithRowsAroundADocument(leavesEndToHost: true)
    await list.stream(titled(40))
    list.scrollToEnd()
    list.view.contentOffset.y -= 10
    let start = list.view.contentOffset.y

    for step in 1...15 {
        let offset = start + CGFloat(step) * 2 / 3
        list.view.contentOffset.y = offset
        list.view.contentSize = list.view.contentSize
        await mainRunLoopSleeps(times: 1)
        #expect(abs(list.view.contentOffset.y - offset) < 0.5)
    }
    #expect(abs(list.view.contentOffset.y - list.end) < 0.5)
}

/// UIKit moves the offset by the growth of a row that begins above the screen, so an app that glides
/// to the end undoes that first, at once or in the next frame.
@MainActor
@Test(
    "Only the app moves a list to its end if it undoes the list's own move for a long document",
    arguments: [false, true]
)
func appThatUndoesTheMoveForALongDocumentGlidesToTheEnd(undoesLater: Bool) async throws {
    let list = try await ListWithRowsAroundADocument(leavesEndToHost: true)
    await list.stream(titled(40))
    list.scrollToEnd()
    var offset = list.view.contentOffset.y
    for count in [42, 44, 46] {
        await list.stream(titled(count))
        try #require(list.view.contentOffset.y > offset + 1)
        if undoesLater {
            await mainRunLoopSleeps(times: 2)
        }
        list.view.contentOffset.y = offset
        list.grow([0: 60], movingOffsetFor: [])
        #expect(abs(list.view.contentOffset.y - offset) < 1)
        offset += (list.end - offset) / 4
        list.view.contentOffset.y = offset
    }
}

@MainActor
@Test("A list keeps the text of a reader who left the end, although the app follows the end itself")
func readerWhoLeftTheEndKeepsTheirTextIfTheAppFollowsTheEnd() async throws {
    let list = try await ListWithRowsAroundADocument(leavesEndToHost: true)
    await list.stream(titled(40))
    list.scrollToEnd()
    await list.stream(titled(44))
    list.view.contentOffset.y -= 200
    let distance = list.distanceFromTop(ofRow: 2)
    try #require(distance < 0)
    for count in [48, 52] {
        await list.stream(titled(count))
        #expect(abs(list.distanceFromTop(ofRow: 2) - distance) < 1)
    }
}

@MainActor
@Test("Only the app moves a list to its end after a row above got shorter on the way there")
func appGlidesOnAfterARowAboveGotShorter() async throws {
    let list = try await ListWithRowsAroundADocument(leavesEndToHost: true)
    await list.stream(titled(40))
    list.scrollToEnd()
    list.grow([3: 300])
    list.grow([0: -80])
    list.view.contentOffset.y += 20
    let offset = list.view.contentOffset.y
    var style = TextSize.standard.style
    style.headingPadding[0].top += 40
    await list.layoutDocument { $0.layout.setStyle(style) }
    list.resizeDocumentView()
    #expect(abs(list.view.contentOffset.y - offset) < 1)
}

/// The reader stays below the last end, so only their finger tells that they leave the way to the new one.
@MainActor
@Test("A list keeps the text of a reader who scrolls up slowly while the app glides to the end")
func readerWhoScrollsUpDuringAGlideKeepsTheirText() async throws {
    let list = try await ListWithRowsAroundADocument(leavesEndToHost: true)
    await list.stream(titled(40))
    list.scrollToEnd()
    list.grow([3: 300])
    list.view.contentOffset.y += 100
    list.view.touchDown()
    for _ in 0..<40 {
        list.view.contentOffset.y -= 0.5
    }
    list.view.isTouched = false
    let offset = list.view.contentOffset.y
    var style = TextSize.standard.style
    style.headingPadding[0].top += 40
    await list.layoutDocument { $0.layout.setStyle(style) }
    list.resizeDocumentView()
    #expect(list.view.contentOffset.y > offset + 10)
}

@MainActor
@Test("Only the app moves a list to its end if it undoes the list's move for buttons in a row")
func appThatUndoesTheMoveForButtonsGlidesToTheEnd() async throws {
    let list = try await ListWithRowsAroundADocument(leavesEndToHost: true)
    await list.stream(titled(40))
    list.scrollToEnd()
    list.grow([3: 100])
    let offset = list.view.contentOffset.y
    list.addContentToTheRow(height: 40, isAbove: false, isCentered: true)
    await mainRunLoopSleeps(times: 2)
    list.view.contentOffset.y = offset
    var style = TextSize.standard.style
    style.headingPadding[0].top += 40
    await list.layoutDocument { $0.layout.setStyle(style) }
    list.resizeDocumentView()
    #expect(abs(list.view.contentOffset.y - offset) < 1)
}

/// The row can fill the screen while it takes its new height.
///
/// The list then has no document until the row gets shorter or the reader scrolls.
@MainActor
@Test(
    "A long row stays at its part if the last document leaves the list during a turn",
    arguments: [false, true]
)
func longRowStaysAtItsPartAfterTheLastDocumentLeft(comesBack: Bool) async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd(of: 1, showing: 200)
    list.startTurn(toWidth: 480)
    list.removeDocument()
    list.grow([1: 200], andMoveOffsetBy: 0)
    if comesBack {
        list.addDocument()
    }
    list.grow([0: 40, 1: 100], andMoveOffsetBy: 40)
    #expect(abs(list.distanceFromTop(ofRow: 1) + 350) < 1)
    await list.endTurn()
    #expect(abs(list.distanceFromTop(ofRow: 1) + 350) < 1)
}

/// The app adds a message, a keyboard goes away or the phone turns back before a document is on screen
/// again.
@MainActor
@Test("A long row stays at its part if more changes in a turn of a list without a document")
func longRowStaysAtItsPartIfMoreChangesWithoutADocument() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.movesOffsetWithHeight()
    list.scrollToEnd(of: 1, showing: 200)
    list.startTurn(toWidth: 480)
    list.removeDocument()
    list.addRow(height: 64)
    list.grow([1: 200], andMoveOffsetBy: 0)
    await showFrames(2)
    #expect(abs(list.distanceFromTop(ofRow: 1) + 300) < 1)
    list.setSize(CGSize(width: 480, height: 580))
    await showFrames(2)
    #expect(abs(list.distanceFromTop(ofRow: 1) + 300) < 1)
    list.startTurn(toWidth: 320)
    list.grow([1: -200], andMoveOffsetBy: 0)
    await list.endTurn()
    #expect(abs(list.distanceFromTop(ofRow: 1) + 200) < 1)
}

/// The app can also scroll before the next frame.
@MainActor
@Test(
    "A list without a document stays where the app scrolls it during a turn",
    arguments: [0, 2],
    [false, true]
)
func listWithoutADocumentStaysWhereTheAppScrollsItInATurn(
    frames: Int,
    turnsBack: Bool
) async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd(of: 1, showing: 200)
    list.startTurn(toWidth: 480)
    list.removeDocument()
    if turnsBack {
        list.startTurn(toWidth: 320)
    }
    list.grow([1: 200], andMoveOffsetBy: 0)
    await showFrames(frames)
    list.scrollToTop(of: 1)
    await showFrames(2)
    list.addDocument()
    await list.endTurn()
    #expect(abs(list.distanceFromTop(ofRow: 1)) < 1)
}

@MainActor
@Test("A list stays where it is once the app scrolls it by itself in a turn")
func listStaysWhereItIsOnceTheAppScrollsItByItselfInATurn() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd(of: 1, showing: 200)
    list.startTurn(toWidth: 480)
    list.keepsPlace = false
    let offset = list.view.contentOffset.y
    list.grow([1: 200], andMoveOffsetBy: 0)
    await showFrames(2)
    #expect(list.view.contentOffset.y == offset)
    list.startTurn(toWidth: 320)
    await list.endTurn()
    #expect(list.view.contentOffset.y == offset)
}

/// What happens to a turn after the last document has left the list.
private enum EndOfTurn: CaseIterable {
    case finished
    case turnedBack
    case leftWindow
}

@MainActor
@Test("A turn lets go of the reader's place when it ends", arguments: EndOfTurn.allCases)
private func turnLetsGoOfThePlace(end: EndOfTurn) async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd(of: 1, showing: 200)
    list.startTurn(toWidth: 480)
    weak let place = list.place
    list.removeDocument()
    await showFrames(3)
    #expect(place != nil)
    switch end {
    case .finished:
        await list.endTurn()
    case .turnedBack:
        list.addDocument()
        list.startTurn(toWidth: 320)
        #expect(list.place === place)
        list.removeDocument()
        await showFrames(3)
        #expect(place != nil)
        await list.endTurn()
    case .leftWindow:
        list.view.removeFromSuperview()
        await showFrames(3)
    }
    #expect(place == nil)
}

/// The document waits for more text when the turn ends.
///
/// Its height counts as estimated until that text comes, but the turn does not wait for it.
@MainActor
@Test("A list stays at its end in a turn in which a document grows, and then leaves it to the app")
func listStaysAtItsEndDuringATurnAndThenLeavesItToTheApp() async throws {
    let list = try await ListWithRowsAroundADocument(leavesEndToHost: true)
    list.scrollToEnd()
    UIView.animate(withDuration: 3_600) {
        list.setWidth(300)
    }
    list.grow([3: 20])
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
    await list.stream(titled(9))
    await mainRunLoopSleeps(times: 2)
    #expect(abs(list.view.contentOffset.y - list.end) < 1)

    list.view.layer.removeAllAnimations()
    await list.stream(titled(10))
    list.waitForEditOfTheDocument()
    await showFrames(10)
    let offset = list.view.contentOffset.y
    await list.stream(titled(11))
    try #require(list.distanceFromTop(ofRow: 2) > 0)
    #expect(list.view.contentOffset.y == offset)
}

/// A paragraph that is too long for the main actor keeps its earlier height until a job lays it out.
@MainActor
@Test("A list leaves its end to the app soon after a turn, even while a document lacks heights")
func listLeavesItsEndToTheAppIfADocumentTakesLongAfterATurn() async throws {
    let jobs = HeldJobs(isHolding: false)
    let list = try await ListWithRowsAroundADocument(leavesEndToHost: true, jobs: jobs)
    let count = DocumentLayout.largestSynchronousElement / 5
    await list.stream(String(repeating: "Water ", count: count))
    list.scrollToEnd()
    jobs.isHolding = true
    list.setWidth(200)
    try #require(jobs.isHoldingAJob)
    await showFrames(3)
    list.grow([3: 20])
    #expect(abs(list.view.contentOffset.y - list.end) < 1)

    await showFrames(35)
    try #require(jobs.isHoldingAJob)
    let offset = list.view.contentOffset.y
    list.grow([3: 20])
    #expect(list.view.contentOffset.y == offset)
}

/// A layout can move the offset for the growth of a row below, too, or only for that of the row itself.
@MainActor
@Test(
    "A row without a document stays in place if the list moves before the rows take their heights",
    arguments: [[0: 60], [3: 60], [0: 120, 1: 60]]
)
func rowStaysInPlaceIfTheListMovesBeforeTheRows(growth: [Int: CGFloat]) async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToTop(of: 1)
    list.setSize(CGSize(width: 480, height: 320))
    try #require(abs(list.distanceFromTop(ofRow: 1)) < 1)
    list.view.contentOffset.y += 60
    list.grow(growth, movingOffsetFor: [])
    #expect(abs(list.distanceFromTop(ofRow: 1)) < 1)
    list.grow([0: 30], movingOffsetFor: [])
    #expect(abs(list.distanceFromTop(ofRow: 1)) < 1)
}

@MainActor
@Test("A row without a document stays in place if the list first moves to its earlier end")
func rowStaysInPlaceIfTheListFirstMovesToItsEnd() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToTop(of: 1)
    list.setSize(CGSize(width: 480, height: 320))
    try #require(abs(list.distanceFromTop(ofRow: 1)) < 1)
    let distance = list.end - list.view.contentOffset.y
    list.view.contentOffset.y += distance
    list.grow([3: distance], movingOffsetFor: [])
    #expect(abs(list.distanceFromTop(ofRow: 1)) < 1)
}

@MainActor
@Test("A list whose top lies in the gap above an empty row stays there at a new width")
func listStaysInTheGapAboveAnEmptyRow() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.separateRows(by: 20)
    list.grow([1: -400, 3: 400])
    list.scrollToTop(of: 1)
    list.view.contentOffset.y -= 10
    list.setSize(CGSize(width: 480, height: 320))
    #expect(abs(list.distanceFromTop(ofRow: 1) - 10) < 1)
}

@MainActor
@Test("A row without a document comes back to its place after it was empty in a turn")
func rowComesBackToItsPlaceAfterItWasEmpty() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToTop(of: 1)
    list.view.contentOffset.y += 200
    list.setSize(CGSize(width: 480, height: 320))
    list.grow([1: -400])
    #expect(abs(list.distanceFromTop(ofRow: 1)) < 1)
    list.grow([1: 300])
    #expect(abs(list.distanceFromTop(ofRow: 1) + 150) < 1)
}

/// The keyboard can change the height of the list in every frame of a turn.
///
/// An app can also set two heights before a view lays out.
@MainActor
@Test(
    "The first row on screen stays in place if a list also gets other heights in a turn",
    arguments: [1, 2]
)
func firstRowStaysInPlaceAtOtherHeightsInATurn(row: Int) async throws {
    let list = try await ListWithRowsAroundADocument()
    list.movesOffsetWithHeight()
    list.grow([3: 400])
    list.scrollToTop(of: row)
    for height in [320, 283, 200, 261] as [CGFloat] {
        list.view.frame.size = CGSize(width: 480, height: height + 25)
        list.setSize(CGSize(width: 480, height: height))
        #expect(abs(list.distanceFromTop(ofRow: row)) < 1)
    }
}

@MainActor
@Test(
    "A list stays at its end if it also gets other heights in a turn",
    arguments: [false, true]
)
func listStaysAtItsEndAtOtherHeightsInATurn(hasDocumentBelow: Bool) async throws {
    let list = try await ListWithRowsAroundADocument(hasDocumentBelow: hasDocumentBelow)
    list.movesOffsetWithHeight()
    list.scrollToEnd()
    for height in [320, 283, 200, 261] as [CGFloat] {
        list.view.frame.size = CGSize(width: 480, height: height + 25)
        list.setSize(CGSize(width: 480, height: height))
        #expect(abs(list.view.contentOffset.y - list.end) < 1)
    }
}

/// The bottom inset gets smaller in a turn, and an app that moves the offset by that is past the end.
///
/// The list then also gets less tall, so the offset is above the end again.
@MainActor
@Test("A list stays at its end in a turn right after the app has scrolled past the end")
func listStaysAtItsEndInATurnAfterAScrollPastTheEnd() async throws {
    let list = try await ListWithRowsAroundADocument(leavesEndToHost: true)
    list.scrollToEnd()
    list.view.contentOffset.y = list.end + 30
    list.setSize(CGSize(width: 480, height: 320))
    list.grow([3: 20])
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

@MainActor
@Test("A document that stopped a return to the end leaves the next animated scroll alone")
func documentLeavesAnAnimatedScrollAfterAReturnToTheEndAlone() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd()
    await list.stream(titled(9))
    await list.layoutDocument { $0.update(text: titled(10), isComplete: false) }
    list.view.contentOffset.y = list.end + 40
    list.view.setContentOffset(CGPoint(x: 0, y: list.end), animated: true)
    list.resizeDocumentView()
    try #require(!list.view.isScrollAnimating)

    list.view.setContentOffset(.zero, animated: true)
    try #require(list.view.isScrollAnimating)
    list.resizeDocumentRow()
    #expect(list.view.isScrollAnimating)
}

@MainActor
@Test(
    "A reader keeps their text when a line above it goes away as the first document of the row grows",
    arguments: [false, true]
)
func readerKeepsTheirTextWhenALineAboveGoesAway(isCentered: Bool) async throws {
    let list = try await ListWithRowsAroundADocument(hasDocumentBelow: true)
    await list.stream(titled(40))
    list.scrollToEnd()
    await list.layoutDocumentBelow { $0.update(text: titled(10), isComplete: false) }
    list.moveDocumentBelowIntoRowOfDocument()
    list.addContentToTheRow(height: 30, isAbove: true, isCentered: false)
    list.scrollToEnd()
    list.view.contentOffset.y -= 300
    list.view.layoutIfNeeded()
    let distance = list.distanceOfDocumentFromTop

    await list.layoutDocumentBelow { $0.update(text: titled(12), isComplete: false) }
    list.resizeFirstDocumentOfRow(losing: 30, isCentered: isCentered)
    #expect(abs(list.distanceOfDocumentFromTop - distance) < 1)
}

/// The list puts its offset back in every layout pass, so the views must give way at some point.
@MainActor
@Test(
    "A list that holds its offset wins while the app adds rows with an animation",
    arguments: [2, 500]
)
func listThatHoldsItsOffsetWinsWhileRowsArrive(count: Int) async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(titled(40))
    list.scrollToEnd()
    await list.stream(titled(41))
    let offset = list.view.contentOffset.y

    list.view.heldOffset = offset
    UIView.animate(withDuration: 0.4) {
        list.addRowsWithAnimation(count, atOnce: true, growingRowOfDocumentBy: 52)
        list.view.layoutIfNeeded()
    }
    await showFrames(2)
    #expect(list.view.holdCount < 10)
    #expect(abs(list.view.contentOffset.y - offset) < 1)
}

/// The rows come back to the same place on the screen each time, as they do when UIKit puts them back.
@MainActor
@Test("A list that holds its offset wins after reloadData", arguments: [300, 3_000] as [CGFloat])
func listThatHoldsItsOffsetWinsAfterAReload(heightOfNewRow: CGFloat) async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(titled(40))
    list.scrollToEnd()
    await list.stream(titled(41))
    let offset = list.view.contentOffset.y

    list.view.heldOffset = offset
    await list.reloadData(addingRowWithHeight: heightOfNewRow)
    await showFrames(2)
    #expect(list.view.holdCount < 10)
    #expect(abs(list.view.contentOffset.y - offset) < 1)
}

@MainActor
@Test("A list does not scroll through content that a reader opens with a tap at its end")
func listStaysAboveContentThatOpensAtItsEnd() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd()
    await list.stream(titled(9))
    let offset = list.view.contentOffset.y
    try #require(abs(offset - list.end) < 1)
    list.view.touchDown()
    list.view.isTouched = false

    list.grow([1: 50, 3: 80])
    list.view.layoutIfNeeded()
    #expect(abs(list.view.contentOffset.y - offset - 50) < 1)
}

/// The place moves with the text after the first change and becomes an offset again when the document
/// gets more text.
@MainActor
@Test("A reader keeps their text when a row loses its new buttons again as the document changes")
func readerKeepsTheirTextWhenARowLosesItsButtonsAgain() async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(titled(40))
    list.scrollToEnd()
    list.view.contentOffset.y -= 300
    list.view.layoutIfNeeded()
    let distance = list.distanceOfDocumentFromTop

    list.addContentToTheRow(height: 52, isAbove: false, isCentered: true)
    list.updateDocument(titled(41))
    list.addContentToTheRow(height: -52, isAbove: false, isCentered: true)
    #expect(abs(list.distanceOfDocumentFromTop - distance) < 1)
}

/// UIKit takes the scroll to the new end back while it sets up the animation of the rows.
@MainActor
@Test("A reader stays at the end when a row gets buttons as the app adds rows with an animation")
func readerStaysAtTheEndWhenARowGetsButtonsInAnAnimation() async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(titled(40))
    list.scrollToEnd()
    await list.stream(titled(41))

    list.addRowsWithAnimation(2, growingRowOfDocumentBy: 52)
    await showFrames(2)
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

/// The number of rows is the same as before once the temporary row is gone.
@MainActor
@Test("A reader stays at the end when the app adds a row and then removes a temporary one")
func readerStaysAtTheEndWhenATemporaryRowGoesAway() async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(titled(40))
    list.scrollToEnd()
    await list.stream(titled(41))

    list.addRowAndRemoveAnother(growingRowOfDocumentBy: 52)
    await showFrames(2)
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

@MainActor
@Test("An app can put its offset back while it opens a row with an animation")
func appPutsItsOffsetBackWhileItOpensARow() async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(titled(40))
    list.scrollToEnd()
    await list.stream(titled(41))
    let offset = list.view.contentOffset.y

    UIView.animate(withDuration: 0.4) {
        list.addContentToTheRow(height: 52, isAbove: false, isCentered: false)
        list.view.contentOffset.y = offset
    }
    await showFrames(2)
    #expect(abs(list.view.contentOffset.y - offset) < 1)
}

@MainActor
@Test("An app can put its offset back while it opens a row as a removed one fades out")
func appPutsItsOffsetBackWhileARemovedRowFadesOut() async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(titled(40))
    list.scrollToEnd()
    await list.stream(titled(41))
    list.slowAnimationsDown()
    list.addRowAndRemoveAnother(growingRowOfDocumentBy: 52)
    await showFrames(2)
    try #require(list.showsRemovedRow)
    let offset = list.view.contentOffset.y

    UIView.animate(withDuration: 0.4) {
        list.addContentToTheRow(height: 52, isAbove: false, isCentered: false)
        list.view.contentOffset.y = offset
    }
    await showFrames(2)
    #expect(abs(list.view.contentOffset.y - offset) < 1)
}

/// UIKit gives no new height to a row that has left the screen.
@MainActor
@Test("A row stays in place when the document above it grows and only its margin is on the screen")
func rowStaysInPlaceBelowADocumentJustAboveTheScreen() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.addContentToTheRow(height: 20, isAbove: false, isCentered: false)
    await list.stream(titled(40))
    list.grow([3: 600])
    list.scrollToEnd(of: 2, showing: 12)

    await list.layoutDocument { $0.update(text: titled(41), isComplete: false) }
    list.resizeDocumentView()
    #expect(list.distanceFromTop(ofRow: 3) > 0)
    list.resizeDocumentRow()
    #expect(abs(list.distanceFromTop(ofRow: 3) - 12) < 1)
}

@MainActor
@Test("A row stays in place when the document above it first shows without a height")
func rowStaysInPlaceBelowADocumentThatFirstHasNoHeight() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.addContentToTheRow(height: 20, isAbove: false, isCentered: false)
    await list.stream(titled(40))
    list.grow([3: 600])
    list.scrollToEnd(of: 2, showing: 12)

    list.takeHeightOfDocument()
    await list.layoutDocument { $0.update(text: titled(40) + " end", isComplete: false) }
    try #require(list.heightOfDocument == 0)
    list.resizeDocumentView()
    await list.stream(titled(41))
    #expect(abs(list.distanceFromTop(ofRow: 3) - 12) < 1)
}

@MainActor
@Test("A reader keeps their text when a row gets buttons while it still moves for new text")
func readerKeepsTheirTextWhenARowGetsButtonsWhileItMoves() async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(titled(40))
    list.scrollToEnd()
    list.view.contentOffset.y -= 300
    list.view.layoutIfNeeded()
    let distance = list.distanceOfDocumentFromTop

    await list.layoutDocument { $0.update(text: titled(42), isComplete: false) }
    UIView.animate(withDuration: 10) {
        list.resizeDocumentThatItsCellMovesBack()
    }
    try #require(list.distanceOfDocumentFromTop == distance)
    await showFrames(2)
    list.addContentToTheRow(height: 52, isAbove: false, isCentered: true)
    #expect(abs(list.distanceOfDocumentFromTop - distance) < 1)
}

/// The offset is past the old end then, because the content takes its new size only afterwards.
@MainActor
@Test("An app that scrolls to the top of a row that just got long gets there")
func appScrollsPastTheOldEndToALongRow() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd()
    await list.stream(titled(16))
    let offset = list.scrollToTop(ofRow: 3, afterItGrowsBy: 1_000)
    try #require(offset > list.end + 1)
    list.grow([:], andMoveOffsetBy: 0)
    #expect(list.view.contentOffset.y == offset)
}

/// The list moves to the end of its estimates, and then puts its rows back where they were on screen.
@MainActor
@Test(
    "A reader at the end stays there when a list estimates a row and learns a larger height",
    arguments: [false, true]
)
func readerStaysAtTheEndWhenAListEstimatesARow(turns: Bool) async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd()
    if turns {
        list.setWidth(300)
    } else {
        await list.stream(titled(16))
    }
    let offset = list.view.contentOffset.y
    try #require(abs(offset - list.end) < 1)
    list.scrollToEndOfEstimates(losing: 40)
    list.grow([3: 100], andMoveOffsetBy: 0)
    list.view.contentOffset.y = offset
    list.view.layoutIfNeeded()
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

/// The content already has its new height when the list puts the row back, so that height does not tell the move
/// from a scroll.
@MainActor
@Test("A reader at the end stays there when a list takes two heights and puts its last row back")
func readerStaysAtTheEndWhenAListPutsItsLastRowBack() async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(titled(16))
    list.scrollToEnd()
    await list.stream(titled(17))
    await list.layoutDocument { $0.update(text: titled(18), isComplete: false) }
    list.putsLastRowBack = true
    list.takeLateHeights(growthBelow: 40)
    try #require(list.undoneMoves == 1)
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

/// The second update comes one frame after the first, and the list puts its rows back one frame later.
@MainActor
@Test("A reader at the end stays there when a list estimates a row again in the next frame")
func readerStaysAtTheEndWhenAListEstimatesARowTwice() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd()
    await list.stream(titled(16))
    let offset = list.view.contentOffset.y
    list.scrollToEndOfEstimates(losing: 40)
    list.grow([3: 40], andMoveOffsetBy: 0)
    list.view.contentOffset.y = offset
    await withCheckedContinuation { continuation in
        NextFrame.main.schedule {
            list.scrollToEndOfEstimates(losing: 40)
            list.grow([3: 100], andMoveOffsetBy: 0)
            NextFrame.main.schedule {
                list.view.contentOffset.y = offset
                list.view.layoutIfNeeded()
                continuation.resume()
            }
        }
    }
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

@MainActor
@Test("An app that scrolls a list up while it only estimates a row gets there")
func appScrollsAListUpThatEstimatesARow() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd()
    await list.stream(titled(16))
    let offset = list.view.contentOffset.y - 60
    list.scrollToEndOfEstimates(losing: 40)
    list.grow([3: 100], andMoveOffsetBy: 0)
    list.view.contentOffset.y = offset
    list.view.layoutIfNeeded()
    #expect(list.view.contentOffset.y == offset)
}

/// UIKit moves the offset to the new end, and then makes the rest of its animation again from there.
@MainActor
@Test(
    "A reader at the end stays there when a row changes its height while UIKit scrolls back to the end",
    arguments: [0, 2, 3]
)
func readerStaysAtTheEndWhenARowChangesDuringTheReturn(row: Int) async throws {
    let list = try await ListWithRowsAroundADocument()
    list.grow([3: 200])
    list.scrollToEnd()
    list.grow([3: -150])
    try #require(list.view.isScrollAnimating)
    list.grow([row: 60])
    #expect(!list.view.isScrollAnimating)
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

/// UIKit scrolls back to the end for them too, because their place is past the end of the shorter content.
@MainActor
@Test("A reader just above the end rests at the end when a row changes while UIKit scrolls there")
func readerAboveTheEndRestsAtTheEndOfShorterContent() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd()
    list.view.contentOffset.y -= 20
    list.grow([3: 1])
    list.grow([3: -81])
    try #require(list.view.isScrollAnimating)
    list.grow([0: 60])
    #expect(!list.view.isScrollAnimating)
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

@MainActor
@Test("A document that grows below a reader just above the end ends UIKit's scroll back to the end")
func documentEndsTheReturnToTheEndOfShorterContent() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd()
    list.view.contentOffset.y -= 20
    list.grow([3: 1])
    list.grow([3: -81])
    try #require(list.view.isScrollAnimating)
    await list.stream(titled(9))
    #expect(!list.view.isScrollAnimating)
}

/// The document above the reader gets shorter in a turn, and the list leaves its offset.
///
/// The content then ends above the bottom until the view of that document scrolls.
@MainActor
@Test("A reader stays in place if UIKit starts to return to the end of shorter content")
func readerStaysIfUIKitStartsToReturnToTheEnd() async throws {
    let list = try await ListWithRowsAroundADocument(hasDocumentBelow: true)
    try await list.turnBelowALongDocument()
    let distance = list.distanceFromTop(ofRow: 3)
    list.resizeDocumentRowInPlace()
    #expect(abs(list.distanceFromTop(ofRow: 3) - distance) < 1)
    #expect(!list.view.isScrollAnimating)
}

/// The document gets shorter in a turn by more than the reader's distance from the top, and the list moves
/// the offset by that height, so to above the content.
///
/// UIKit animates the turn of the phone, so the turn goes on until the row has its height, also if a frame passes
/// before that.
@MainActor
@Test("A reader stays in place if UIKit starts to return to the top of shorter content")
func readerStaysIfUIKitStartsToReturnToTheTop() async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(longParagraphs(60))
    list.scrollToTop(of: 2)
    list.view.contentOffset.y += 112
    let text = try #require(list.firstTextOnScreen)
    let distance = try #require(list.distanceFromTop(ofText: text))

    list.startTurn(toWidth: 480)
    await list.layoutDocument { _ in }
    try #require(-list.growthOfDocumentBeforeItsRow > list.view.contentOffset.y)
    list.resizeDocument()
    #expect(abs(try #require(list.distanceFromTop(ofText: text)) - distance) < 1)
    #expect(!list.view.isScrollAnimating)
    await list.endTurn()
    #expect(abs(try #require(list.distanceFromTop(ofText: text)) - distance) < 1)
}

/// UIKit makes no step of an animation in the test runner, so the test makes the first one, unless the content
/// gets shorter before it.
@MainActor
@Test(
    "An animated scroll of the app goes on if the content gets shorter on the way",
    arguments: [-2, 0, 2]
)
func appScrollGoesOnIfTheContentGetsShorter(firstStep: CGFloat) async throws {
    let list = try await ListWithRowsAroundADocument(hasDocumentBelow: true)
    try await list.turnBelowALongDocument()
    list.view.setContentOffset(CGPoint(x: 0, y: firstStep > 0 ? list.end : 0), animated: true)
    list.view.contentOffset.y += firstStep
    try #require(list.view.isScrollAnimating)
    list.resizeDocumentRowInPlace()
    #expect(list.view.isScrollAnimating)
}

/// UIKit moves the offset by the heights that the rows above the line lose, so to above the content.
@MainActor
@Test("An animated scroll of the app goes on if a row without a document gets shorter in a turn")
func appScrollGoesOnIfARowWithoutADocumentGetsShorter() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd(of: 1, showing: 100)
    list.setWidth(480)
    list.view.setContentOffset(CGPoint(x: 0, y: 100), animated: true)
    try #require(list.view.isScrollAnimating)
    list.grow([0: -190, 1: -350], andMoveOffsetBy: -540)
    #expect(list.view.isScrollAnimating)
}

@MainActor
@Test("A list stays under the finger if the content gets shorter during a drag")
func dragGoesOnIfTheContentGetsShorter() async throws {
    let list = try await ListWithRowsAroundADocument(hasDocumentBelow: true)
    try await list.turnBelowALongDocument()
    list.view.touchDown()
    list.view.contentOffset.y -= 10
    let offset = list.view.contentOffset.y
    list.resizeDocumentRowInPlace()
    #expect(list.view.stopCount == 0)
    #expect(abs(list.view.contentOffset.y - offset) < 1)
}

@MainActor
@Test("A list glides back to its end when a line there goes away and nothing else changes")
func listGlidesBackToItsEnd() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd()
    list.grow([3: -30])
    #expect(list.view.isScrollAnimating)
    #expect(list.view.contentOffset.y > list.end + 1)
}

/// The app adds a message while UIKit still scrolls back, because a status line went away.
///
/// UIKit makes no step of an animation in the test runner, so the test makes the first one of the app's
/// scroll.
@MainActor
@Test("An app's scroll to a new row goes on when it takes the place of UIKit's return to the end")
func appScrollsToANewRowDuringTheReturn() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd()
    list.grow([3: -30])
    try #require(list.view.isScrollAnimating)

    list.addRow(height: 64)
    list.view.setContentOffset(CGPoint(x: 0, y: list.end), animated: true)
    list.view.contentOffset.y += 2
    await list.change { $0.update(text: titled(8), isComplete: true) }
    #expect(list.view.isScrollAnimating)
}

/// The distances are those of UIKit's scroll over 308 points, and of an app's scroll that took its place
/// after the second frame (iOS 26.5 simulator, 2026-12-30).
@Test("An app's scroll in place of UIKit's return to the end is ahead of it after four frames")
func appScrollOvertakesTheReturnToTheEnd() {
    func isOvertaken(after distance: CGFloat, frame: Int) -> Bool {
        ScrollAnchor.ReturnToEdge(startTime: 0, start: 308, edge: 0, offset: 308 - distance)
            .isOvertaken(at: Double(frame) / 60)
    }

    let steps: [CGFloat] = [
        2.4, 9.4, 20.7, 36, 55, 77, 101.4, 127.4, 154, 180.6, 206.6, 231, 253, 272, 287.3, 298.6,
        305.6, 308,
    ]
    for (frame, distance) in steps.enumerated() {
        #expect(!isOvertaken(after: distance, frame: frame))
    }
    #expect(isOvertaken(after: 222.4, frame: 6))
}

@MainActor
@Test("An app's scroll goes on once it has passed the end that UIKit returned to")
func appScrollsPastTheEndDuringTheReturn() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd()
    list.grow([3: -30])
    try #require(list.view.isScrollAnimating)

    list.view.setContentOffset(.zero, animated: true)
    list.view.contentOffset.y = list.end - 40
    list.grow([0: 60])
    await list.change { $0.update(text: titled(8), isComplete: true) }
    #expect(list.view.isScrollAnimating)
}

extension SelectionTests {
    @Test("A selection stays when a collection view gets another width")
    func selectionStaysAtANewWidth() async throws {
        let list = try await ListWithDocument()
        list.surface.allowsTextSelection = true
        let title = try #require(list.surface.layout?.textStart)
        let end = DocumentTextPosition(fragment: title.fragment, offset: 5)
        list.surface.selection = (title, end)
        list.view.contentOffset.y = list.end / 2

        await list.setWidth(300)
        #expect(list.surface.selection?.start == title)
        #expect(list.surface.selection?.end == end)
    }
}

/// Returns text with a number of paragraphs that take more lines at a smaller width.
private func longParagraphs(_ count: Int) -> String {
    let sentence = String(repeating: "The path along the lake is dry again. ", count: 4)
    return (0..<count).map { "Day \($0). \(sentence)" }.joined(separator: "\n\n")
}

/// Returns the height of a document with the text of ``longParagraphs(_:)``.
@MainActor
private func heightOfLongParagraphs(_ count: Int, atWidth width: CGFloat) async -> CGFloat {
    let document = DocumentStorage(width: width, style: TextSize.standard.style)
    document.update(text: longParagraphs(count), isComplete: false)
    await document.layout.waitForLayout()
    return document.layout.height
}

/// Returns text with a title and a number of short paragraphs.
private func titled(_ count: Int) -> String {
    "# Title\n\n" + (0..<count).map { "Paragraph \($0)" }.joined(separator: "\n\n")
}

/// A collection view whose only row holds a streaming document and gets the document's height after
/// each change.
@MainActor
private final class ListWithDocument {
    let view: UICollectionView
    private let layout = UICollectionViewFlowLayout()
    let surface = MarkdownSurfaceView()
    private let window: UIWindow
    private let document = DocumentStorage(width: 320, style: TextSize.standard.style)
    private let source: UICollectionViewDiffableDataSource<Int, Int>

    init() async throws {
        window = try makeWindow()
        view = UICollectionView(
            frame: CGRect(x: 0, y: 0, width: 320, height: 480),
            collectionViewLayout: layout
        )
        view.contentInsetAdjustmentBehavior = .never
        surface.keepsVisibleContentInPlace = true
        surface.layout = document.layout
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
        await document.layout.waitForLayout()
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

    /// Changes the document and gives its row the new height.
    ///
    /// A cell that sizes itself did not follow later heights of its view in the test runner (iOS 26.5
    /// simulator, 2026-12-23). So this does what UIKit does in an app for such a row that begins
    /// above the visible area. It resizes the view, moves the offset by the growth, and then lets
    /// the content and the cell take the new height.
    func change(_ update: (DocumentStorage) -> Void) async {
        await changeView(update)
        let growth = document.layout.height - layout.itemSize.height
        layout.itemSize.height += growth
        let context = UICollectionViewFlowLayoutInvalidationContext()
        context.contentOffsetAdjustment.y = growth
        layout.invalidateLayout(with: context)
        window.layoutIfNeeded()
    }

    /// Changes the document, but gives neither its view nor its row the new height.
    func update(_ update: (DocumentStorage) -> Void) async {
        update(document)
        await document.layout.waitForLayout()
        window.layoutIfNeeded()
    }

    /// Changes the document and gives its view the new height, but not its row.
    func changeView(_ update: (DocumentStorage) -> Void) async {
        update(document)
        await document.layout.waitForLayout()
        surface.frame.size.height = document.layout.height
    }

    /// Shows the start of the document in a second view over the collection view, as a screen that
    /// opens one document does.
    func showDocumentInAnotherView() {
        let scrollView = UIScrollView(frame: view.frame)
        let surface = MarkdownSurfaceView(frame: surface.bounds)
        surface.layout = document.layout
        scrollView.addSubview(surface)
        window.addSubview(scrollView)
        window.layoutIfNeeded()
    }

    /// Moves the document to a cell that has no row, as one has none while UIKit prepares it.
    func moveDocumentToCellWithoutRow() {
        let cell = UICollectionViewCell(frame: CGRect(origin: .zero, size: layout.itemSize))
        view.addSubview(cell)
        cell.contentView.addSubview(surface)
        window.layoutIfNeeded()
    }

    func addSpaceBelowTheDocument(height: CGFloat) {
        layout.sectionInset.bottom = height
        window.layoutIfNeeded()
    }

    /// Gives the document 40 long paragraphs and scrolls to one of them.
    func showLongParagraph(at index: Int) async throws -> PlacedFragment {
        await change { $0.update(text: longParagraphs(40), isComplete: false) }
        let paragraph = try #require(document.layout.allFragments().dropFirst(index).first)
        view.contentOffset.y = paragraph.top
        window.layoutIfNeeded()
        return paragraph
    }

    /// Returns the top of a paragraph in the content, or `nil` if the document no longer has it.
    func top(of paragraph: PlacedFragment) -> CGFloat? {
        document.layout.fragment(paragraph.id)?.top
    }

    /// Gives the collection view, its row and the document another width, but the row no other height.
    func setWidthOnly(_ width: CGFloat) {
        view.frame.size.width = width
        surface.frame.size.width = width
        layout.itemSize.width = width
        window.layoutIfNeeded()
    }

    /// Gives the row and the view the height that the document needs.
    func giveRowItsHeight() async {
        await document.layout.waitForLayout()
        surface.frame.size.height = document.layout.height
        layout.itemSize.height = document.layout.height
        window.layoutIfNeeded()
    }

    /// Gives the collection view, its row and the document another width.
    func setWidth(_ width: CGFloat) async {
        view.frame.size.width = width
        surface.frame.size.width = width
        layout.itemSize = CGSize(width: width, height: document.layout.height)
        window.layoutIfNeeded()
        await document.layout.waitForLayout()
        window.layoutIfNeeded()
    }

    /// Adds space above the row, as a row there does when it grows.
    ///
    /// UIKit moves the offset by the growth of a row above the visible area before that row grows.
    /// While the rows take a new width, it can leave the offset where it is.
    func growAboveTheDocument(by growth: CGFloat = 50, movesOffset: Bool = true) {
        layout.sectionInset.top += growth
        let context = UICollectionViewFlowLayoutInvalidationContext()
        context.contentOffsetAdjustment.y = movesOffset ? growth : 0
        layout.invalidateLayout(with: context)
        window.layoutIfNeeded()
    }
}

/// UIKit keeps the first row on screen in place, and the target of the scroll moves with it.
@MainActor
@Test("A list follows its end after an animated scroll in which a row above got shorter")
func listFollowsItsEndAfterAnAnimatedScrollWithAShorterRowAbove() async throws {
    let list = try await ListWithRowsAroundADocument()
    await list.stream(titled(30))
    list.view.contentOffset.y = list.end - 200
    list.view.layoutIfNeeded()
    let target = list.end - 60
    list.view.setContentOffset(CGPoint(x: 0, y: list.end), animated: true)
    list.grow([0: -60])
    await list.stream(titled(40))
    try #require(list.view.isScrollAnimating && list.end > target + 100)
    list.view.contentOffset.y = target
    list.view.stopScrollingAndZooming()
    for _ in 0..<3 {
        await withCheckedContinuation { continuation in
            NextFrame.main.schedule { continuation.resume() }
        }
        list.view.layoutIfNeeded()
    }

    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

/// UIKit moves the offset away from the end before it reports the new size of the content.
@MainActor
@Test("A new row leaves a reader at the end in place if a row above them has just got shorter")
func newRowLeavesTheReaderInPlaceAfterARowAboveGotShorter() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd()
    let distance = list.distanceFromTop(ofRow: 2)
    list.addRow(height: 300, afterRowAboveGrowsBy: -40)
    list.returnToPlace()

    #expect(abs(list.distanceFromTop(ofRow: 2) - distance) < 1)
}

/// The view of the document has its new height before its cell does.
///
/// The layout already has the row below the screen by then, and the cell is still on it.
@MainActor
@Test("A list stays in place when the row above a growing document pushes it below the screen")
func listStaysInPlaceWhenARowPushesADocumentBelowTheScreen() async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToTop(of: 1)
    let offset = list.view.contentOffset.y
    await list.layoutDocument { $0.update(text: titled(10), isComplete: false) }
    list.resizeDocumentView(afterRowAboveGrowsBy: 300)

    #expect(list.view.contentOffset.y == offset)
}

/// The row of a SwiftUI `List` takes its height for the new width before the document in it has that width.
@MainActor
@Test(
    "A list stays above its end under a finger or in a fling while a document has its earlier width",
    arguments: [true, false]
)
func scrollingListStaysAboveItsEndAtANewWidth(isTouched: Bool) async throws {
    let list = try await ListWithRowsAroundADocument()
    list.scrollToEnd()
    if isTouched {
        list.view.touchDown()
    }
    await list.stream(longParagraphs(8))
    list.view.contentOffset.y = list.end - 16
    list.layoutCells()
    list.view.slowsDown = !isTouched
    list.view.frame.size.width = 600
    list.grow([2: -500], andMoveOffsetBy: 16 - 500)
    try #require(list.end > 0)

    for _ in 0..<2 {
        list.returnToPlace()
        #expect(list.view.contentOffset.y <= list.end)
    }
    if isTouched {
        list.view.touchUp()
        list.view.slowsDown = true
        list.returnToPlace()
        #expect(list.view.contentOffset.y <= list.end)
    }
}

/// A collection view with a streaming document in row 2, whose other rows are empty.
///
/// At its end, row 0 lies above the screen, row 1 at its top edge, and row 3 below the document.
/// Row 3 can hold another document.
@MainActor
private final class ListWithRowsAroundADocument {
    let view: TouchedCollectionView
    private let layout = RowLayout()
    private let surface = MarkdownSurfaceView()
    private let surfaceBelow = MarkdownSurfaceView()
    private let window: UIWindow
    private let document: DocumentStorage
    private let documentBelow = DocumentStorage(width: 320, style: TextSize.standard.style)
    private let source: UICollectionViewDiffableDataSource<Int, Int>

    /// The height of the other content in the row of the document.
    private var heightAroundDocument: CGFloat = 0

    /// The top of the document in its row once the row has taken its height.
    private var topOfDocument: CGFloat = 0

    /// Whether the collection view undoes its own move for new heights before the cells take them, as
    /// that of a SwiftUI `List` can.
    var putsOffsetBack = false

    /// Whether the collection view moves its offset by the growth of the last row too, and then puts that row back
    /// where it was on screen, as it can while another row is replaced.
    var putsLastRowBack = false

    /// How often the collection view has undone its own move, or a part of it.
    private(set) var undoneMoves = 0
    private var offsetToRestore: CGFloat?
    private var contentSizeObservation: NSKeyValueObservation?

    init(
        hasDocumentBelow: Bool = false,
        leavesEndToHost: Bool = false,
        jobs: HeldJobs? = nil
    ) async throws {
        let jobs = jobs ?? HeldJobs(isHolding: false)
        document = DocumentStorage(
            width: 320,
            style: TextSize.standard.style,
            schedule: jobs.schedule
        )
        window = try makeWindow()
        view = TouchedCollectionView(
            frame: CGRect(x: 0, y: 0, width: 320, height: 480),
            collectionViewLayout: layout
        )
        view.contentInsetAdjustmentBehavior = .never
        surface.leavesEndToHost = leavesEndToHost
        surface.keepsVisibleContentInPlace = true
        surface.layout = document.layout
        surfaceBelow.leavesEndToHost = leavesEndToHost
        surfaceBelow.keepsVisibleContentInPlace = true
        surfaceBelow.layout = documentBelow.layout
        let cell = UICollectionView.CellRegistration<UICollectionViewCell, Int> {
            [surface, surfaceBelow, documentBelow] cell, _, row in
            if row == 2 {
                surface.frame = cell.contentView.bounds
                cell.contentView.addSubview(surface)
            } else if row == 3 && hasDocumentBelow || row == 100 {
                surfaceBelow.frame = cell.contentView.bounds
                surfaceBelow.frame.size.height = documentBelow.layout.height
                cell.contentView.addSubview(surfaceBelow)
            }
        }
        source = UICollectionViewDiffableDataSource(collectionView: view) {
            $0.dequeueConfiguredReusableCell(using: cell, for: $1, item: $2)
        }
        contentSizeObservation = view.observe(\.contentSize) { [unowned self] _, _ in
            MainActor.assumeIsolated {
                undoMove()
            }
        }
        window.addSubview(view)
        window.isHidden = false
        document.update(text: titled(8), isComplete: false)
        documentBelow.update(text: titled(1), isComplete: true)
        await document.layout.waitForLayout()
        await documentBelow.layout.waitForLayout()
        layout.heights = [200, 400, document.layout.height, 100]
        var snapshot = NSDiffableDataSourceSnapshot<Int, Int>()
        snapshot.appendSections([0])
        snapshot.appendItems(Array(0..<4))
        await source.apply(snapshot, animatingDifferences: false)
        window.layoutIfNeeded()
        try #require(end > 200 && end < 600)
    }

    /// Puts the offset back once the content has its new height and the cells still have their old
    /// ones.
    ///
    /// The list observes the size of the content before the Markdown views do, so they learn of the new
    /// size first. The collection view changes that size only on the main actor.
    private func undoMove() {
        let cell = view.cellForItem(at: IndexPath(item: 2, section: 0))
        guard let offset = offsetToRestore, view.contentOffset.y > offset,
            cell?.frame != view.layoutAttributesForItem(at: IndexPath(item: 2, section: 0))?.frame
        else {
            return
        }
        offsetToRestore = nil
        undoneMoves += 1
        view.contentOffset.y = offset
    }

    /// The largest content offset at which the collection view rests.
    var end: CGFloat {
        view.contentSize.height - view.bounds.height
    }

    /// Gives the content the height that it has, which UIKit reports as a change.
    func reportHeightAgain() {
        let size = view.contentSize
        view.contentSize = size
    }

    /// Scrolls to the end once the document shows, so that its view sees the reader get there.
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

    /// Scrolls until a row begins at the top of the screen.
    func scrollToTop(of row: Int) {
        view.contentOffset.y = layout.top(ofRow: row)
        window.layoutIfNeeded()
    }

    /// The distance of a row from the top of the screen.
    func distanceFromTop(ofRow row: Int) -> CGFloat {
        layout.top(ofRow: row) - view.contentOffset.y
    }

    /// The row with the document, which is 2 until rows come above it.
    var rowOfDocument: Int {
        source.indexPath(for: 2)?.item ?? 2
    }

    /// The height of the view of the document.
    var heightOfDocument: CGFloat {
        surface.frame.height
    }

    /// The distance of the text of the document from the top of the screen.
    var distanceOfDocumentFromTop: CGFloat {
        surface.convert(CGPoint.zero, to: view).y - view.contentOffset.y
    }

    /// The position in the text of the document that is first below the bar, or `nil` without one.
    var firstTextOnScreen: Int? {
        let top = view.contentOffset.y + view.adjustedContentInset.top + 12
        return surface.closestPosition(to: view.convert(CGPoint(x: 0, y: top), to: surface)).map {
            surface.offset(from: surface.beginningOfDocument, to: $0)
        }
    }

    /// Returns the distance of a position in the text of the document from the top of the screen.
    func distanceFromTop(ofText offset: Int) -> CGFloat? {
        surface.position(from: surface.beginningOfDocument, offset: offset).map {
            surface.convert(surface.caretRect(for: $0), to: view).minY - view.contentOffset.y
        }
    }

    /// The points that the row of the document still lacks.
    var growthOfDocumentBeforeItsRow: CGFloat {
        document.layout.height + heightAroundDocument - layout.heights[2]
    }

    /// Gives the collection view and the document another width and leaves the rows at their
    /// heights.
    func setWidth(_ width: CGFloat) {
        setSize(CGSize(width: width, height: view.frame.height))
    }

    /// Gives the collection view and the document another width after the list has moved its offset for the
    /// new height of the row above.
    ///
    /// The cells keep their frames until the next update of the layout.
    func setWidth(_ width: CGFloat, afterRowAboveGrowsBy growth: CGFloat) {
        view.frame.size.width = width
        layout.heights[1] += growth
        view.contentOffset.y += growth
        surface.frame.size.width = width
        window.layoutIfNeeded()
    }

    /// Starts a turn to another width, whose animation ends only in ``endTurn()``.
    func startTurn(toWidth width: CGFloat) {
        UIView.animate(withDuration: 3_600) {
            self.setWidth(width)
        }
        CATransaction.flush()
    }

    /// Ends the animation of a turn, and returns once every view has taken note of that.
    func endTurn() async {
        view.layer.removeAllAnimations()
        await showFrames(3)
        window.layoutIfNeeded()
    }

    /// Takes the view of the document out of the list, as a cell does that gets another content.
    func removeDocument() {
        surface.removeFromSuperview()
    }

    /// Puts the view of the document back into its row if the row is on screen.
    func addDocument() {
        view.cellForItem(at: IndexPath(item: 2, section: 0))?.contentView.addSubview(surface)
        window.layoutIfNeeded()
    }

    /// The reader's place that the view of the document shares.
    var place: ScrollAnchor? {
        surface.scrollAnchor
    }

    /// Whether the document keeps the reader's place.
    var keepsPlace: Bool {
        get { surface.keepsVisibleContentInPlace }
        set { surface.keepsVisibleContentInPlace = newValue }
    }

    /// Leaves a gap between the rows.
    func separateRows(by spacing: CGFloat) {
        layout.spacing = spacing
        layout.invalidateLayout()
        window.layoutIfNeeded()
    }

    /// Makes UIKit move the offset by half of each change of the collection view's height.
    func movesOffsetWithHeight() {
        layout.isInvalidatedByNewSize = true
    }

    /// Gives the collection view another size and the document its width, and leaves the rows at their
    /// heights.
    func setSize(_ size: CGSize) {
        view.frame.size = size
        surface.frame.size.width = size.width
        window.layoutIfNeeded()
    }

    /// Changes the heights of rows by the given points as UIKit does for rows that size themselves.
    ///
    /// UIKit first moves the offset by the growth of the rows that begin at or above the top of the
    /// visible area. It does not move it for a row above that comes on screen only while other rows
    /// take their heights.
    ///
    /// - Parameters:
    ///   - growth: The points by which each row grows.
    ///   - rows: The rows for which UIKit moves the offset.
    ///   - heightBelow: The height of new content below the rows.
    func grow(
        _ growth: [Int: CGFloat],
        movingOffsetFor rows: Set<Int> = [0, 1, 2, 3],
        addingBelow heightBelow: CGFloat = 0
    ) {
        let top = view.contentOffset.y + view.contentInset.top
        let distance =
            growth
            .filter { rows.contains($0.key) && layout.top(ofRow: $0.key) <= top }
            .reduce(0) { $0 + $1.value }
        layout.heightBelow += heightBelow
        grow(growth, andMoveOffsetBy: distance)
    }

    /// Changes the heights of rows by the given points after the collection view has moved its offset
    /// by a distance.
    func grow(_ growth: [Int: CGFloat], andMoveOffsetBy distance: CGFloat) {
        let context = UICollectionViewLayoutInvalidationContext()
        context.contentOffsetAdjustment.y = distance
        for (row, points) in growth {
            layout.heights[row] += points
        }
        offsetToRestore = putsOffsetBack ? view.contentOffset.y : nil
        if putsLastRowBack {
            offsetToRestore = view.contentOffset.y + distance - (growth[3] ?? 0)
        }
        layout.invalidateLayout(with: context)
        window.layoutIfNeeded()
    }

    /// Gives the collection view another width and measures its rows one after the other, as UIKit does in one
    /// layout pass.
    ///
    /// The offset moves for each row. The cells keep their frames until ``layoutCells()``.
    ///
    /// - Parameters:
    ///   - rows: The rows in the order in which UIKit measures them, with the points by which each grows.
    ///   - width: The new width.
    ///   - rowsBeforeView: The number of rows that UIKit measures before the view of the document takes the
    ///     width.
    func measure(
        _ rows: [(row: Int, growth: CGFloat)],
        atWidth width: CGFloat,
        rowsBeforeView: Int
    ) {
        view.frame.size.width = width
        for (index, (row, growth)) in rows.enumerated() {
            if index == rowsBeforeView {
                surface.frame.size.width = width
                resizeDocumentView()
            }
            let context = UICollectionViewLayoutInvalidationContext()
            context.contentOffsetAdjustment.y = growth
            layout.heights[row] += growth
            layout.invalidateLayout(with: context)
        }
    }

    /// Gives the list as little height as it has in landscape with an open keyboard, and scrolls until the long
    /// text of the document begins just below the top.
    ///
    /// The document then finishes every later layout in the layout pass of its view.
    func showTheStartOfTheTextInAShortList() async {
        await stream(longParagraphs(6))
        grow([0: -190, 1: -390])
        view.contentInset.top = 80
        setSize(CGSize(width: 320, height: 182))
        scrollToEnd(of: 1, showing: 17)
        layoutSynchronously()
    }

    /// Adds a row with another document right above the row of the document.
    func addDocumentAbove(_ text: String) async {
        documentBelow.layout.synchronousBudget = .seconds(10)
        documentBelow.update(text: text, isComplete: true)
        await documentBelow.layout.waitForLayout()
        var snapshot = source.snapshot()
        snapshot.insertItems([100], beforeItem: 2)
        layout.nextRows = (layout.heights, 0)
        layout.nextRows?.heights.insert(documentBelow.layout.height, at: 2)
        await source.apply(snapshot, animatingDifferences: false)
        window.layoutIfNeeded()
    }

    /// Gives the collection view another width as UIKit does for cells that size themselves.
    ///
    /// The cells measure their documents and take their new heights and places first. The document above then gets
    /// its layout pass, and the one of the reader after it.
    ///
    /// - Parameters:
    ///   - width: The new width.
    ///   - change: Runs between the layout passes of the two documents.
    func takeWidth(_ width: CGFloat, beforeDocument change: () -> Void) {
        let row = rowOfDocument
        let heightAbove = surfaceBelow.height(forProposedWidth: width) ?? 0
        let height = surface.height(forProposedWidth: width) ?? 0
        let growth = [
            row - 1: heightAbove - layout.heights[row - 1],
            row: height - layout.heights[row],
        ]
        view.frame.size.width = width
        grow(growth, andMoveOffsetBy: growth.values.reduce(0, +))
        surfaceBelow.frame.size = CGSize(width: width, height: heightAbove)
        surfaceBelow.layoutIfNeeded()
        change()
        surface.frame.size = CGSize(width: width, height: height)
        surface.layoutIfNeeded()
    }

    /// Gives the document another width in a collection view that keeps its own.
    func setDocumentWidth(_ width: CGFloat) {
        surface.frame.size.width = width
        window.layoutIfNeeded()
    }

    /// Gives the collection view another width and the row of the document a height, but leaves the document as
    /// it is.
    func takeWidth(_ width: CGFloat, rowHeight height: CGFloat) {
        view.frame.size.width = width
        grow([2: height - layout.heights[2]])
    }

    /// Gives the view of the document another size in its row, and centers it as a cell with a hosting
    /// configuration does.
    func centerDocument(atWidth width: CGFloat, height: CGFloat, rowHeight: CGFloat) {
        surface.frame = CGRect(x: 0, y: (rowHeight - height) / 2, width: width, height: height)
    }

    /// Adds rows with the given heights above and below the others, and moves the offset in the same update.
    ///
    /// The last row above shows the other document. A layout that keeps the rows on screen in place moves the
    /// offset by the heights of all rows above.
    func addRows(above: [CGFloat], below: [CGFloat], movingOffsetBy distance: CGFloat) {
        var snapshot = source.snapshot()
        snapshot.insertItems(Array(101 - above.count...100), beforeItem: 0)
        snapshot.appendItems(Array(101..<101 + below.count))
        layout.nextRows = (above + layout.heights + below, distance)
        source.apply(snapshot, animatingDifferences: false)
    }

    /// Gives the cells the frames of their rows.
    func layoutCells() {
        window.layoutIfNeeded()
    }

    /// Scrolls until the last points of the first row and all of a short second one are on screen above the
    /// first text below the bar.
    ///
    /// The document then finishes every later layout in the layout pass of its view.
    func showTwoRowsAboveTheText() async throws {
        view.contentInset.top = 80
        await stream(longParagraphs(6))
        grow([1: -340])
        scrollToEnd(of: 0, showing: 10)
        try #require(view.visibleCells.count == 3)
        layoutSynchronously()
    }

    /// Makes a row taller and scrolls to its top before the content has its new size.
    ///
    /// - Returns: The content offset after the scroll.
    func scrollToTop(ofRow row: Int, afterItGrowsBy growth: CGFloat) -> CGFloat {
        layout.heights[row] += growth
        view.contentOffset.y = layout.top(ofRow: row)
        return view.contentOffset.y
    }

    /// Takes points from the height of the last row, and moves the offset to the new end before the
    /// content has its new size, as a SwiftUI `List` does for a row that it only estimates.
    func scrollToEndOfEstimates(losing height: CGFloat) {
        layout.heights[3] -= height
        view.contentOffset.y = layout.collectionViewContentSize.height - view.bounds.height
    }

    /// Reloads the list with one more empty row below the others.
    ///
    /// If rows size themselves, UIKit forgets their heights then and goes to the top. It estimates each row at
    /// 52 points until the rows take their heights again, so all of them fit on the screen.
    func reloadData(addingRowWithHeight height: CGFloat) async {
        let heights = layout.heights + [height]
        layout.heights = heights.map { _ in 52 }
        var snapshot = source.snapshot()
        snapshot.appendItems([heights.count - 1])
        view.contentOffset.y = 0
        await source.applySnapshotUsingReloadData(snapshot)
        window.layoutIfNeeded()
        layout.heights = heights
        layout.invalidateLayout()
        window.layoutIfNeeded()
        resizeDocumentView()
    }

    /// Adds an empty row with a height below the others, right after the first row has grown by some points.
    ///
    /// The empty update makes the collection view take that height, and no view lays out before the new row.
    func addRow(height: CGFloat, afterRowAboveGrowsBy growth: CGFloat = 0) {
        if growth != 0 {
            let context = UICollectionViewLayoutInvalidationContext()
            context.contentOffsetAdjustment.y = growth
            layout.heights[0] += growth
            layout.invalidateLayout(with: context)
            view.performBatchUpdates(nil)
        }
        var snapshot = source.snapshot()
        snapshot.appendItems([layout.heights.count])
        layout.heights.append(height)
        source.apply(snapshot, animatingDifferences: false)
        window.layoutIfNeeded()
    }

    /// Adds empty rows below the others with an animation, one after the other or all at once, as the
    /// row of the document gets taller for other content.
    func addRowsWithAnimation(
        _ count: Int,
        atOnce: Bool = false,
        growingRowOfDocumentBy growth: CGFloat
    ) {
        heightAroundDocument += growth
        layout.heights[2] += growth
        let updates = atOnce ? 1 : count
        for _ in 0..<updates {
            var snapshot = source.snapshot()
            let first = layout.heights.count
            layout.heights += Array(repeating: 100, count: count / updates)
            snapshot.appendItems(Array(first..<layout.heights.count))
            source.apply(snapshot, animatingDifferences: true)
        }
    }

    /// Whether the collection view still shows the cell of a row that is gone.
    var showsRemovedRow: Bool {
        view.subviews.contains {
            guard let cell = $0 as? UICollectionViewCell else {
                return false
            }
            return !cell.isHidden && view.indexPath(for: cell) == nil
        }
    }

    /// Makes every animation of the window last much longer, so that none ends during a test.
    func slowAnimationsDown() {
        window.layer.speed = 0.01
    }

    /// Adds an empty row below the others and then removes the one below the document, each in an
    /// animated update, as the row of the document gets taller for other content.
    func addRowAndRemoveAnother(growingRowOfDocumentBy growth: CGFloat) {
        addRowsWithAnimation(1, growingRowOfDocumentBy: growth)
        var snapshot = source.snapshot()
        snapshot.deleteItems([3])
        layout.heights.remove(at: 3)
        source.apply(snapshot, animatingDifferences: true)
    }

    /// Changes the text of the document and gives its view and its row the new height.
    func stream(_ text: String) async {
        await change { $0.update(text: text, isComplete: false) }
    }

    /// Changes the document and gives its view and its row the new height.
    func change(_ update: (DocumentStorage) -> Void, rowMovesFirst: Bool = false) async {
        await layoutDocument(update)
        resizeDocument(rowMovesFirst: rowMovesFirst)
    }

    /// Makes the document wait for an edit, so that its height counts as open until its text changes.
    func waitForEditOfTheDocument() {
        document.layout.waitForEdit()
    }

    /// Lets the document finish every later layout in the layout pass of its view.
    func layoutSynchronously() {
        document.layout.synchronousBudget = .seconds(10)
    }

    /// Changes the text of the document and does not wait for its layout.
    func updateDocument(_ text: String) {
        document.update(text: text, isComplete: false)
    }

    /// Changes the document and waits for its layout, but leaves its view and its row as they are.
    func layoutDocument(_ update: (DocumentStorage) -> Void) async {
        update(document)
        await document.layout.waitForLayout()
    }

    /// Gives the view of the document the height of its layout, and then its row.
    ///
    /// The view of a row that sizes itself lays out at its new height before the row takes it. UIKit
    /// can also move the offset for the row before that.
    func resizeDocument(rowMovesFirst: Bool = false) {
        if rowMovesFirst {
            surface.frame.size.height = document.layout.height
        } else {
            resizeDocumentView()
        }
        resizeDocumentRow()
    }

    /// Lets the view of the document scroll to the reader's place, as the view of a new row does once it has
    /// laid out its text.
    ///
    /// - Parameter laysOutRows: Whether the list then lays out its rows, which UIKit does not do inside
    ///   `reconfigureItems`.
    func returnToPlace(laysOutRows: Bool = true) {
        surface.returnToScrollAnchor()
        surface.layoutIfNeeded()
        if laysOutRows {
            window.layoutIfNeeded()
        }
    }

    /// Gives the view of the document the height of its layout, but not its row.
    func resizeDocumentView() {
        surface.frame.size.height = document.layout.height
        surface.layoutIfNeeded()
    }

    /// Makes the row above the document taller, and gives the view of the document the height of its layout
    /// before the cells move.
    func resizeDocumentView(afterRowAboveGrowsBy growth: CGFloat) {
        layout.heights[1] += growth
        layout.invalidateLayout()
        resizeDocumentView()
    }

    /// Gives the view of the document the height of its layout, but not its row, and centers it as
    /// a cell with a hosting configuration does until the row takes the height.
    func resizeDocumentViewInCenter() {
        surface.frame.origin.y -= (document.layout.height - surface.frame.height) / 2
        resizeDocumentView()
    }

    /// Makes the row of the document taller for other content below or above the document, such as
    /// a row of buttons.
    ///
    /// A cell with a hosting configuration centers the taller content until it takes the new height
    /// itself.
    func addContentToTheRow(height: CGFloat, isAbove: Bool, isCentered: Bool) {
        topOfDocument += isAbove ? height : 0
        heightAroundDocument += height
        surface.frame.origin.y = isCentered ? topOfDocument - height / 2 : topOfDocument
        surface.setNeedsLayout()
        surface.layoutIfNeeded()
        resizeDocumentRow()
    }

    /// Gives the first document of the row and then the row the new height, while the row loses the
    /// height of a line between both documents.
    func resizeFirstDocumentOfRow(losing height: CGFloat, isCentered: Bool) {
        let growth = documentBelow.layout.height - surfaceBelow.frame.height
        surfaceBelow.frame.size.height += growth
        surfaceBelow.layoutIfNeeded()
        addContentToTheRow(height: growth - height, isAbove: true, isCentered: isCentered)
    }

    /// Gives the list more width while a reader is at the top of the last row, below a long document.
    ///
    /// The document has its new height then, but not its row. With that height, the content will end above the
    /// bottom of the list at this offset.
    func turnBelowALongDocument() async throws {
        view.contentInset.top = 80
        await layoutDocumentBelow { $0.update(text: titled(30), isComplete: false) }
        resizeDocumentBelow()
        await stream(longParagraphs(60))
        scrollToEnd(of: 2, showing: 40)
        setWidth(480)
        await layoutDocument { _ in }
        try #require(end + growthOfDocumentBeforeItsRow < view.contentOffset.y - 1)
    }

    /// Gives the view of the document and its row the new height at once, and leaves the offset where it is.
    func resizeDocumentRowInPlace() {
        surface.frame.size.height = document.layout.height
        grow([2: growthOfDocumentBeforeItsRow], andMoveOffsetBy: 0)
    }

    /// Gives the view of the document and then its row the new height, and leaves the offset where it is.
    ///
    /// The cell centers the document at first and moves it back as it takes the height. The document then
    /// gets no layout pass, because its own size does not change.
    func resizeDocumentThatItsCellMovesBack() {
        let growth = document.layout.height + heightAroundDocument - layout.heights[2]
        resizeDocumentViewInCenter()
        view.cellForItem(at: IndexPath(item: 2, section: 0))?.frame.size.height += growth
        surface.frame.origin.y = topOfDocument
        grow([2: growth], andMoveOffsetBy: 0)
    }

    /// Lets the view ask for the new height of the document, and gives the rows their heights as UIKit does
    /// then.
    ///
    /// The cells grow around their centers first. The collection view then moves its offset by the growth of
    /// the document's row and puts the cells in their places.
    func takeLateHeights(growthBelow: CGFloat) {
        surface.updateHeightsOffScreen()
        let growth = [2: document.layout.height - layout.heights[2], 3: growthBelow]
        for (row, points) in growth {
            view.cellForItem(at: IndexPath(item: row, section: 0))?.bounds.size.height += points
        }
        let distance = (growth[2] ?? 0) + (putsLastRowBack ? growthBelow : 0)
        grow(growth, andMoveOffsetBy: distance)
        resizeDocumentView()
        window.layoutIfNeeded()
    }

    /// Gives the view of the document no height, as a cell does before its first layout pass.
    func takeHeightOfDocument() {
        surface.frame.size.height = 0
        surface.layoutIfNeeded()
    }

    /// Moves the document below to a cell without a row at the top of the screen.
    func moveDocumentBelowToCellWithoutRow() {
        move(surfaceBelow, toCellWithoutRowAt: view.contentOffset.y, height: 200)
    }

    /// Moves the document to a cell in the same place that has no row, as one has none while UIKit
    /// prepares it.
    func moveDocumentToCellWithoutRow() {
        move(surface, toCellWithoutRowAt: layout.top(ofRow: 2), height: layout.heights[2])
    }

    /// Moves the document below into the row of the document, above it.
    func moveDocumentBelowIntoRowOfDocument() {
        addContentToTheRow(
            height: documentBelow.layout.height,
            isAbove: true,
            isCentered: false
        )
        surfaceBelow.frame.size.height = documentBelow.layout.height
        surfaceBelow.frame.origin.y = 0
        surface.superview?.addSubview(surfaceBelow)
        window.layoutIfNeeded()
    }

    /// Moves the document below to the top of the row of the document and hides it there.
    func hideDocumentBelowInRowOfDocument() {
        surfaceBelow.frame.origin.y = 0
        surface.superview?.addSubview(surfaceBelow)
        window.layoutIfNeeded()
        surfaceBelow.isHidden = true
    }

    /// Changes the document in row 3 and waits for its layout, but leaves its view and its row as
    /// they are.
    func layoutDocumentBelow(_ update: (DocumentStorage) -> Void) async {
        update(documentBelow)
        await documentBelow.layout.waitForLayout()
    }

    /// Gives the view of the document in row 3 the height of its layout, and then its row.
    func resizeDocumentBelow() {
        let growth = documentBelow.layout.height - surfaceBelow.frame.height
        surfaceBelow.frame.size.height += growth
        surfaceBelow.layoutIfNeeded()
        grow([3: growth])
    }

    /// Gives the views of both documents and then their rows the heights of their layouts.
    ///
    /// Other rows can take new heights at the same time, and UIKit can move the offset for only
    /// some of the rows. It can also do so before the views lay out at their new heights. The cells
    /// center the documents until their rows take the heights.
    func resizeBothDocuments(
        alongWith otherGrowth: [Int: CGFloat] = [:],
        movingOffsetFor rows: Set<Int> = [2, 3],
        rowsMoveFirst: Bool = false
    ) {
        let growthBelow = documentBelow.layout.height - surfaceBelow.frame.height
        let growthOfDocument = document.layout.height + heightAroundDocument - layout.heights[2]
        var growth = otherGrowth
        growth[2] = growthOfDocument
        growth[3] = growthBelow
        surface.frame.size.height = document.layout.height
        surface.frame.origin.y = topOfDocument - growthOfDocument / 2
        surfaceBelow.frame.size.height += growthBelow
        surfaceBelow.frame.origin.y = -growthBelow / 2
        if !rowsMoveFirst {
            surface.layoutIfNeeded()
            surfaceBelow.layoutIfNeeded()
        }
        grow(growth, movingOffsetFor: rows)
        surface.frame.origin.y = topOfDocument
        surface.setNeedsLayout()
        surfaceBelow.frame.origin.y = 0
        surfaceBelow.setNeedsLayout()
        window.layoutIfNeeded()
    }

    /// Changes both documents of the row in the same way and gives their views and the row the new
    /// heights.
    func growBothDocumentsOfRow(_ update: (DocumentStorage) -> Void) async {
        update(documentBelow)
        await documentBelow.layout.waitForLayout()
        await layoutDocument(update)
        let growth = documentBelow.layout.height - surfaceBelow.frame.height
        surfaceBelow.frame.size.height += growth
        surfaceBelow.layoutIfNeeded()
        surface.frame.origin.y += growth
        topOfDocument += growth
        heightAroundDocument += growth
        resizeDocument()
    }

    /// Gives the second document of the row and then the row the new height.
    ///
    /// The cell centers both documents until the row takes it.
    func resizeSecondDocumentOfRowInCenter() {
        surfaceBelow.frame.origin.y -= (document.layout.height - surface.frame.height) / 2
        surfaceBelow.setNeedsLayout()
        resizeDocumentViewInCenter()
        resizeDocumentRow()
        surfaceBelow.frame.origin.y = 0
        surfaceBelow.setNeedsLayout()
        window.layoutIfNeeded()
    }

    private func move(
        _ surface: MarkdownSurfaceView,
        toCellWithoutRowAt top: CGFloat,
        height: CGFloat
    ) {
        let cell = UICollectionViewCell(frame: CGRect(x: 0, y: top, width: 320, height: height))
        view.addSubview(cell)
        cell.contentView.addSubview(surface)
        window.layoutIfNeeded()
    }

    /// Moves the view of the document in its cell.
    func moveDocumentView(by distance: CGFloat) {
        surface.frame.origin.y += distance
        surface.setNeedsLayout()
        surface.layoutIfNeeded()
        window.layoutIfNeeded()
    }

    /// Gives the row of the document the height of its layout and of the other content.
    func resizeDocumentRow() {
        let row = rowOfDocument
        grow([row: document.layout.height + heightAroundDocument - layout.heights[row]])
        surface.frame.origin.y = topOfDocument
        surface.setNeedsLayout()
        window.layoutIfNeeded()
    }
}

/// A collection view that counts as touched while a test says so, because a test cannot make a touch.
private final class TouchedCollectionView: UICollectionView {
    var isTouched = false

    /// Whether the collection view slows down after a finger has lifted.
    var slowsDown = false

    /// The offset that the collection view goes back to in each layout pass, or `nil` if it holds none.
    var heldOffset: CGFloat?

    /// How often the collection view has gone back to ``heldOffset``, which it does up to 100 times.
    private(set) var holdCount = 0

    /// How often a view has stopped a scroll of the collection view.
    private(set) var stopCount = 0

    override func stopScrollingAndZooming() {
        stopCount += 1
        super.stopScrollingAndZooming()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        if let heldOffset, contentOffset.y != heldOffset, holdCount < 100 {
            holdCount += 1
            contentOffset.y = heldOffset
        }
    }

    override var isTracking: Bool { isTouched }
    override var isDecelerating: Bool { slowsDown }

    /// Starts a touch that lands in the collection view and stays there.
    func touchDown() {
        isTouched = true
        for case let recognizer as TouchDownRecognizer in gestureRecognizers ?? [] {
            recognizer.touchesBegan([], with: UIEvent())
        }
    }

    /// Lifts the finger.
    func touchUp() {
        isTouched = false
        for case let recognizer as TouchDownRecognizer in gestureRecognizers ?? [] {
            recognizer.touchesEnded([], with: UIEvent())
        }
    }
}

/// A collection view that can still prepare its cells for their rows.
private final class PreparingCollectionView: UICollectionView {
    /// Whether no cell has a row yet.
    var preparesCell = false

    override func indexPath(for cell: UICollectionViewCell) -> IndexPath? {
        preparesCell ? nil : super.indexPath(for: cell)
    }

    override func indexPath(forSupplementaryView view: UICollectionReusableView) -> IndexPath? {
        preparesCell ? nil : super.indexPath(forSupplementaryView: view)
    }
}

/// A collection view with two estimated rows that fit on the screen, and a document that has not
/// changed since the collection view shows it.
@MainActor
private final class ListWithEstimatedRows {
    let view: PreparingCollectionView
    private let layout = RowLayout()
    private let surface = MarkdownSurfaceView()
    private let window: UIWindow
    private let document = DocumentStorage(width: 320, style: TextSize.standard.style)
    private let source: UICollectionViewDiffableDataSource<Int, Int>
    private var firstCell: UICollectionViewCell?

    /// Creates a collection view on screen.
    ///
    /// - Parameters:
    ///   - text: The text of the document.
    ///   - hasTimeForLayout: Whether the document has its exact height at first.
    /// - Throws: An error that fails the test if the test runner has no window scene.
    init(_ text: String = titled(8), hasTimeForLayout: Bool = true) async throws {
        window = try makeWindow()
        view = PreparingCollectionView(
            frame: CGRect(x: 0, y: 0, width: 320, height: 480),
            collectionViewLayout: layout
        )
        view.contentInsetAdjustmentBehavior = .never
        layout.heights = [100, 100]
        let cell = UICollectionView.CellRegistration<UICollectionViewCell, Int> { _, _, _ in }
        source = UICollectionViewDiffableDataSource(collectionView: view) {
            $0.dequeueConfiguredReusableCell(using: cell, for: $1, item: $2)
        }
        window.addSubview(view)
        window.isHidden = false
        surface.keepsVisibleContentInPlace = true
        var snapshot = NSDiffableDataSourceSnapshot<Int, Int>()
        snapshot.appendSections([0])
        snapshot.appendItems([0, 1])
        await source.apply(snapshot, animatingDifferences: false)
        window.layoutIfNeeded()
        firstCell = view.cellForItem(at: IndexPath(item: 0, section: 0))
        document.layout.synchronousBudget = hasTimeForLayout ? .seconds(60) : .zero
        document.update(text: text, isComplete: false)
        if hasTimeForLayout {
            await document.layout.waitForLayout()
        }
        surface.layout = document.layout
    }

    /// Shows the document in the cell of the first row, or moves both.
    ///
    /// - Parameters:
    ///   - topOfCell: The distance from the top of the content down to the cell.
    ///   - topInCell: The distance from the top of the cell down to the document.
    func showDocumentInFirstRow(topOfCell: CGFloat = 0, topInCell: CGFloat = 0) {
        firstCell?.frame.origin.y = topOfCell
        surface.frame = CGRect(x: 0, y: topInCell, width: 320, height: document.layout.height)
        if surface.superview == nil {
            firstCell?.contentView.addSubview(surface)
        }
        surface.setNeedsLayout()
        window.layoutIfNeeded()
    }

    /// Changes the document and gives its view the new height, but not its row.
    func updateDocument(_ text: String) async {
        document.update(text: text, isComplete: false)
        await layOutDocument()
    }

    /// Waits until the document has its exact height, and gives it to the view, but not to the row.
    ///
    /// - Returns: The points that the document grew.
    @discardableResult
    func layOutDocument() async -> CGFloat {
        let height = surface.frame.height
        await document.layout.waitForLayout()
        surface.frame = CGRect(x: 0, y: 0, width: 320, height: document.layout.height)
        window.layoutIfNeeded()
        return document.layout.height - height
    }

    /// Gives each row its height.
    func setHeights(_ heights: [CGFloat]) {
        layout.heights = heights
        layout.invalidateLayout()
        window.layoutIfNeeded()
    }
}

/// The order in which two documents and their rows take their new heights.
private enum GrowthOrder: CaseIterable {
    case bothAtOnce, bothRowsFirst, documentBehindTheBarTwice, documentBehindTheBarFirst
    case documentBelowTheBarFirst
}

/// A layout that puts rows of given heights below each other.
private final class RowLayout: UICollectionViewLayout {
    var heights: [CGFloat] = []

    /// The height of the content below the rows.
    var heightBelow: CGFloat = 0

    /// The height of the gap above every row but the first.
    var spacing: CGFloat = 0

    /// Whether every new size of the collection view asks for another layout pass.
    var isInvalidatedByNewSize = false

    /// The heights of all rows once the collection view has the rows that the app adds, and the distance by
    /// which the offset moves then.
    var nextRows: (heights: [CGFloat], distance: CGFloat)?

    /// The distance by which the offset moves in the current update of the collection view.
    private var distanceInUpdate: CGFloat = 0

    override func prepare() {
        super.prepare()
        if let nextRows, collectionView?.numberOfItems(inSection: 0) == nextRows.heights.count {
            heights = nextRows.heights
            distanceInUpdate = nextRows.distance
            self.nextRows = nil
        }
    }

    override func targetContentOffset(forProposedContentOffset offset: CGPoint) -> CGPoint {
        CGPoint(x: offset.x, y: offset.y + distanceInUpdate)
    }

    override func finalizeCollectionViewUpdates() {
        super.finalizeCollectionViewUpdates()
        distanceInUpdate = 0
    }

    override func shouldInvalidateLayout(forBoundsChange newBounds: CGRect) -> Bool {
        isInvalidatedByNewSize && newBounds.size != collectionView?.bounds.size
    }

    override var collectionViewContentSize: CGSize {
        CGSize(width: 320, height: top(ofRow: heights.count) + heightBelow)
    }

    /// Returns the distance from the top of the content to a row, or to its end for the number of
    /// rows.
    func top(ofRow row: Int) -> CGFloat {
        heights[..<row].reduce(0, +) + CGFloat(row) * spacing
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
