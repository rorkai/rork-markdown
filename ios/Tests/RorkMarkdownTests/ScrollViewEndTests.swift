import SwiftUI
import Testing
import UIKit

@_spi(TextEngine) @testable import RorkMarkdown
@testable import RorkMarkdownScrollView

@MainActor
@Suite("The end of the content in a scroll view of its own")
struct ScrollViewEndTests {
    @Test("New text at the end glides in evenly and stops at the end")
    func contentGlidesToTheEnd() async throws {
        let screen = try await makeScreen()
        try await screen.append(5, to: 8)
        let growth = screen.restBelow
        try #require(growth > 100 && growth < 1_000)
        var moves: [CGFloat] = []
        while screen.frames.isWaiting, moves.count < 600 {
            let rest = screen.restBelow
            screen.frames.show()
            moves.append(rest - screen.restBelow)
        }
        #expect(abs(screen.restBelow) < 0.5)
        #expect(moves.allSatisfy { $0 >= 0 })
        let changes = zip(moves.dropFirst(), moves).map { abs($0 - $1) }
        #expect(try #require(changes.max()) < growth / 40)
        #expect(moves.count > 20)
    }

    @Test("A layout pass between two frames does not move the content")
    func passBetweenFramesTakesNoTime() async throws {
        let screen = try await makeScreen()
        try await screen.append(5, to: 8)
        for _ in 0..<10 {
            screen.frames.show()
        }
        let offset = screen.list.contentOffset.y
        screen.frames.time += 0.01
        screen.list.setNeedsLayout()
        screen.window.layoutIfNeeded()
        #expect(screen.list.contentOffset.y == offset)
    }

    @Test("The content goes to the end at once without motion")
    func contentGoesToTheEndAtOnce() async throws {
        let screen = try await makeScreen()
        screen.list.reducesMotion = { true }
        try await screen.append(5, to: 8)
        #expect(abs(screen.restBelow) < 0.5)
    }

    @Test("A turn while the content glides takes the reader to the end at once")
    func turnEndsTheGlide() async throws {
        let screen = try await makeScreen()
        try await screen.append(5, to: 8)
        screen.frames.show()
        try #require(screen.restBelow > 10)
        screen.list.frame.size = CGSize(width: 360, height: 300)
        screen.window.layoutIfNeeded()
        #expect(abs(screen.restBelow) < 0.5)
    }

    @Test("A finger stops the content, which goes on to the end once it lifts")
    func fingerStopsTheContent() async throws {
        let screen = try await makeScreen()
        try await screen.append(5, to: 8)
        for _ in 0..<10 {
            screen.frames.show()
        }
        let offset = screen.list.contentOffset.y
        try screen.touch { recognizer, finger in
            recognizer.touchesBegan([finger], with: UIEvent())
        }
        try await screen.append(1, to: 8)
        screen.frames.showAll()
        #expect(screen.restBelow > 10)
        #expect(screen.list.contentOffset.y == offset)
        try screen.touch { recognizer, finger in
            recognizer.touchesEnded([finger], with: UIEvent())
        }
        screen.window.layoutIfNeeded()
        screen.frames.showAll()
        #expect(abs(screen.restBelow) < 0.5)
    }

    @Test("After a touch, new text moves the reader, and a finished row does not")
    func touchComesBeforeOtherContent() async throws {
        let screen = try await makeScreen()
        try screen.touch { recognizer, finger in
            recognizer.touchesBegan([finger], with: UIEvent())
            recognizer.touchesEnded([finger], with: UIEvent())
        }
        try await screen.append(2, to: 8)
        screen.frames.showAll()
        #expect(abs(screen.restBelow) < 0.5)
        try screen.touch { recognizer, finger in
            recognizer.touchesBegan([finger], with: UIEvent())
            recognizer.touchesEnded([finger], with: UIEvent())
        }
        screen.list.apply((1...8).map { screen.item($0) } + [screen.item(9, isComplete: true)])
        await screen.settle()
        #expect(screen.restBelow > 100)
    }

    @Test("More text in a finished document moves the reader, also after a touch")
    func documentOpensAgain() async throws {
        let screen = try await makeScreen(isComplete: true)
        try screen.touch { recognizer, finger in
            recognizer.touchesBegan([finger], with: UIEvent())
            recognizer.touchesEnded([finger], with: UIEvent())
        }
        try await screen.append(4, to: 8)
        await screen.settle()
        #expect(abs(screen.restBelow) < 0.5)
    }

