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
@Test("A reader at the last lines of a reply keeps them when its row gets buttons")
func readerAtTheEndOfAReplyKeepsItsLastLinesAboveButtons() async throws {
    let list = try await ListWithRowsAroundAReply(hasReplyBelow: true)
    await list.stream(titled(40))
    list.grow([3: 600])
    list.scrollToEnd()
    list.scrollToEnd(of: 2, showing: 20)

    list.addContentToTheRow(height: 50, isAbove: false, isCentered: true)
    #expect(abs(list.distanceFromTop(ofRow: 3) - 70) < 1)
}

@MainActor
@Test("A hidden reply in the row does not keep the reader's text from staying in place")
func hiddenReplyDoesNotHoldThePlace() async throws {
    let list = try await ListWithRowsAroundAReply(hasReplyBelow: true)
    await list.stream(titled(40))
    list.scrollToEnd()
    list.addContentToTheRow(height: 16, isAbove: true, isCentered: false)
    list.scrollToTop(of: 2)
    list.hideReplyBelowInRowOfReply()

    list.addContentToTheRow(height: 40, isAbove: true, isCentered: false)
    #expect(abs(list.distanceOfReplyFromTop - 16) < 1)
}

@MainActor
@Test("A reply stays at the top of the screen while it streams")
func replyAtTheTopStaysThereWhileItStreams() async throws {
    let list = try await ListWithRowsAroundAReply()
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
@Test("A reply stays at the top of the screen while another reply is in a cell without a row there")
func replyAtTheTopStaysThereNextToACellWithoutARow() async throws {
    let list = try await ListWithRowsAroundAReply(hasReplyBelow: true)
    await list.change { $0.layout.setStyle(styleWithSpaceAboveHeadings) }
    await list.stream(titled(40))
    list.scrollToEnd()
    list.addContentToTheRow(height: 16, isAbove: true, isCentered: false)
    list.scrollToTop(of: 2)
    list.moveReplyBelowToCellWithoutRow()

    await list.change { $0.layout.setStyle(TextSize.standard.style) }
    list.grow([1: -60], movingOffsetFor: [])
    #expect(abs(list.distanceFromTop(ofRow: 2)) < 1)
}

@MainActor
@Test("A reply stays at the top of the screen as it gets shorter and then the row above it does")
func replyAtTheTopStaysThereWhenItAndTheRowAboveGetShorter() async throws {
    let list = try await ListWithRowsAroundAReply()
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
@Test("A reply stays at the top of the screen as it gets its last text and buttons at once")
func replyAtTheTopStaysThereWhenItGetsTextAndButtons() async throws {
    let list = try await ListWithRowsAroundAReply()
    await list.stream(titled(40))
    list.scrollToEnd()
    list.addContentToTheRow(height: 16, isAbove: true, isCentered: false)
    list.scrollToTop(of: 2)

    await list.layOut { $0.update(text: titled(44), isComplete: true) }
    list.resizeReplyView()
    list.addContentToTheRow(height: 50, isAbove: false, isCentered: false)
    #expect(abs(list.distanceFromTop(ofRow: 2)) < 1)
}

@MainActor
@Test("A reply that got shorter stays at the top of the screen as it ends and gets buttons")
func replyThatGotShorterStaysAtTheTopWhenItGetsButtons() async throws {
    let list = try await ListWithRowsAroundAReply()
    await list.change { $0.layout.setStyle(styleWithSpaceAboveHeadings) }
    await list.stream(titled(40))
    list.scrollToEnd()
    list.addContentToTheRow(height: 16, isAbove: true, isCentered: false)
    list.scrollToTop(of: 2)
    await list.change { $0.layout.setStyle(TextSize.standard.style) }

    await list.layOut { $0.update(text: titled(40), isComplete: true) }
    list.addContentToTheRow(height: 50, isAbove: false, isCentered: true)
    #expect(abs(list.distanceFromTop(ofRow: 2)) < 1)
}

@MainActor
@Test("A reader in the second of two replies in a row keeps their text when both grow above it")
func readerInsideTheSecondOfTwoRepliesInARowKeepsTheirText() async throws {
    let list = try await ListWithRowsAroundAReply(hasReplyBelow: true)
    await list.stream(titled(40))
    list.scrollToEnd()
    list.moveReplyBelowIntoRowOfReply()
    list.view.contentOffset.y -= 300
    list.view.layoutIfNeeded()
    let offset = list.view.contentOffset.y

    var style = TextSize.standard.style
    style.headingPadding[0].top += 40
    await list.growBothRepliesOfRow { $0.layout.setStyle(style) }
    #expect(abs(list.view.contentOffset.y - offset - 80) < 1)
}

@MainActor
@Test("A reader in the first of two replies in a row keeps their text while the cell centers both")
func readerInsideTheFirstOfTwoCenteredRepliesKeepsTheirText() async throws {
    let list = try await ListWithRowsAroundAReply(hasReplyBelow: true)
    await list.stream(titled(40))
    list.scrollToEnd()
    await list.layOutReplyBelow { $0.update(text: titled(40), isComplete: true) }
    list.moveReplyBelowIntoRowOfReply()
    list.scrollToTop(of: 2)
    list.view.contentOffset.y += 300
    list.view.layoutIfNeeded()
    let offset = list.view.contentOffset.y

    for count in 41...43 {
        await list.layOut { $0.update(text: titled(count), isComplete: false) }
        list.resizeSecondReplyOfRowInCenter()
        #expect(abs(list.view.contentOffset.y - offset) < 1)
    }
}

@MainActor
@Test(
    "A reply stays below a bar when UIKit moves the offset for both or one of two changed rows",
    arguments: [[2, 3], [2]] as [Set<Int>]
)
func replyBelowABarStaysThereWhenTwoRowsChange(rowsThatMoveOffset: Set<Int>) async throws {
    let list = try await ListWithRowsAroundAReply(hasReplyBelow: true)
    var style = TextSize.standard.style
    style.headingPadding[0].top += 40
    await list.change { $0.layout.setStyle(style) }
    await list.stream(titled(40))
    list.grow([3: 600])
    list.view.contentInset.top = 80
    list.scrollToEnd(of: 2, showing: 100)
    list.scrollToEnd(of: 2, showing: 80)
    await list.layOutReplyBelow { $0.layout.setStyle(style) }
    list.resizeBothReplies()

    await list.layOut { $0.layout.setStyle(TextSize.standard.style) }
    await list.layOutReplyBelow { $0.layout.setStyle(TextSize.standard.style) }
    list.resizeBothReplies(alongWith: [1: -60], movingOffsetFor: rowsThatMoveOffset)
    #expect(abs(list.distanceFromTop(ofRow: 3) - 80) < 1)
}

@MainActor
@Test(
    "A reply stays below a bar when it and a reply behind the bar grow",
    arguments: GrowthOrder.allCases,
    [false, true]
)
private func replyBelowABarStaysThereWhenAReplyBehindItGrowsToo(
    order: GrowthOrder,
    growsBehindTheBar: Bool
) async throws {
    let list = try await ListWithRowsAroundAReply(hasReplyBelow: true)
    await list.stream(titled(40))
    list.grow([3: 600])
    list.view.contentInset.top = 80
    list.scrollToEnd(of: 2, showing: 100)
    list.scrollToEnd(of: 2, showing: 80)

    var style = TextSize.standard.style
    style.headingPadding[0].top += 40
    await list.layOut {
        if growsBehindTheBar {
            $0.update(text: titled(41), isComplete: false)
        } else {
            $0.layout.setStyle(style)
        }
    }
    await list.layOutReplyBelow { $0.layout.setStyle(style) }
    switch order {
    case .bothAtOnce, .bothRowsFirst:
        list.resizeBothReplies(rowsMoveFirst: order == .bothRowsFirst)
    case .replyBehindTheBarTwice:
        list.resizeReplyView()
        await list.layOut { $0.update(text: titled(43), isComplete: false) }
        list.resizeBothReplies()
    case .replyBehindTheBarFirst:
        list.resizeReply()
        #expect(abs(list.distanceFromTop(ofRow: 3) - 80) < 1)
        list.resizeReplyBelow()
    case .replyBelowTheBarFirst:
        list.resizeReplyBelow()
        #expect(abs(list.distanceFromTop(ofRow: 3) - 80) < 1)
        list.resizeReply()
    }
    #expect(abs(list.distanceFromTop(ofRow: 3) - 80) < 1)
}

@MainActor
@Test(
    "A reader at the last lines of a reply keeps them when it and the next reply grow",
    arguments: [false, true]
)
func readerAtTheEndOfAReplyKeepsItsLastLines(rowsMoveFirst: Bool) async throws {
    let list = try await ListWithRowsAroundAReply(hasReplyBelow: true)
    await list.stream(titled(40))
    list.grow([3: 600])
    list.view.contentInset.top = 80
    list.scrollToEnd(of: 2, showing: 120)
    list.scrollToEnd(of: 2, showing: 100)
    let height = list.heightOfReply

    var style = TextSize.standard.style
    style.headingPadding[0].top += 40
    await list.layOut {
        $0.layout.setStyle(style)
        $0.update(text: titled(41), isComplete: false)
    }
    await list.layOutReplyBelow { $0.layout.setStyle(style) }
    list.resizeBothReplies(rowsMoveFirst: rowsMoveFirst)
    let addedText = list.heightOfReply - height - 40
    #expect(addedText > 0)
    #expect(abs(list.distanceFromTop(ofRow: 3) - 100 - addedText) < 1)
}

@MainActor
@Test("A reply stays below a bar after a reply behind the bar grew and its row lost other content")
func replyBelowABarStaysThereAfterTheRowBehindItGrewAndShrank() async throws {
    let list = try await ListWithRowsAroundAReply(hasReplyBelow: true)
    await list.stream(titled(40))
    await list.layOutReplyBelow { $0.layout.setStyle(styleWithSpaceAboveHeadings) }
    list.grow([3: 600])
    list.view.contentInset.top = 80
    list.scrollToEnd(of: 2, showing: 100)
    list.addContentToTheRow(height: 100, isAbove: false, isCentered: false)
    let height = list.heightOfReply
    await list.stream(titled(42))
    list.addContentToTheRow(height: height - list.heightOfReply, isAbove: false, isCentered: false)
    list.scrollToEnd(of: 2, showing: 100)
    list.scrollToEnd(of: 2, showing: 80)

    await list.layOutReplyBelow { $0.layout.setStyle(TextSize.standard.style) }
    list.resizeReplyBelow()
    #expect(abs(list.distanceFromTop(ofRow: 3) - 80) < 1)
}

@MainActor
@Test("A reader inside a reply keeps their text when it changes again before its row has grown")
func readerInsideAReplyThatChangesBeforeItsRowGrowsKeepsTheirText() async throws {
    let list = try await ListWithRowsAroundAReply()
    await list.stream(titled(40))
    list.scrollToEnd()
    list.view.contentOffset.y -= 300
    list.view.layoutIfNeeded()
    let offset = list.view.contentOffset.y

    let height = list.heightOfReply
    await list.layOut { $0.update(text: titled(44), isComplete: false) }
    list.resizeReplyView()
    var style = TextSize.standard.style
    style.headingPadding[0].top += 40
    await list.layOut { $0.layout.setStyle(style) }
    list.grow([2: list.heightOfReply - height])
    list.resizeReply()
    #expect(abs(list.view.contentOffset.y - offset - 40) < 1)
}

@MainActor
@Test("A reader stays in place when the reply they read goes to a cell without a row")
func readerStaysWhenTheirReplyGoesToACellWithoutARow() async throws {
    let list = try await ListWithRowsAroundAReply()
    await list.change { $0.layout.setStyle(styleWithSpaceAboveHeadings) }
    await list.stream(titled(40))
    list.scrollToEnd()
    list.view.contentOffset.y -= 300
    list.view.layoutIfNeeded()
    await list.change { $0.layout.setStyle(TextSize.standard.style) }
    let offset = list.view.contentOffset.y

    list.moveReplyToCellWithoutRow()
    list.moveReplyView(by: 30)
    #expect(list.view.contentOffset.y == offset)
}

@MainActor
@Test("A scroll by the app stays when a reply grows by the same distance before the next layout")
func scrollByTheAppStaysWhenAReplyGrowsByItsDistance() async throws {
    let list = try await ListWithRowsAroundAReply()
    await list.stream(titled(40))
    list.scrollToEnd()
    list.view.contentOffset.y -= 300
    list.view.layoutIfNeeded()
    let end = list.end
    await list.stream(titled(41))
    let growth = list.end - end

    await list.layOut { $0.update(text: titled(42), isComplete: false) }
    let offset = list.view.contentOffset.y + growth
    list.view.contentOffset.y = offset
    list.resizeReply()
    #expect(abs(list.view.contentOffset.y - offset) < 1)
}

@MainActor
@Test(
    "A reader inside a reply stays there when another view shows the start of the same reply",
    arguments: [false, true]
)
func readerInsideAReplyThatAnotherViewShowsStays(rowAboveGrows: Bool) async throws {
    let list = try await ListWithReply()
    await list.change { $0.layout.setStyle(styleWithSpaceAboveHeadings) }
    list.view.contentOffset.y = list.end / 2
    await list.change { $0.layout.setStyle(TextSize.standard.style) }
    let offset = list.view.contentOffset.y

    list.showReplyInAnotherView()
    if rowAboveGrows {
        list.growAboveTheReply()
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
    "The row above a reply that grows stays off the screen while the cell centers the reply",
    arguments: [false, true]
)
func rowAboveAGrowingReplyStaysOffTheScreen(getsShorterFirst: Bool) async throws {
    let list = try await ListWithRowsAroundAReply()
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

    await list.layOut { $0.update(text: titled(48), isComplete: false) }
    list.resizeReplyViewInCenter()
    #expect(abs(list.distanceFromTop(ofRow: 2) + 12) < 1)
    list.resizeReplyRow()
    #expect(abs(list.distanceFromTop(ofRow: 2) + 12) < 1)
}

@MainActor
@Test("A reader at the buttons of a reply keeps them and the next reply when the first one grows")
func readerBetweenTwoRepliesKeepsTheirPlace() async throws {
    let list = try await ListWithRowsAroundAReply(hasReplyBelow: true)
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
@Test("A reader inside a reply that starts over stays at their offset when the row above it grows")
func readerInsideAReplyThatStartsOverKeepsTheirOffset() async throws {
    let list = try await ListWithRowsAroundAReply()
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

@MainActor
@Test("A reply in a cell that a collection view has no row for yet does not move the reader")
func replyInACellWithoutARowKeepsTheOffset() async throws {
    let list = try await ListWithReply()
    list.view.contentOffset.y = list.end / 2
    let offset = list.view.contentOffset.y

    list.moveReplyToCellWithoutRow()
    var style = TextSize.standard.style
    style.headingPadding[0].top += 40
    await list.changeView { $0.layout.setStyle(style) }
    list.view.layoutIfNeeded()
    #expect(list.view.contentOffset.y == offset)
}

@MainActor
@Test(
    "A reader keeps the text below a bar when a reply that ends behind the bar gets buttons",
    arguments: [false, true]
)
func readerBelowABarKeepsTheirTextWhenAReplyBehindItGetsButtons(growsBefore: Bool) async throws {
    let list = try await ListWithRowsAroundAReply()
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
    "A reader follows the end of a list that puts its offset back before a row takes its height",
    arguments: [false, true]
)
func readerFollowsAListThatPutsItsOffsetBack(rowMovesFirst: Bool) async throws {
    let list = try await ListWithRowsAroundAReply()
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

@MainActor
@Test("A reader follows the end of a list that puts its offset back at the same height again")
func readerFollowsAListThatPutsItsOffsetBackAgain() async throws {
    let list = try await ListWithRowsAroundAReply()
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

@MainActor
@Test("A reader stays at the end when a list undoes a scroll by a height that its content loses")
func readerStaysAtTheEndOfAListThatUndoesAScroll() async throws {
    let list = try await ListWithRowsAroundAReply()
    list.scrollToEnd()
    let offset = list.view.contentOffset.y
    await list.stream(titled(9))
    let growth = list.view.contentOffset.y - offset
    try #require(growth > 0)

    list.view.contentOffset.y = offset
    list.grow([3: -growth])
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
    await list.stream(titled(10))
    #expect(abs(list.view.contentOffset.y - list.end) < 1)
}

@MainActor
@Test(
    "An app can scroll back at once by the height that a reply gained",
    arguments: [8, 40],
    [false, true]
)
func appScrollsBackByTheGrowthOfAReply(paragraphs: Int, rowMovesFirst: Bool) async throws {
    let list = try await ListWithRowsAroundAReply()
    await list.stream(titled(paragraphs))
    list.scrollToEnd()
    let offset = list.view.contentOffset.y
    await list.layOut { $0.update(text: titled(paragraphs + 1), isComplete: false) }
    list.resizeReply(rowMovesFirst: rowMovesFirst)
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
@Test("A reader at the end follows rows that change height again while a list takes a new width")
func readerAtTheEndFollowsRowsAtANewWidth() async throws {
    let list = try await ListWithRowsAroundAReply()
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

/// A collection view whose only row holds a streaming document and gets the document's height after
/// each change.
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

    /// Changes the document and gives its row the new height.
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

    /// Changes the document and gives its view the new height, but not its row.
    func changeView(_ update: (ReplyDocument) -> Void) async {
        update(document)
        await document.layout.laidOut()
        surface.frame.size.height = document.layout.height
    }

    /// Shows the start of the document in a second view over the collection view, as a screen that
    /// opens one document does.
    func showReplyInAnotherView() {
        let scrollView = UIScrollView(frame: view.frame)
        let surface = MarkdownSurfaceView(frame: surface.bounds)
        surface.reply = document.layout
        scrollView.addSubview(surface)
        window.addSubview(scrollView)
        window.layoutIfNeeded()
    }

    /// Moves the document to a cell that has no row, as one has none while UIKit prepares it.
    func moveReplyToCellWithoutRow() {
        let cell = UICollectionViewCell(frame: CGRect(origin: .zero, size: layout.itemSize))
        view.addSubview(cell)
        cell.contentView.addSubview(surface)
        window.layoutIfNeeded()
    }

    /// Gives the collection view, its row and the document another width.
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

/// A collection view with a streaming document in row 2, whose other rows are empty.
///
/// At its end, row 0 lies above the screen, row 1 at its top edge, and row 3 below the document.
/// Row 3 can hold another document.
@MainActor
private final class ListWithRowsAroundAReply {
    let view: UICollectionView
    private let layout = RowLayout()
    private let surface = MarkdownSurfaceView()
    private let surfaceBelow = MarkdownSurfaceView()
    private let window: UIWindow
    private let document = ReplyDocument(width: 320, style: TextSize.standard.style)
    private let documentBelow = ReplyDocument(width: 320, style: TextSize.standard.style)
    private let source: UICollectionViewDiffableDataSource<Int, Int>

    /// The height of the other content in the row of the document.
    private var heightAroundReply: CGFloat = 0

    /// The top of the document in its row once the row has taken its height.
    private var topOfReply: CGFloat = 0

    /// Whether the collection view undoes its own move for new heights before the cells take them, as
    /// that of a SwiftUI `List` can.
    var putsOffsetBack = false

    /// How often the collection view has undone its own move.
    private(set) var undoneMoves = 0
    private var offsetToRestore: CGFloat?
    private var contentSizeObservation: NSKeyValueObservation?

    init(hasReplyBelow: Bool = false) async throws {
        window = try makeWindow()
        view = UICollectionView(
            frame: CGRect(x: 0, y: 0, width: 320, height: 480),
            collectionViewLayout: layout
        )
        view.contentInsetAdjustmentBehavior = .never
        surface.keepsVisibleContentInPlace = true
        surface.reply = document.layout
        surfaceBelow.keepsVisibleContentInPlace = true
        surfaceBelow.reply = documentBelow.layout
        let cell = UICollectionView.CellRegistration<UICollectionViewCell, Int> {
            [surface, surfaceBelow, documentBelow] cell, _, row in
            if row == 2 {
                surface.frame = cell.contentView.bounds
                cell.contentView.addSubview(surface)
            } else if row == 3, hasReplyBelow {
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
        await document.layout.laidOut()
        await documentBelow.layout.laidOut()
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
            cell?.frame.height != layout.heights[2]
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

    /// The height of the view of the document.
    var heightOfReply: CGFloat {
        surface.frame.height
    }

    /// The distance of the text of the document from the top of the screen.
    var distanceOfReplyFromTop: CGFloat {
        surface.convert(CGPoint.zero, to: view).y - view.contentOffset.y
    }

    /// Gives the collection view and the document another width and leaves the rows at their
    /// heights.
    func setWidth(_ width: CGFloat) {
        view.frame.size.width = width
        surface.frame.size.width = width
        window.layoutIfNeeded()
    }

    /// Changes the heights of rows by the given points as UIKit does for rows that size themselves.
    ///
    /// UIKit first moves the offset by the growth of the rows that begin at or above the top of the
    /// visible area. It does not move it for a row above that comes on screen only while other rows
    /// take their heights.
    func grow(_ growth: [Int: CGFloat], movingOffsetFor rows: Set<Int> = [0, 1, 2, 3]) {
        let context = UICollectionViewLayoutInvalidationContext()
        let top = view.contentOffset.y + view.contentInset.top
        context.contentOffsetAdjustment.y =
            growth
            .filter { rows.contains($0.key) && layout.top(ofRow: $0.key) <= top }
            .reduce(0) { $0 + $1.value }
        for (row, points) in growth {
            layout.heights[row] += points
        }
        offsetToRestore = putsOffsetBack ? view.contentOffset.y : nil
        layout.invalidateLayout(with: context)
        window.layoutIfNeeded()
    }

    /// Changes the text of the document and gives its view and its row the new height.
    func stream(_ text: String) async {
        await change { $0.update(text: text, isComplete: false) }
    }

    /// Changes the document and gives its view and its row the new height.
    func change(_ update: (ReplyDocument) -> Void, rowMovesFirst: Bool = false) async {
        await layOut(update)
        resizeReply(rowMovesFirst: rowMovesFirst)
    }

    /// Changes the document and waits for its layout, but leaves its view and its row as they are.
    func layOut(_ update: (ReplyDocument) -> Void) async {
        update(document)
        await document.layout.laidOut()
    }

    /// Gives the view of the document the height of its layout, and then its row.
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

    /// Gives the view of the document the height of its layout, but not its row.
    func resizeReplyView() {
        surface.frame.size.height = document.layout.height
        surface.layoutIfNeeded()
    }

    /// Gives the view of the document the height of its layout, but not its row, and centers it as
    /// a cell with a hosting configuration does until the row takes the height.
    func resizeReplyViewInCenter() {
        surface.frame.origin.y -= (document.layout.height - surface.frame.height) / 2
        resizeReplyView()
    }

    /// Makes the row of the document taller for other content below or above the document, such as
    /// a row of buttons.
    ///
    /// A cell with a hosting configuration centers the taller content until it takes the new height
    /// itself.
    func addContentToTheRow(height: CGFloat, isAbove: Bool, isCentered: Bool) {
        topOfReply += isAbove ? height : 0
        heightAroundReply += height
        surface.frame.origin.y = isCentered ? topOfReply - height / 2 : topOfReply
        surface.setNeedsLayout()
        surface.layoutIfNeeded()
        resizeReplyRow()
    }

    /// Moves the document below to a cell without a row at the top of the screen.
    func moveReplyBelowToCellWithoutRow() {
        move(surfaceBelow, toCellWithoutRowAt: view.contentOffset.y, height: 200)
    }

    /// Moves the document to a cell in the same place that has no row, as one has none while UIKit
    /// prepares it.
    func moveReplyToCellWithoutRow() {
        move(surface, toCellWithoutRowAt: layout.top(ofRow: 2), height: layout.heights[2])
    }

    /// Moves the document below into the row of the document, above it.
    func moveReplyBelowIntoRowOfReply() {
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
    func hideReplyBelowInRowOfReply() {
        surfaceBelow.frame.origin.y = 0
        surface.superview?.addSubview(surfaceBelow)
        window.layoutIfNeeded()
        surfaceBelow.isHidden = true
    }

    /// Changes the document in row 3 and waits for its layout, but leaves its view and its row as
    /// they are.
    func layOutReplyBelow(_ update: (ReplyDocument) -> Void) async {
        update(documentBelow)
        await documentBelow.layout.laidOut()
    }

    /// Gives the view of the document in row 3 the height of its layout, and then its row.
    func resizeReplyBelow() {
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
    func resizeBothReplies(
        alongWith otherGrowth: [Int: CGFloat] = [:],
        movingOffsetFor rows: Set<Int> = [2, 3],
        rowsMoveFirst: Bool = false
    ) {
        let growthBelow = documentBelow.layout.height - surfaceBelow.frame.height
        let growthOfReply = document.layout.height + heightAroundReply - layout.heights[2]
        var growth = otherGrowth
        growth[2] = growthOfReply
        growth[3] = growthBelow
        surface.frame.size.height = document.layout.height
        surface.frame.origin.y = topOfReply - growthOfReply / 2
        surfaceBelow.frame.size.height += growthBelow
        surfaceBelow.frame.origin.y = -growthBelow / 2
        if !rowsMoveFirst {
            surface.layoutIfNeeded()
            surfaceBelow.layoutIfNeeded()
        }
        grow(growth, movingOffsetFor: rows)
        surface.frame.origin.y = topOfReply
        surface.setNeedsLayout()
        surfaceBelow.frame.origin.y = 0
        surfaceBelow.setNeedsLayout()
        window.layoutIfNeeded()
    }

    /// Changes both documents of the row in the same way and gives their views and the row the new
    /// heights.
    func growBothRepliesOfRow(_ update: (ReplyDocument) -> Void) async {
        update(documentBelow)
        await documentBelow.layout.laidOut()
        await layOut(update)
        let growth = documentBelow.layout.height - surfaceBelow.frame.height
        surfaceBelow.frame.size.height += growth
        surfaceBelow.layoutIfNeeded()
        surface.frame.origin.y += growth
        topOfReply += growth
        heightAroundReply += growth
        resizeReply()
    }

    /// Gives the second document of the row and then the row the new height.
    ///
    /// The cell centers both documents until the row takes it.
    func resizeSecondReplyOfRowInCenter() {
        surfaceBelow.frame.origin.y -= (document.layout.height - surface.frame.height) / 2
        surfaceBelow.setNeedsLayout()
        resizeReplyViewInCenter()
        resizeReplyRow()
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
    func moveReplyView(by distance: CGFloat) {
        surface.frame.origin.y += distance
        surface.setNeedsLayout()
        surface.layoutIfNeeded()
        window.layoutIfNeeded()
    }

    /// Gives the row of the document the height of its layout and of the other content.
    func resizeReplyRow() {
        grow([2: document.layout.height + heightAroundReply - layout.heights[2]])
        surface.frame.origin.y = topOfReply
        surface.setNeedsLayout()
        window.layoutIfNeeded()
    }
}

/// The order in which two documents and their rows take their new heights.
private enum GrowthOrder: CaseIterable {
    case bothAtOnce, bothRowsFirst, replyBehindTheBarTwice, replyBehindTheBarFirst
    case replyBelowTheBarFirst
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
