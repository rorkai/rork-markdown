import SwiftUI
import Testing
import UIKit

@_spi(TextEngine) @testable import RorkMarkdown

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
