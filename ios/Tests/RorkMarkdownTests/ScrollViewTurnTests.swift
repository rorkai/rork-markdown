import SwiftUI
import Testing
import UIKit

@testable import RorkMarkdown
@testable import RorkMarkdownScrollView

/// What a reader sees while a ``MarkdownScrollView`` takes another size in an animation.
@MainActor
struct ScrollViewTurnTests {
    @Test(
        "A turn leaves the first line on the screen where it is, from the first frame on",
        arguments: [300, 700, 1_100, 1_500],
        [false, true]
    )
    func turnKeepsTheFirstLine(place: CGFloat, isWide: Bool) async throws {
        let screen = try await TurningList(isWide: isWide)
        try await screen.scroll(toItem: 1, below: place)
        let line = try screen.firstLine()
        let distance = try screen.distance(of: line).end
        for _ in 0..<2 {
            screen.startAnimation { screen.turn() }
            #expect(abs(try screen.distance(of: line).start - distance) < 1)
            await screen.endAnimations()
            #expect(abs(try screen.distance(of: line).end - distance) < 1)
        }
    }

    @Test(
        "A reader at the end stays there in two turns, from the first frame on",
        arguments: [false, true],
        [false, true]
    )
    func turnKeepsTheEnd(isWide: Bool, laysOutAtOnce: Bool) async throws {
        let screen = try await TurningList(isWide: isWide)
        screen.laysOutAtOnce = laysOutAtOnce
        await screen.scrollToEnd()
        for _ in 0..<2 {
            let distance = try screen.list.distanceOfLastItem.end
            screen.startAnimation { screen.turn() }
            #expect(abs(try screen.list.distanceOfLastItem.start - distance) < 1)
            await screen.endAnimations()
            #expect(abs(screen.distanceFromEnd) < 1)
        }
    }

    @Test("A reader who scrolled past the end is at the end after a turn")
    func turnBringsAReaderPastTheEndBack() async throws {
        let screen = try await TurningList(isWide: true)
        await screen.scrollToEnd()
        screen.list.contentOffset.y += 60
        screen.window.layoutIfNeeded()
        await screen.animate { screen.turn() }
        #expect(abs(screen.distanceFromEnd) < 1)
    }

    @Test(
        "The first line of a document stays in place in a turn while a reader sees the space above it",
        arguments: [-40, -15, -4],
        [false, true]
    )
    func turnKeepsTheSpaceAboveADocument(place: CGFloat, isWide: Bool) async throws {
        let screen = try await TurningList(isWide: isWide, bar: 60)
        try await screen.scroll(toItem: 3, below: place)
        let line = try screen.firstLine()
        let distance = try screen.distance(of: line).end - screen.list.contentInset.top
        await screen.animate { screen.turn() }
        let newDistance = try screen.distance(of: line).end - screen.list.contentInset.top
        #expect(abs(newDistance - distance) < 1)
    }

    @Test("The documents on the screen start a turn one below the other")
    func documentsStartATurnApart() async throws {
        let screen = try await TurningList(isWide: true)
        try await screen.scroll(toItem: 1, below: 850)
        screen.startAnimation { screen.turn() }
        let views = screen.list.documentViews.values
            .map { (top: screen.list.topAtStart(of: $0), height: $0.bounds.height) }
            .sorted { $0.top < $1.top }
        try #require(views.count > 1)
        for (above, below) in zip(views, views.dropFirst()) {
            #expect(above.top + above.height <= below.top + 0.5)
        }
    }

    @Test("A scroll of the app in a turn moves the text by its distance")
    func appScrollsInATurn() async throws {
        let screen = try await TurningList()
        try await screen.scroll(toItem: 1, below: 1_200)
        let line = try screen.firstLine()
        let distance = try screen.distance(of: line).end
        screen.startAnimation {
            screen.turn()
            screen.list.contentOffset.y -= 100
        }
        #expect(abs(try screen.distance(of: line).start - distance) < 1)
        await screen.endAnimations()
        #expect(abs(try screen.distance(of: line).end - distance - 100) < 1)
    }

    @Test("A scroll of the app to the end of a taller list makes the reader follow the end")
    func appScrollsToTheEndAtANewHeight() async throws {
        let screen = try await TurningList(isComplete: false)
        try await screen.scroll(toItem: 1, below: 700)
        screen.list.frame.size.height = 500
        screen.list.contentOffset.y = screen.end
        await screen.settle()
        #expect(abs(screen.distanceFromEnd) < 1)
        screen.documents[5].append("\n\n" + String(repeating: "More words at the end. ", count: 40))
        await screen.settle()
        #expect(abs(screen.distanceFromEnd) < 1)
    }

