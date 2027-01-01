import SwiftUI
import Testing
import UIKit

@_spi(TextEngine) @testable import RorkMarkdown
@testable import RorkMarkdownScrollView

@MainActor
@Suite("Scrolls that the app asks a scroll view of its own for")
struct ScrollViewScrollTests {
    private static let rowHeight: CGFloat = 130

    private let scrolls = FinishedScrolls()

    @Test("The reader is at the end at once, below all margins, and follows it from then on")
    func scrollToEndAtOnce() throws {
        let screen = try makeScreen()
        screen.list.contentInset.bottom = 30
        screen.list.scrollToEnd(animated: false)
        #expect(screen.restBelow == -30)
        screen.list.apply(screen.rows + [screen.item(100)])
        screen.documents[100]?.append("\n\nMore.")
        screen.window.layoutIfNeeded()
        _ = screen.offsetsUntilRest()
        #expect(abs(screen.restBelow + 30) < 0.5)
    }

    @Test("A new item at the end opens while the content glides to it")
    func newItemGlidesIn() throws {
        let screen = try makeScreen()
        screen.list.scrollToEnd(animated: false)
        screen.list.delegate = scrolls
        screen.list.apply([.init(id: 0, items: screen.rows + [Self.row(100)])])
        screen.list.scrollToEnd(animated: true)
        let offsets = screen.offsetsUntilRest()
        #expect(abs(screen.restBelow) < 0.5)
        #expect(offsets == offsets.sorted())
        #expect(Set(offsets).count > 5)
        #expect(scrolls.count == 1)
    }

    @Test("A new item at the end opens under the reader whom the app took there at once")
    func newItemStaysAtTheEnd() throws {
        let screen = try makeScreen()
        screen.list.contentInset.bottom = 100
        screen.list.scrollToEnd(animated: false)
        for id in 100..<102 {
            screen.list.apply([.init(id: 0, items: screen.rows + (100...id).map(Self.row))])
            screen.list.scrollToEnd(animated: false)
            #expect(screen.list.layout.isAnimating)
            while screen.frames.isWaiting {
                #expect(abs(screen.restBelow + 100) < 1)
                screen.frames.show()
            }
            #expect(!screen.list.layout.isAnimating)
            #expect(abs(screen.restBelow + 100) < 1)
        }
    }

    @Test("From far away, the content glides over the last two screens only")
    func farEndIsNear() throws {
        let screen = try makeScreen()
        screen.list.scrollToEnd(animated: true)
        screen.frames.show()
        #expect(screen.restBelow > 0 && screen.restBelow <= 2 * screen.list.bounds.height)
        let offsets = screen.offsetsUntilRest()
        #expect(abs(screen.restBelow) < 0.5)
        #expect(offsets == offsets.sorted())
    }

    @Test("The content goes to the end also if the reader selected text", arguments: [true, false])
    func selectedTextStaysSelected(isAnimated: Bool) async throws {
        let screen = try ListScreen(Array(1...12))
        await screen.settle()
        screen.list.selectAll(nil)
        screen.window.layoutIfNeeded()
        screen.list.scrollToEnd(animated: isAnimated)
        _ = screen.offsetsUntilRest()
        #expect(abs(screen.restBelow) < 0.5)
        #expect(screen.list.layout.selection != nil)
    }

    @Test(
        "An item is at its position although the rows before it are higher than their estimates",
        arguments: [UICollectionView.ScrollPosition.top, .centeredVertically, .bottom],
        [true, false]
    )
    func itemIsAtItsPosition(
        _ position: UICollectionView.ScrollPosition,
        isAnimated: Bool
    ) throws {
        let screen = try makeScreen()
        let list = screen.list
        list.contentInset = UIEdgeInsets(top: 50, left: 0, bottom: 30, right: 0)
        list.delegate = scrolls
        for id in [60, 20, 22] {
            list.scrollToItem(id, at: position, animated: isAnimated)
            _ = screen.offsetsUntilRest()
            let frame = try #require(list.frame(ofItem: id))
            let top = list.contentOffset.y + 50
            let bottom = list.contentOffset.y + list.bounds.height - 30
            let distance =
                switch position {
                case .top: frame.minY - top
                case .bottom: frame.maxY - bottom
                default: frame.midY - (top + bottom) / 2
                }
            #expect(abs(distance) < 0.5, "item \(id)")
            #expect(frame.height == Self.rowHeight)
        }
        #expect(scrolls.count == (isAnimated ? 3 : 0))
    }