    @Test("A row below a document that ends without any text moves the reader")
    func emptyDocumentEnds() async throws {
        let screen = try await makeScreen(isComplete: true)
        let items = (1...8).map { screen.item($0) } + [screen.item(9, text: "")]
        screen.list.apply(items)
        await screen.settle()
        try screen.touch { recognizer, finger in
            recognizer.touchesBegan([finger], with: UIEvent())
            recognizer.touchesEnded([finger], with: UIEvent())
        }
        screen.documents[9]?.isComplete = true
        screen.list.apply(items + [screen.item(10, isComplete: true)])
        await screen.settle()
        #expect(abs(screen.restBelow) < 0.5)
    }

    @Test("New text glides in after rows at the end went away")
    func textComesInAfterRowsWentAway() async throws {
        let screen = try await makeScreen()
        screen.show(Array(1...7))
        await screen.settle()
        let offset = screen.list.contentOffset.y
        try #require(abs(screen.restBelow) < 0.5)
        try await screen.append(3, to: 7)
        #expect(screen.list.contentOffset.y - offset < 5)
        screen.frames.showAll()
        #expect(abs(screen.restBelow) < 0.5)
    }

    @Test("Text below the screen brings back a reader whom only the size took to the end")
    func textBelowTheScreenGrows() async throws {
        let screen = try await makeScreen(isComplete: true)
        let last = screen.item(9, text: "One more line.")
        screen.list.apply((1...8).map { screen.item($0) } + [last])
        await screen.settle()
        screen.scroll(to: screen.list.contentOffset.y - 200)
        let offset = screen.list.contentOffset.y
        for height in [900, 600] as [CGFloat] {
            screen.list.frame.size.height = height
            screen.window.layoutIfNeeded()
            screen.frames.showAll()
        }
        try #require(screen.list.contentOffset.y == offset)
        try await screen.append(1, to: 9)
        screen.frames.showAll()
        #expect(abs(screen.restBelow) < 0.5)
    }

    /// What the app does with the last row before it scrolls to the end.
    enum LastRow: CaseIterable {
        case comesIn, comesInBeforeTheScroll, replacesADocument
    }

    @Test(
        "A scroll to the end shows all of a last row that is higher than its estimate",
        arguments: LastRow.allCases
    )
    func scrollToAnEstimatedEnd(row: LastRow) async throws {
        let screen = try await makeScreen()
        let content = UIHostingConfiguration { Color.orange.frame(height: 240) }.margins(.all, 0)
        let last = MarkdownScrollView.Item(id: 9, view: content, estimatedHeight: 40)
        let others = (1...8).map { screen.item($0) }
        if row != .comesInBeforeTheScroll {
            screen.scroll(to: 0)
        }
        if row == .replacesADocument {
            screen.list.apply(others + [screen.item(9)])
            await screen.settle()
        }
        try screen.touch { recognizer, finger in
            recognizer.touchesBegan([finger], with: UIEvent())
            recognizer.touchesEnded([finger], with: UIEvent())
        }
        screen.list.apply(others + [last])
        if row != .comesInBeforeTheScroll {
            await screen.settle()
        }
        screen.scroll(to: screen.list.contentSize.height - 600)
        #expect(screen.list.heights.last == 240)
        #expect(abs(screen.restBelow) < 0.5)
    }

    @Test(
        "A scroll of the app wins over the way to the end in its frame",
        arguments: [false, true]
    )
    func appScrollsOnTheWayToTheEnd(reducesMotion: Bool) async throws {
        let screen = try await makeScreen()
        try await screen.append(5, to: 8)
        screen.list.reducesMotion = { reducesMotion }
        let offset = screen.list.contentOffset.y + 40
        screen.scroll(to: offset)
        #expect(screen.list.contentOffset.y == offset)
        screen.frames.showAll()
        #expect(abs(screen.restBelow) < 0.5)
    }

    @Test("An open row without text moves the reader, and so does its first text after a touch")
    func emptyRowComesIn() async throws {
        let screen = try await makeScreen(isComplete: true)
        let margins = NSDirectionalEdgeInsets(top: 60, leading: 0, bottom: 60, trailing: 0)
        let row = screen.item(9, text: "", margins: margins)
        screen.list.apply((1...8).map { screen.item($0) } + [row])
        await screen.settle()
        #expect(abs(screen.restBelow) < 0.5)
        try screen.touch { recognizer, finger in
            recognizer.touchesBegan([finger], with: UIEvent())
            recognizer.touchesEnded([finger], with: UIEvent())
        }
        screen.documents[9]?.append(ListScreen.text(9))
        await screen.settle()
        #expect(abs(screen.restBelow) < 0.5)
    }

