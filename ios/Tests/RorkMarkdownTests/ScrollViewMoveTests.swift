import SwiftUI
import Testing
import UIKit

@_spi(TextEngine) @testable import RorkMarkdown
@testable import RorkMarkdownScrollView

@MainActor
@Suite("Rows that come, go and change their order in a scroll view of its own")
struct ScrollViewMoveTests {
    @Test("Two rows slide to each other's places with their backgrounds")
    func rowsChangePlaces() throws {
        let screen = try MovingScreen([1, 2, 3, 4, 5])
        let earlier = [1, 2, 3].map(screen.top)
        screen.show([3, 2, 1, 4, 5])
        #expect([1, 2, 3].map(screen.top) == earlier)
        var tops = [screen.top(1)]
        while screen.frames.isWaiting {
            screen.frames.show()
            tops.append(screen.top(1))
            for id in [1, 2, 3] {
                let frame = try #require(screen.view(of: id)?.frame)
                let background = try #require(screen.background(of: id)?.frame)
                try #require(abs(background.minY + 8 - frame.minY) < 0.5)
                try #require(abs(background.maxY - 8 - frame.maxY) < 0.5)
            }
        }
        #expect(tops == tops.sorted() && tops.count > 15)
        #expect(abs(screen.top(3) - earlier[0]) < 0.5)
        #expect(screen.top(1) > screen.top(2))
    }

    @Test("A new row fades in, and one that goes keeps its background until it is closed")
    func rowsComeAndGo() throws {
        let screen = try MovingScreen([1, 2, 3, 4, 5])
        let third = screen.top(3)
        screen.show([1, 2, 6, 3, 4, 5])
        screen.frames.show()
        let isPartlyThere = { (id: Int) in
            let alphas = [screen.view(of: id)?.alpha, screen.background(of: id)?.alpha]
            return alphas.allSatisfy { ($0 ?? 0) > 0 && ($0 ?? 1) < 1 }
        }
        #expect(isPartlyThere(6))
        screen.frames.showAll()
        #expect(screen.view(of: 6)?.alpha == 1 && screen.background(of: 6)?.alpha == 1)
        #expect(screen.top(3) > third + 30)
        let background = screen.background(of: 6)
        screen.show([1, 2, 3, 4, 5])
        for _ in 0..<4 {
            screen.frames.show()
        }
        #expect(screen.list.subviews.contains { $0 is MarkdownSurfaceView && $0.alpha < 1 })
        #expect(background?.isHidden == false && (background?.alpha ?? 1) < 1)
        let middle = screen.top(3)
        screen.show([1, 2, 6, 3, 4, 5])
        #expect(screen.top(3) == middle)
        #expect(screen.background(of: 6) === background)
        screen.show([1, 2, 3, 4, 5])
        screen.frames.showAll()
        #expect(abs(screen.top(3) - third) < 0.5)
        #expect(background?.isHidden == true)
    }

    @Test("A row that moves and gets other content shows it at once and slides to its place")
    func rowMovesWithOtherContent() throws {
        let screen = try MovingScreen([1, 2, 3, 4, 5])
        let (first, third, fourth) = (screen.top(1), screen.top(3), screen.top(4))
        screen.documents[1] = MarkdownDocument(String(repeating: "Other words. ", count: 30))
        screen.show([2, 3, 1, 4, 5])
        #expect(screen.view(of: 1)?.document === screen.documents[1])
        #expect(screen.top(1) == first && screen.top(3) == third && screen.top(4) == fourth)
        screen.frames.show()
        #expect(screen.top(1) > first && screen.top(1) < first + 30)
        #expect(screen.top(4) > fourth)
        screen.frames.showAll()
        let places = [2, 3, 1, 4].map(screen.top)
        #expect(places == places.sorted())
        #expect(screen.top(4) > fourth + 40)
    }

    @Test("A row that comes in from below with other content does not move the others at once")
    func rowComesInWithOtherContent() throws {
        let screen = try MovingScreen(Array(1...30))
        try #require(screen.view(of: 28) == nil)
        screen.documents[28] = MarkdownDocument(String(repeating: "Other words. ", count: 60))
        let tops = (1...4).map(screen.top)
        screen.show([1, 28] + Array(2...27) + [29, 30])
        #expect((1...4).map(screen.top) == tops)
        var earlier = tops
        while screen.frames.isWaiting {
            screen.frames.show()
            let now = (1...4).map(screen.top)
            for (top, before) in zip(now, earlier) where !top.isNaN && !before.isNaN {
                try #require(abs(top - before) < 60)
            }
            earlier = now
        }
        #expect(screen.top(28) > tops[0] && screen.top(28) < tops[2])
    }