    @Test(
        "A scroll of the app to another text at a new width shows that text",
        arguments: [(1, 700), (1, 1_900), (3, 700), (3, -15)]
    )
    func appScrollsToAnotherTextAtANewWidth(item: Int, place: CGFloat) async throws {
        let screen = try await TurningList()
        try await screen.scroll(toItem: item, below: place)
        let line = try screen.firstLine()
        let distance = try screen.distance(of: line).end
        let offset = screen.list.contentOffset.y
        try await screen.scroll(toItem: 1, below: 1_300)
        screen.list.frame.size.width = 500
        screen.list.contentOffset.y = offset
        screen.window.layoutIfNeeded()
        #expect(abs(try screen.distance(of: line).end - distance) < 1)
        await screen.settle()
        #expect(abs(try screen.distance(of: line).end - distance) < 1)
    }

    @Test("Text that fits on both screens stays at the top in a turn")
    func turnKeepsAShortText() async throws {
        let screen = try await TurningList(rows: 1)
        let line = try screen.firstLine()
        let distance = try screen.distance(of: line).end
        screen.startAnimation { screen.turn() }
        #expect(abs(try screen.distance(of: line).start - distance) < 1)
        await screen.endAnimations()
        #expect(abs(try screen.distance(of: line).end - distance) < 1)
        #expect(screen.list.contentOffset.y == 0)
    }

    @Test("Text that fits only on the tall screen stays at its top until more text comes in")
    func turnKeepsTheTopOfATextThatNoLongerFits() async throws {
        let text = "A few words.\n\n```\n" + String(repeating: "print(level)\n", count: 15) + "```"
        let document = MarkdownDocument(text)
        let item = MarkdownScrollView.Item(
            id: 0,
            document: document,
            margins: TurningList.margins
        )
        let screen = try await TurningList(rows: 0, others: [item])
        let line = try screen.firstLine()
        let distance = try screen.distance(of: line).end
        try #require(screen.end < 0)
        screen.startAnimation { screen.turn() }
        #expect(abs(try screen.distance(of: line).start - distance) < 1)
        await screen.endAnimations()
        #expect(abs(try screen.distance(of: line).end - distance) < 1)
        #expect(screen.end > 0)

        await screen.animate { screen.turn() }
        let later = MarkdownDocument("A question about the gauge?", isComplete: false)
        screen.list.apply([item, .init(id: 1, document: later, margins: TurningList.margins)])
        await screen.settle()
        #expect(screen.end < 0)
        await screen.animate { screen.turn() }
        #expect(screen.end > 0)
        #expect(abs(screen.distanceFromEnd) < 1)
    }

    @Test("A long paragraph stays at its top when it gets its new lines after a turn")
    func turnKeepsTheTopOfALongParagraph() async throws {
        let paragraph = String(repeating: "The gauge was clean at the visit. ", count: 120)
        let item = MarkdownScrollView.Item(
            id: 0,
            document: MarkdownDocument(paragraph),
            margins: TurningList.margins
        )
        let screen = try await TurningList(isWide: true, rows: 0, others: [item])
        try #require(screen.end > 0)
        await screen.animate {
            screen.list.frame.size = CGSize(width: 320, height: 1_400)
        }
        #expect(screen.end > 100)
        #expect(screen.list.contentOffset.y == 0)
    }

    @Test(
        "A line near the end is back at its place once a keyboard has left and come back in a turn",
        arguments: Keyboard.allCases,
        [(0, false), (0, true), (40, false), (40, true)]
    )
    func turnWithAKeyboardKeepsThePlace(
        keyboard: Keyboard,
        reader: (above: CGFloat, leavesBefore: Bool)
    ) async throws {
        let screen = try await TurningList()
        keyboard.cover(235, of: screen)
        await screen.scrollToEnd(above: reader.above)
        let line = try screen.firstLine()
        let distance = try screen.distance(of: line).end
        if reader.leavesBefore {
            keyboard.cover(-118, of: screen)
        }
        await screen.animate {
            screen.turn()
            keyboard.cover(reader.leavesBefore ? -117 : -235, of: screen)
            keyboard.cover(101, of: screen)
        }
        await screen.animate {
            screen.turn()
            keyboard.cover(134, of: screen)
        }
        if reader.above == 0 {
            #expect(abs(screen.distanceFromEnd) < 1)
        } else {
            #expect(abs(try screen.distance(of: line).end - distance) < 1)
        }
    }