    @Test("Without a position, the content goes the shortest way until the item shows")
    func itemShowsTheShortestWay() throws {
        let screen = try makeScreen()
        let list = screen.list
        list.scrollToItem(30, at: .top, animated: false)
        let offset = list.contentOffset.y
        list.scrollToItem(31, at: [], animated: false)
        #expect(list.contentOffset.y == offset)
        list.scrollToItem(29, at: [], animated: false)
        #expect(list.frame(ofItem: 29)?.minY == list.contentOffset.y)
        list.scrollToItem(40, at: [], animated: false)
        #expect(list.frame(ofItem: 40)?.maxY == list.contentOffset.y + list.bounds.height)
    }

    @Test("The content glides evenly to an item above and below")
    func contentGlidesToAnItem() throws {
        let screen = try makeScreen()
        let list = screen.list
        list.scrollToItem(30, at: .top, animated: false)
        for (id, isBelow) in [(34, true), (27, false)] {
            list.scrollToItem(id, at: .top, animated: true)
            screen.window.layoutIfNeeded()
            var moves: [CGFloat] = []
            while screen.frames.isWaiting, moves.count < 600 {
                let first = try #require(list.visibleItems.first)
                let earlier = first.frame.minY - list.contentOffset.y
                screen.frames.show()
                let latest = try #require(list.frame(ofItem: first.id)).minY
                moves.append(earlier - latest + list.contentOffset.y)
            }
            #expect(moves.allSatisfy { isBelow ? $0 > -0.5 : $0 < 0.5 })
            let changes = zip(moves.dropFirst(), moves).map { abs($0 - $1) }
            #expect(try #require(changes.max()) < 40)
            #expect(moves.count > 10)
        }
    }

    @Test("An item at the end takes the reader there, who then sees new text")
    func lastItemIsTheEnd() async throws {
        let screen = try ListScreen(Array(1...12))
        await screen.settle()
        screen.list.scrollToItem(12, at: .bottom, animated: true)
        _ = screen.offsetsUntilRest()
        try #require(abs(screen.restBelow) < 0.5)
        screen.documents[12]?.append("\n\nMore of it.")
        await screen.settle()
        #expect(abs(screen.restBelow) < 0.5)
    }

    @Test("A scroll by the reader ends the one of the app", arguments: [true, false])
    func readerEndsTheScroll(isToTheEnd: Bool) throws {
        let screen = try makeScreen()
        let list = screen.list
        for id in [28, 30] {
            list.scrollToItem(id, at: .top, animated: false)
        }
        list.delegate = scrolls
        if isToTheEnd {
            list.scrollToEnd(animated: true)
        } else {
            list.scrollToItem(33, at: .top, animated: true)
        }
        screen.frames.show()
        screen.frames.show()
        let offset = list.contentOffset.y - 40
        screen.scroll(to: offset)
        _ = screen.offsetsUntilRest()
        #expect(list.contentOffset.y == offset)
        #expect(scrolls.count == 0)
    }

    @Test(
        "A scroll of the app waits for the finger that holds the content",
        arguments: [true, false]
    )
    func scrollWaitsForTheFinger(isToTheEnd: Bool) throws {
        let screen = try makeScreen()
        let list = screen.list
        list.scrollToItem(74, at: .top, animated: false)
        list.delegate = scrolls
        let recognizer = try #require(
            list.gestureRecognizers?.compactMap { $0 as? TouchDownRecognizer }.first
        )
        let touch = UITouch()
        recognizer.touchesBegan([touch], with: UIEvent())
        let offset = list.contentOffset.y
        if isToTheEnd {
            list.scrollToEnd(animated: true)
        } else {
            list.scrollToItem(70, at: .top, animated: true)
        }
        _ = screen.offsetsUntilRest()
        #expect(list.contentOffset.y == offset)
        #expect(scrolls.count == 0)