    @Test("The rows below go at once with a text that grows after it took the place of another one")
    func rowsGoWithGrowingText() async throws {
        let screen = try MovingScreen([1, 2, 3])
        let document = MarkdownDocument("One line", isComplete: false)
        screen.documents[1] = document
        screen.show([1, 2, 3])
        for line in 0..<4 {
            screen.frames.show()
            let (top, height) = (screen.top(2), document.height)
            document.append("\n\nLine \(line)")
            await document.storage?.layout.waitForLayout()
            screen.window.layoutIfNeeded()
            try #require(document.height > height + 10)
            #expect(abs(screen.top(2) - top - (document.height - height)) < 1)
        }
        screen.frames.showAll()
        let end = try #require(screen.view(of: 1)?.frame.maxY)
        #expect(abs(screen.top(2) + screen.list.contentOffset.y - end - 24) < 1)
    }

    @Test("The handles and the highlight go along with the text of a row")
    func selectionGoesAlong() throws {
        let screen = try MovingScreen([1, 2, 3, 4, 5])
        let list = screen.list
        list.isSelectable = true
        list.selectionDisplay?.isActivated = true
        let start = try #require(list.closestPosition(to: CGPoint(x: 30, y: screen.top(3) + 2)))
        let end = try #require(list.position(from: start, offset: 3))
        list.selectedTextRange = list.textRange(from: start, to: end)
        screen.window.layoutIfNeeded()
        let distances = { () throws -> [CGFloat] in
            let range = try #require(list.selectedTextRange)
            let highlight = try #require(list.shownSelection?.rects.first).rect
            return [list.caretRect(for: range.start), highlight]
                .map { $0.minY - (screen.view(of: 3)?.frame.minY ?? .nan) }
        }
        let earlier = try distances()
        screen.show([3, 2, 1, 4, 5])
        while screen.frames.isWaiting {
            screen.frames.show()
            for (now, before) in zip(try distances(), earlier) {
                try #require(abs(now - before) < 0.5)
            }
        }
        #expect(list.selectedTextRange.flatMap(list.text)?.count == 3)
    }

    @Test("The highlight and the handles go along to the other side of the list")
    func selectionGoesToTheOtherSide() throws {
        let screen = try MovingScreen([])
        let list = screen.list
        list.isSelectable = true
        list.selectionDisplay?.isActivated = true
        let view = UIHostingConfiguration { Color.orange.frame(height: 40) }.margins(.all, 0)
        let document = MarkdownDocument("Short words")
        func show(_ alignment: MarkdownScrollView.HorizontalAlignment) {
            var row = MarkdownScrollView.Section(
                id: 1,
                items: [
                    .init(id: 1, document: document),
                    .init(id: 2, view: view, estimatedHeight: 40, text: "Picture"),
                ]
            )
            row.maximumWidth = 120
            row.alignment = alignment
            list.apply([row], animatingDifferences: true)
            screen.window.layoutIfNeeded()
        }
        show(.leading)
        list.selectAll(nil)
        screen.window.layoutIfNeeded()
        let widths = try #require(list.shownSelection).rects.map(\.rect.width)
        try #require(widths.count == 2 && widths.allSatisfy { $0 > 40 })
        show(.trailing)
        while screen.frames.isWaiting {
            screen.frames.show()
            let selection = try #require(list.shownSelection)
            for (rect, width) in zip(selection.rects, widths) {
                try #require(abs(rect.rect.width - width) < 0.5)
            }
            let frame = try #require(list.contentViews.values.first?.frame)
            try #require(abs((selection.rects.last?.rect.minX ?? 0) - frame.minX) < 0.5)
            let end = try #require(list.selectedTextRange?.end)
            try #require(abs(list.caretRect(for: end).maxX - frame.maxX) < 0.5)
        }
        #expect(list.contentViews.values.first?.frame.maxX == list.bounds.maxX)
    }

    @Test("The rows below follow a view that takes the place of a document or of another view")
    func rowsFollowOtherViews() throws {
        let screen = try ListScreen([])
        func show(_ item: MarkdownScrollView.Item) {
            let second = screen.item(2, isComplete: true)
            let rows = [1: item, 2: second].sorted { $0.key < $1.key }
            screen.list.apply(
                rows.map { .init(id: $0.key, items: [$0.value]) },
                animatingDifferences: true
            )
            screen.window.layoutIfNeeded()
        }
        func top() -> CGFloat {
            screen.list.documentViews.values.first { $0.document === screen.documents[2] }?
                .frame.minY ?? .nan
        }
        func rest() throws -> CGFloat {
            var earlier = top()
            while screen.frames.isWaiting {
                screen.frames.show()
                try #require(abs(top() - earlier) < 40)
                earlier = top()
            }
            return earlier
        }
        show(screen.item(1, isComplete: true))
        let start = top()
        try #require(start > 200)
        let small = UIHostingConfiguration { Color.orange.frame(height: 60) }.margins(.all, 0)
        show(.init(id: 1, view: small, estimatedHeight: 90))
        #expect(top() == start)
        #expect(try rest() == 70)
        let large = UIHostingConfiguration { Text("Large").frame(height: 260) }.margins(.all, 0)
        show(.init(id: 1, view: large, estimatedHeight: 90))
        #expect(top() == 70)
        #expect(try rest() == 270)
        show(screen.item(1, isComplete: true))
        #expect(top() == 270)
        #expect(try rest() == start)
    }