    @Test(
        "A place is back after all of the text was on the screen for a moment",
        arguments: [150, nil]
    )
    func placeIsBackAfterAllOfTheTextFitted(offset: CGFloat?) async throws {
        let notes = (0..<16).map { "Note \($0) about the gauge." }.joined(separator: "\n\n")
        let item = MarkdownScrollView.Item(
            id: 0,
            document: MarkdownDocument(notes),
            margins: TurningList.margins
        )
        let screen = try await TurningList(rows: 0, others: [item])
        Keyboard.inset.cover(336, of: screen)
        await screen.scroll { offset ?? screen.end }
        let line = try screen.firstLine()
        let distance = try screen.distance(of: line).end
        Keyboard.inset.cover(-336, of: screen)
        try #require(screen.end <= 0)
        await screen.animate { screen.turn() }
        try #require(screen.end > 0)
        if offset == nil {
            #expect(abs(screen.distanceFromEnd) < 1)
        }
        await screen.animate {
            screen.turn()
            Keyboard.inset.cover(336, of: screen)
        }
        #expect(abs(try screen.distance(of: line).end - distance) < 1)
    }

    @Test(
        "The end moves with the edge of the keyboard, and other text stays where it is",
        arguments: Keyboard.allCases,
        [0, 400]
    )
    func keyboardMovesOnlyTheEnd(keyboard: Keyboard, above: CGFloat) async throws {
        let screen = try await TurningList()
        await screen.scrollToEnd(above: above)
        for height in [336, -336] as [CGFloat] {
            let line = try screen.firstLine()
            let distance = try screen.distance(of: line).end
            screen.startAnimation { keyboard.cover(height, of: screen) }
            let moved = try screen.distance(of: line)
            #expect(abs(moved.start - distance) < 1)
            #expect(abs(moved.end - distance + (above == 0 ? height : 0)) < 1)
            await screen.endAnimations()
        }
    }

    @Test(
        "Text stays on the screen until an animation has moved something else there",
        arguments: Change.allCases
    )
    func textStaysUntilItIsCovered(change: Change) async throws {
        let screen = try await TurningList(rows: 40, isShort: true)
        let covered: CGFloat = change == .keyboardCloses ? 336 : 0
        Keyboard.inset.cover(covered, of: screen)
        await screen.scrollToEnd()
        let space = TurningList.margins.top + TurningList.margins.bottom + 1
        #expect(screen.largestGapAtStart(aboveKeyboard: covered) < space)
        screen.startAnimation {
            switch change {
            case .insetGrows: Keyboard.inset.cover(336, of: screen)
            case .listShrinks: Keyboard.height.cover(336, of: screen)
            case .fewLinesStay: Keyboard.height.cover(500, of: screen)
            case .keyboardCloses: Keyboard.inset.cover(-336, of: screen)
            case .turn: screen.turn()
            }
        }
        #expect(screen.largestGapAtStart(aboveKeyboard: covered) < space)
        await screen.endAnimations()
        screen.list.contentOffset.y -= 1
        screen.window.layoutIfNeeded()
        #expect(screen.list.documentViews.count < 13)
    }

    @Test(
        "A view that stays in place as the content scrolls also does so as the content slides",
        arguments: Keyboard.allCases
    )
    func viewStaysAsTheContentSlides(keyboard: Keyboard) async throws {
        let screen = try await TurningList(rows: 20)
        let view = UIView(frame: CGRect(x: 0, y: 0, width: 320, height: 50))
        screen.list.addSubview(view)
        let observation = screen.list.observe(\.contentOffset, options: .initial) { list, _ in
            MainActor.assumeIsolated { view.frame.origin.y = list.contentOffset.y }
        }
        await screen.scrollToEnd()
        screen.startAnimation { keyboard.cover(336, of: screen) }
        let list = screen.list
        #expect(abs(list.offsetAtStart - list.contentOffset.y + 336) < 1)
        #expect(abs(list.topAtStart(of: view) - list.offsetAtStart) < 1)
        #expect(view.frame.minY == list.contentOffset.y)
        observation.invalidate()
    }