        recognizer.touchesEnded([touch], with: UIEvent())
        _ = screen.offsetsUntilRest()
        #expect(
            isToTheEnd
                ? abs(screen.restBelow) < 0.5
                : list.frame(ofItem: 70)?.minY == list.contentOffset.y
        )
        #expect(scrolls.count == 1)
    }

    @Test("Older items that come in during a scroll of the app do not end it")
    func updateDuringAScroll() throws {
        let screen = try makeScreen()
        let list = screen.list
        list.scrollToItem(30, at: .top, animated: false)
        var hasOlderItems = false
        defer { scrolls.onScroll = {} }
        scrolls.onScroll = {
            if !hasOlderItems {
                hasOlderItems = true
                let older = (100..<110).map(Self.row)
                list.apply([.init(id: 0, items: older + screen.rows)], animatingDifferences: false)
            }
        }
        list.delegate = scrolls
        list.scrollToItem(33, at: .top, animated: true)
        _ = screen.offsetsUntilRest()
        #expect(hasOlderItems)
        #expect(list.frame(ofItem: 33)?.minY == list.contentOffset.y)
        #expect(scrolls.count == 1)
    }

    @Test("An app that puts the content elsewhere while it scrolls ends the scroll")
    func scrollInsideAScroll() throws {
        let screen = try makeScreen()
        let list = screen.list
        for id in [28, 30] {
            list.scrollToItem(id, at: .top, animated: false)
        }
        let offset = list.contentOffset.y - 100
        var isMoved = false
        defer { scrolls.onScroll = {} }
        scrolls.onScroll = {
            if !isMoved {
                isMoved = true
                list.contentOffset.y = offset
                list.apply([.init(id: 0, items: screen.rows)])
            }
        }
        list.delegate = scrolls
        list.scrollToItem(33, at: .top, animated: true)
        _ = screen.offsetsUntilRest()
        #expect(isMoved)
        #expect(list.contentOffset.y == offset)
        #expect(scrolls.count == 0)
    }

    @Test("A scroll is over when its item is there, also while other rows open and close")
    func scrollEndsWhileRowsMove() throws {
        let screen = try makeScreen()
        let list = screen.list
        list.scrollToItem(30, at: .top, animated: false)
        list.delegate = scrolls
        list.scrollToItem(31, at: .top, animated: true)
        for frame in 0..<120 {
            var rows = screen.rows
            if frame.isMultiple(of: 2) {
                rows.insert(Self.row(100), at: 34)
            }
            list.apply([.init(id: 0, items: rows)])
            screen.frames.show()
        }
        #expect(screen.frames.isWaiting)
        #expect(list.frame(ofItem: 31)?.minY == list.contentOffset.y)
        #expect(scrolls.count == 1)
    }

    @Test("The same sections again do not hold a reader with selected text above the end")
    func updateWithASelection() async throws {
        let screen = try ListScreen(Array(1...12))
        await screen.settle()
        screen.list.selectAll(nil)
        screen.window.layoutIfNeeded()
        screen.list.scrollToEnd(animated: true)
        screen.frames.show()
        screen.show(Array(1...12))
        _ = screen.offsetsUntilRest()
        #expect(abs(screen.restBelow) < 0.5)
        #expect(screen.list.layout.selection != nil)
    }

    @Test("A row that opens stays at its position until all of it shows", arguments: [true, false])
    func openingRowStaysAtItsPosition(isAnimated: Bool) throws {
        let screen = try makeScreen()
        let list = screen.list
        list.scrollToItem(30, at: .top, animated: false)
        var rows = screen.rows
        rows.insert(Self.row(100), at: 33)
        list.apply([.init(id: 0, items: rows)])
        list.scrollToItem(100, at: .bottom, animated: isAnimated)
        _ = screen.offsetsUntilRest()
        let frame = try #require(list.frame(ofItem: 100))
        #expect(frame.height == Self.rowHeight)
        #expect(abs(frame.maxY - list.contentOffset.y - list.bounds.height) < 0.5)
    }

    @Test("A list scrolls to an item before it has a size")
    func scrollWaitsForASize() throws {
        let screen = try ListScreen([], size: .zero)
        let list = screen.list
        list.opensAtEnd = true
        list.apply([MarkdownScrollView.Section(id: 0, items: screen.rows)])
        list.scrollToItem(30, at: .top, animated: false)
        list.frame.size = CGSize(width: 360, height: 600)
        screen.window.layoutIfNeeded()
        #expect(list.frame(ofItem: 30)?.minY == list.contentOffset.y)
    }

    @Test("A list that nobody has seen yet opens where the app scrolls", arguments: [true, false])
    func firstScrollIsNotAnimated(isToTheEnd: Bool) throws {
        let screen = try ListScreen([])
        screen.list.apply(screen.rows)
        if isToTheEnd {
            screen.list.scrollToEnd(animated: true)
        } else {
            screen.list.scrollToItem(70, at: .bottom, animated: true)
        }
        #expect(!screen.frames.isWaiting)
        #expect(
            isToTheEnd
                ? abs(screen.restBelow) < 0.5
                : screen.list.frame(ofItem: 70)?.maxY == screen.list.bounds.maxY
        )
    }

    @Test("An id that the list does not have changes nothing")
    func unknownItem() throws {
        let screen = try makeScreen()
        screen.list.scrollToItem(30, at: .top, animated: false)
        let offset = screen.list.contentOffset
        screen.list.scrollToItem("another", at: .top, animated: false)
        #expect(screen.list.contentOffset == offset)
        #expect(screen.list.frame(ofItem: "another") == nil)
    }

    @Test("The list names the items on the screen from top to bottom")
    func visibleItems() throws {
        let screen = try makeScreen()
        screen.list.scrollToItem(30, at: .top, animated: false)
        let ids = screen.list.visibleItemIDs
        #expect(ids == [30, 31, 32, 33, 34])
    }

    @Test("New text fades in also in a view that the list makes later")
    func contentTransitionReachesAllViews() throws {
        let screen = try ListScreen([1])
        screen.list.contentTransition = .opacity
        screen.show([1, 2])
        #expect(screen.list.documentViews.count == 2)
        #expect(screen.list.documentViews.values.allSatisfy { $0.fadesNewContent })
    }

    @Test("A list from a nib file lets the reader select text")
    func listFromANib() throws {
        let data = try NSKeyedArchiver.archivedData(
            withRootObject: UIScrollView(frame: CGRect(x: 0, y: 0, width: 360, height: 600)),
            requiringSecureCoding: false
        )
        let coder = try NSKeyedUnarchiver(forReadingFrom: data)
        let list = try #require(MarkdownScrollView(coder: coder))
        #expect(list.isSelectable)
        #expect(list.interactions.contains { $0 is UITextInteraction })
    }

    private func makeScreen() throws -> ListScreen {
        let screen = try ListScreen([])
        screen.list.apply(screen.rows)
        screen.window.layoutIfNeeded()
        return screen
    }

    fileprivate static func row(_ id: Int) -> MarkdownScrollView.Item {
        .init(
            id: id,
            view: UIHostingConfiguration { Color.teal.frame(height: rowHeight) }.margins(.all, 0)
        )
    }
}

extension ListScreen {
    fileprivate var rows: [MarkdownScrollView.Item] {
        (0..<80).map(ScrollViewScrollTests.row)
    }

    /// Shows frames until nothing moves, and returns the offset in each of them.
    fileprivate func offsetsUntilRest() -> [CGFloat] {
        window.layoutIfNeeded()
        var offsets = [list.contentOffset.y]
        while frames.isWaiting, offsets.count < 600 {
            frames.show()
            offsets.append(list.contentOffset.y)
        }
        #expect(!frames.isWaiting)
        return offsets
    }
}

/// Counts the animated scrolls that are over.
private final class FinishedScrolls: NSObject, UIScrollViewDelegate {
    private(set) var count = 0

    /// What the app does in `scrollViewDidScroll(_:)`.
    ///
    /// A test that sets it also resets it, because the suite can go away on another thread, and a window
    /// that the closure holds must not.
    var onScroll: () -> Void = {}

    func scrollViewDidScroll(_ scrollView: UIScrollView) {
        onScroll()
    }

    func scrollViewDidEndScrollingAnimation(_ scrollView: UIScrollView) {
        count += 1
    }
}