    @Test("A view that comes in from below higher than expected does not move the rows at once")
    func viewComesInWithOtherHeight() throws {
        let screen = try ListScreen([])
        let view = UIHostingConfiguration { Color.orange.frame(height: 260) }.margins(.all, 0)
        let rows = (1...30).map { id in
            let item =
                id == 28
                ? MarkdownScrollView.Item(id: id, view: view, estimatedHeight: 60)
                : screen.item(id, text: "Row \(id)", isComplete: true)
            return MarkdownScrollView.Section(id: id, items: [item])
        }
        func top(_ id: Int) -> CGFloat {
            screen.list.documentViews.values.first { $0.document === screen.documents[id] }?
                .frame.minY ?? .nan
        }
        screen.list.apply(rows)
        screen.window.layoutIfNeeded()
        let start = top(2)
        screen.list.apply([rows[0], rows[27]] + rows[1..<27], animatingDifferences: true)
        screen.window.layoutIfNeeded()
        #expect(top(2) == start)
        screen.frames.show()
        #expect(top(2) < start + 40)
        screen.frames.showAll()
        #expect(top(2) == start + 260)
    }

    @Test("VoiceOver hears of rows that move again at their places")
    func voiceOverHearsOfMoves() throws {
        let screen = try MovingScreen(Array(1...400))
        let list = screen.list
        var count = 0
        list.isVoiceOverRunning = { true }
        list.elementThatVoiceOverReads = { nil }
        list.postLayoutChange = { _ in count += 1 }
        screen.show([1] + Array(3...390) + [2] + Array(391...400))
        #expect(count == 1)
        list.contentOffset.y = try #require(list.frame(ofItem: 2)).minY - 200
        screen.window.layoutIfNeeded()
        #expect(list.documentViews.count < 40)
        screen.frames.showAll()
        #expect(count == 2)
        #expect(screen.view(of: 2) != nil && list.documentViews.count < 40)
    }

    @Test("Only the rows on the screen before or after a change move and have views")
    func onlySeenRowsMove() throws {
        let screen = try MovingScreen(Array(1...400))
        screen.list.contentOffset.y = 10_000
        screen.window.layoutIfNeeded()
        let shown = Set(screen.list.documentViews.keys)
        screen.show((1...400).reversed())
        var seen = shown.union(screen.list.documentViews.keys)
        while screen.frames.isWaiting {
            screen.frames.show()
            seen.formUnion(screen.list.documentViews.keys)
        }
        #expect(seen.count < 3 * shown.count)
        #expect(screen.list.documentViews.keys.contains { shown.contains($0) })
    }

    @Test("With Reduce Motion, rows are at their new places at once")
    func rowsMoveAtOnce() throws {
        let screen = try MovingScreen([1, 2, 3, 4, 5])
        screen.list.reducesMotion = { true }
        let first = screen.top(1)
        screen.show([3, 6, 1, 4, 5])
        #expect(!screen.frames.isWaiting)
        #expect(screen.top(3) == first)
    }
}

/// A scroll view with one document on a background in each row, which a test finds by their ids.
@MainActor
private final class MovingScreen {
    let screen: ListScreen
    var documents: [Int: MarkdownDocument] = [:]

    var window: UIWindow { screen.window }
    var list: MarkdownScrollView { screen.list }
    var frames: ListFrames { screen.frames }

    init(_ ids: [Int]) throws {
        screen = try ListScreen([])
        show(ids)
    }

    func show(_ ids: [Int]) {
        let rows = ids.map { id in
            let text = "Row \(id) " + String(repeating: "with words ", count: 2 + id % 4 * 4)
            let document = documents[id] ?? MarkdownDocument(text)
            documents[id] = document
            let margins = NSDirectionalEdgeInsets(top: 8, leading: 8, bottom: 8, trailing: 8)
            var row = MarkdownScrollView.Section(
                id: id,
                items: [.init(id: id, document: document, margins: margins)]
            )
            row.margins = .init(top: 4, leading: 10, bottom: 4, trailing: 10)
            row.background = .clear()
            return row
        }
        list.apply(rows, animatingDifferences: true)
        window.layoutIfNeeded()
    }

    func view(of id: Int) -> MarkdownSurfaceView? {
        list.documentViews.values.first { $0.document === documents[id] }
    }

    /// Returns where the text of a row shows in the view.
    func top(_ id: Int) -> CGFloat {
        view(of: id).map { $0.frame.minY - list.contentOffset.y } ?? .nan
    }

    /// Returns the background around the text of a row.
    func background(of id: Int) -> SectionBackgroundView? {
        guard let frame = view(of: id)?.frame else {
            return nil
        }
        return screen.backgrounds.min {
            abs($0.frame.minY - frame.minY + 8) < abs($1.frame.minY - frame.minY + 8)
        }
    }
}