    @Test("Text stays on the screen when a keyboard comes back before it has left")
    func textStaysWhenAKeyboardComesBack() async throws {
        let screen = try await TurningList(rows: 40, isShort: true)
        Keyboard.height.cover(336, of: screen)
        await screen.scrollToEnd(above: 2_000)
        screen.startAnimation { Keyboard.height.cover(-336, of: screen) }
        screen.startAnimation { Keyboard.height.cover(336, of: screen) }
        let top = screen.list.contentOffset.y
        let space = TurningList.margins.top + TurningList.margins.bottom + 1
        #expect(screen.largestGap(in: top...top + 640) < space)
    }

    @Test(
        "The end stays above the keyboard in a turn that comes in the steps of SwiftUI",
        arguments: [false, true]
    )
    func turnInStepsKeepsTheEnd(coversAll: Bool) async throws {
        let screen = try await TurningList()
        let list = screen.list
        Keyboard.inset.cover(300, of: screen)
        await screen.scrollToEnd()
        let distance = try list.distanceOfLastItem.end
        UIView.animate(withDuration: 3_600) {
            if coversAll {
                list.contentInset.bottom = 330
            }
            list.bounds.size = CGSize(width: 640, height: 320)
            list.frame = CGRect(x: 0, y: 0, width: 640, height: 320)
        }
        screen.window.layoutIfNeeded()
        #expect(abs(try list.distanceOfLastItem.start - distance) < 1)
        #expect(abs(screen.distanceFromEnd) < 1)
        list.contentInset.bottom = 200
        screen.window.layoutIfNeeded()
        #expect(abs(screen.distanceFromEnd) < 1)
        await screen.endAnimations()

        list.bounds.size = CGSize(width: 320, height: 640)
        list.frame = CGRect(x: 0, y: 0, width: 320, height: 640)
        await screen.settle()
        #expect(abs(screen.distanceFromEnd) < 1)
    }

    @Test("A long scroll that the app animates builds no rows on the way")
    func longScrollBuildsNoRowsOnTheWay() async throws {
        let screen = try await TurningList(rows: 400, isShort: true)
        screen.startAnimation { screen.list.contentOffset.y = screen.end }
        #expect(screen.list.documentViews.count < 20)
    }

    /// What moves the content of a list in an animation.
    enum Change: CaseIterable {
        case insetGrows, listShrinks, fewLinesStay, keyboardCloses, turn
    }

    @Test(
        "The same part of a view of the app is at the top after each turn",
        arguments: [0.1, 0.5, 0.9]
    )
    func turnKeepsThePartOfAView(part: CGFloat) async throws {
        let screen = try await TurningList(
            bar: 60,
            rows: 2,
            others: (100...102).map(TurningList.view)
        )
        try await screen.scroll {
            let frame = try #require(screen.list.frame(ofItem: 100))
            return frame.minY + frame.height * part - 60
        }
        let part = try screen.partAbove(ofItem: 100)
        for _ in 0..<4 {
            await screen.animate { screen.turn() }
            #expect(abs(try screen.partAbove(ofItem: 100) - part) < 0.002)
        }
    }

    @Test("A reader at the end stays there when a view of the app below gets taller in a turn")
    func turnKeepsTheEndOfAView() async throws {
        let screen = try await TurningList(isWide: true, rows: 2, others: [TurningList.view(100)])
        await screen.scrollToEnd()
        screen.startAnimation { screen.turn() }
        #expect(abs(try screen.list.distanceOfLastItem.start) < 1)
        await screen.endAnimations()
        #expect(abs(screen.distanceFromEnd) < 1)
    }

    @Test("A view of the app stays in place when the item above it goes away in a turn")
    func turnKeepsAViewBelowARemovedOne() async throws {
        let screen = try await TurningList(rows: 2, others: (100...102).map(TurningList.view))
        try await screen.scroll {
            let frame = try #require(screen.list.frame(ofItem: 101))
            return frame.minY + frame.height * 0.4
        }
        let part = try screen.partAbove(ofItem: 101)
        await screen.animate {
            screen.turn()
            screen.list.apply(screen.items + [101, 102].map(TurningList.view))
        }
        #expect(abs(try screen.partAbove(ofItem: 101) - part) < 0.002)
    }