    @Test("A list that follows the end asks for no frames at a width of zero")
    func collapsedListIsIdle() async throws {
        let screen = try await makeScreen()
        screen.list.frame.size.width = 0
        screen.window.layoutIfNeeded()
        screen.frames.showAll()
        screen.list.frame.size.width = 360
        await screen.settle()
        #expect(abs(screen.restBelow) < 0.5)
    }

    @Test("Selected text stays in place, and the reader follows the end again after a scroll there")
    func selectionHoldsTheText() async throws {
        let screen = try await makeScreen()
        screen.list.isSelectable = true
        let point = CGPoint(x: 20, y: screen.list.contentOffset.y + 300)
        let start = try #require(screen.list.closestPosition(to: point))
        let end = try #require(screen.list.position(from: start, offset: 20))
        screen.list.selectedTextRange = screen.list.textRange(from: start, to: end)
        let offset = screen.list.contentOffset.y
        try await screen.append(5, to: 8)
        screen.frames.showAll()
        #expect(screen.list.contentOffset.y == offset)
        screen.list.selectedTextRange = nil
        try await screen.append(1, to: 8)
        screen.frames.showAll()
        #expect(screen.list.contentOffset.y == offset)
        screen.scroll(to: screen.list.contentSize.height - 600)
        try await screen.append(1, to: 8)
        screen.frames.showAll()
        #expect(abs(screen.restBelow) < 0.5)
    }

    @Test(
        "A finished row at the end moves the reader only after text has grown",
        arguments: [false, true]
    )
    func finishedRowComesIn(afterText: Bool) async throws {
        let screen = try await makeScreen(isComplete: true)
        var items = (1...8).map { screen.item($0) }
        if afterText {
            items.append(screen.item(9, isComplete: false))
            screen.list.apply(items)
            await screen.settle()
            try #require(abs(screen.restBelow) < 0.5)
        }
        items.append(screen.item(10, isComplete: true))
        screen.list.apply(items)
        await screen.settle()
        #expect((screen.restBelow < 0.5) == afterText)
    }

    @Test(
        "Another text in a document ends the following only if the reader reads that document",
        arguments: [false, true],
        [false, true]
    )
    func anotherTextComesIn(atTheTop: Bool, isComplete: Bool) async throws {
        let screen = try await makeScreen(isComplete: isComplete)
        let items = screen.list.visibleItems.compactMap { $0.id.base as? Int }
        try #require(items.count > 1)
        let id = try #require(atTheTop ? items.first : items.last)
        let text = ListScreen.text(80, paragraphs: 30)
        screen.documents[id]?.update(text: text, isComplete: isComplete)
        await screen.settle()
        #expect((screen.restBelow > 100) == atTheTop)
    }

    @Test("A long finished row that the parser reads off the main actor does not move the reader")
    func longFinishedRowComesIn() async throws {
        let screen = try await makeScreen(isComplete: true)
        let offset = screen.list.contentOffset.y
        let long = ListScreen.text(9, paragraphs: 800)
        try #require(long.utf8.count > 40_960)
        let row = screen.item(9, text: long, isComplete: true)
        screen.list.apply((1...8).map { screen.item($0) } + [row])
        await screen.settle()
        #expect(screen.restBelow > 1_000)
        #expect(screen.list.contentOffset.y == offset)
    }

    /// Returns a screen with eight documents whose reader has scrolled to the end.
    private func makeScreen(isComplete: Bool = false) async throws -> ListScreen {
        let screen = try ListScreen([])
        screen.show(Array(1...8), isComplete: isComplete)
        await screen.settle()
        screen.scroll(to: screen.list.contentSize.height - 600)
        await screen.settle()
        screen.scroll(to: screen.list.contentSize.height - 600)
        #expect(abs(screen.restBelow) < 0.5)
        return screen
    }
}

extension ListScreen {
    /// Hands a finger to the recognizer that tells the list of touches.
    fileprivate func touch(_ change: (TouchDownRecognizer, UITouch) -> Void) throws {
        let recognizers = list.gestureRecognizers ?? []
        let recognizer = recognizers.compactMap { $0 as? TouchDownRecognizer }.first
        change(try #require(recognizer), UITouch())
    }

    /// Adds paragraphs to a document and waits for their heights, without a frame.
    fileprivate func append(_ paragraphs: Int, to id: Int) async throws {
        let document = try #require(documents[id])
        document.append("\n\n" + Self.text(id, paragraphs: paragraphs))
        await document.storage?.layout.waitForLayout()
        window.layoutIfNeeded()
    }
}