    @Test("New text above the lower edge leaves the first line in place at a new width")
    func textArrivesAtANewWidth() async throws {
        let screen = try await TurningList(isWide: true, isComplete: false)
        try await screen.scroll(toItem: 1, below: 300)
        let line = try screen.firstLine()
        let distance = try screen.distance(of: line).end
        screen.turn()
        screen.documents[1].append("\n\nMore words that arrive at the new width.")
        await screen.settle()
        #expect(abs(try screen.distance(of: line).end - distance) < 1)
    }

    @Test("A reader at the end follows text that arrives in a turn")
    func textArrivesAtTheEndInATurn() async throws {
        let screen = try await TurningList(isWide: true, isComplete: false)
        await screen.scrollToEnd()
        await screen.animate {
            screen.turn()
            screen.documents[5].append("\n\n" + String(repeating: "More words. ", count: 40))
        }
        #expect(abs(screen.distanceFromEnd) < 1)
    }

    @Test("A reader at the end stays there when its item gets another document in a turn")
    func itemAtTheEndGetsAnotherDocumentInATurn() async throws {
        let screen = try await TurningList(isWide: true)
        await screen.scrollToEnd()
        let document = MarkdownDocument(String(repeating: "Other words. ", count: 200))
        await screen.animate {
            screen.turn()
            var items = screen.items
            items[5] = .init(id: 5, document: document, margins: TurningList.margins)
            screen.list.apply(items)
        }
        #expect(abs(screen.distanceFromEnd) < 1)
    }

    @Test("Selected text stays selected in a turn", arguments: [0, 600])
    func turnKeepsTheSelection(place: CGFloat) async throws {
        let screen = try await TurningList()
        screen.list.isSelectable = true
        try await screen.scroll(toItem: 1, below: 700)
        screen.list.selectionDisplay?.isActivated = true
        let point = CGPoint(x: 16, y: screen.list.contentOffset.y + place)
        let start = try #require(screen.list.closestPosition(to: point))
        let end = try #require(screen.list.position(from: start, offset: 200))
        screen.list.selectedTextRange = screen.list.textRange(from: start, to: end)
        screen.window.layoutIfNeeded()
        let text = try #require(screen.list.selectedTextRange.flatMap(screen.list.text(in:)))
        for _ in 0..<2 {
            await screen.animate { screen.turn() }
            #expect(screen.list.selectedTextRange.flatMap(screen.list.text(in:)) == text)
        }
    }

    @Test("A section at the trailing side slides there from its earlier place with its background")
    func trailingSectionSlidesToTheSide() async throws {
        let screen = try await TurningList(rows: 1)
        let document = MarkdownDocument("A question at the trailing side?")
        var background = UIBackgroundConfiguration.clear()
        background.backgroundColor = .systemBlue
        var section = MarkdownScrollView.Section(
            id: 1,
            items: [.init(id: 1, document: document, margins: TurningList.margins)]
        )
        section.alignment = .trailing
        section.hugsContent = true
        section.background = background
        screen.list.apply([.init(id: 0, items: screen.items), section])
        await screen.settle()
        let text = try #require(
            screen.list.subviews.compactMap { $0 as? MarkdownSurfaceView }
                .first { $0.document === document }
        )
        let box = try #require(
            screen.list.subviews.flatMap(\.subviews)
                .first { $0 is SectionBackgroundView && !$0.isHidden }
        )
        let (left, boxLeft) = (text.frame.minX, box.frame.minX)
        screen.startAnimation { screen.turn() }
        #expect(abs(text.frame.minX - left - (box.frame.minX - boxLeft)) < 1)
        #expect(text.frame.minX > left + 300)
        #expect(abs(screen.list.leftAtStart(of: text) - left) < 1)
        #expect(abs(screen.list.leftAtStart(of: box) - boxLeft) < 1)
        #expect(screen.list.topAtStart(of: box) <= screen.list.topAtStart(of: text))
    }

    @Test("Text from the right starts a turn at its earlier right edge")
    func textFromTheRightSlidesToTheSide() async throws {
        let screen = try await TurningList(rows: 1)
        screen.list.semanticContentAttribute = .forceRightToLeft
        await screen.settle()
        let view = try #require(screen.list.documentViews.values.first)
        let right = view.frame.maxX
        screen.startAnimation { screen.turn() }
        #expect(view.frame.maxX > right + 300)
        #expect(abs(screen.list.leftAtStart(of: view) + view.bounds.width - right) < 1)
    }
}
