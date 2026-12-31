import SwiftUI
import Testing
import UIKit

@_spi(TextEngine) @testable import RorkMarkdown

@MainActor
@Suite("Rows that open in a scroll view of its own")
struct ScrollViewRowTests {
    @Test("A body opens and closes below its title, which stays where it is")
    func bodyOpensBelowItsTitle() throws {
        let screen = try RowScreen(rows: 1...4)
        let title = screen.top("title 2")
        let earlier = screen.top("title 3")
        screen.apply(open: [2], anchor: "title 2")
        let height = try #require(screen.list.frame(ofItem: "body 2")).height
        let view = try #require(screen.bodyView(of: 2))
        #expect(view.layer.mask != nil)
        #expect(screen.top("title 3") == earlier)
        let opening = screen.placesUntilRest(of: "title 3")
        #expect(screen.top("title 2") == title)
        #expect(abs(screen.top("title 3") - earlier - height) < 0.5)
        #expect(opening == opening.sorted())
        #expect(opening.count > 15 && opening.count < 40)
        #expect(largestChange(in: opening, from: earlier) < height / 8)
        #expect(view.layer.mask == nil)
        screen.apply(open: [], anchor: "title 2")
        #expect(abs(screen.top("title 3") - earlier - height) < 0.5)
        let closing = screen.placesUntilRest(of: "title 3")
        #expect(closing == closing.sorted(by: >))
        #expect(screen.top("title 2") == title && screen.top("title 3") == earlier)
        #expect(screen.bodyView(of: 2) == nil)
        #expect(screen.body(of: 2).scrollView == nil)
    }

    @Test("A second tap turns a body around from where it is")
    func bodyTurnsAround() throws {
        let screen = try RowScreen(rows: 1...4)
        screen.apply(open: [2], anchor: "title 2")
        let view = screen.bodyView(of: 2)
        for _ in 0..<6 {
            screen.frames.show()
        }
        let place = screen.top("title 3")
        screen.apply(open: [], anchor: "title 2")
        #expect(screen.top("title 3") == place)
        for _ in 0..<4 {
            screen.frames.show()
        }
        let later = screen.top("title 3")
        screen.apply(open: [2], anchor: "title 2")
        #expect(screen.top("title 3") == later)
        #expect(screen.bodyView(of: 2) === view)
        screen.frames.showAll()
        let height = try #require(screen.list.frame(ofItem: "body 2")).height
        #expect(abs(screen.top("title 3") - screen.top("title 2") - height - 40) < 0.5)
    }

    @Test("A reader at the end stays with a row that they open, and follows the end again after it")
    func readerStaysWithTheirRow() async throws {
        let screen = try RowScreen(rows: 1...3, answer: 8)
        screen.scrollToEnd()
        try await screen.stream(1)
        screen.frames.showAll()
        let title = screen.top("title 3")
        try #require(title > 0 && title < 600 && abs(screen.restBelow) < 0.5)
        screen.apply(open: [3], anchor: "title 3")
        for _ in 0..<60 {
            try await screen.stream(1)
            screen.frames.show()
            try #require(abs(screen.top("title 3") - title) < 0.5)
        }
        #expect(screen.restBelow > 100)
        screen.scrollToEnd()
        try await screen.stream(2)
        screen.frames.showAll()
        #expect(abs(screen.restBelow) < 0.5)
    }

    @Test("A row in a finished list keeps its reader too, also once a text grows again")
    func readerStaysInAFinishedList() async throws {
        let screen = try RowScreen(rows: 1...20, answer: 1)
        screen.scrollToEnd()
        let title = screen.top("title 20")
        try #require(title > 0 && abs(screen.restBelow) < 0.5)
        screen.apply(open: [20], anchor: "title 20")
        screen.frames.showAll()
        try #require(screen.restBelow > 100)
        for _ in 0..<20 {
            try await screen.stream(1)
            screen.frames.show()
            try #require(abs(screen.top("title 20") - title) < 0.5)
        }
    }

    @Test("A row moves on while the insets change in every frame")
    func rowMovesWithChangingInsets() throws {
        let screen = try RowScreen(rows: 1...4)
        screen.apply(open: [2], anchor: "title 2")
        let list = screen.list
        for index in 0..<40 {
            screen.frames.show {
                list.contentInset.bottom = CGFloat(index)
            }
        }
        let height = try #require(list.frame(ofItem: "body 2")).height
        #expect(abs(screen.top("title 3") - screen.top("title 2") - height - 40) < 0.5)
    }

    @Test("The height of a view counts for a reader at the end, and not its estimate")
    func viewIsHigherThanExpected() async throws {
        let screen = try RowScreen(rows: 1...3, answer: 8)
        screen.scrollToEnd()
        try await screen.stream(1)
        screen.frames.showAll()
        let title = screen.top("title 3")
        let body = UIHostingConfiguration { Color.orange.frame(height: 400) }.margins(.all, 0)
        screen.views[3] = .init(id: "body 3", view: body, estimatedHeight: 0)
        screen.apply(open: [3], anchor: "title 3")
        for _ in 0..<60 {
            try await screen.stream(1)
            screen.frames.show()
        }
        #expect(abs(screen.top("title 3") - title) < 0.5)
        #expect(try #require(screen.list.frame(ofItem: "body 3")).height == 400)
    }

    @Test("A reader at the end stays there while the app opens and closes a row above")
    func readerStaysAtTheEnd() async throws {
        let screen = try RowScreen(rows: 1...3, answer: 8)
        screen.scrollToEnd()
        try await screen.stream(1)
        screen.frames.showAll()
        for open in [[3], []] {
            let title = screen.top("title 3")
            screen.apply(open: open)
            var count = 0
            while screen.frames.isWaiting, count < 600 {
                screen.frames.show()
                try #require(abs(screen.restBelow) < 0.5)
                count += 1
            }
            #expect(count > 15 && count < 60)
            #expect(abs(screen.top("title 3") - title) > 100)
        }
    }

    @Test("A last row with new text opens at the end, and the content never goes past it")
    func lastRowOpensAtTheEnd() async throws {
        let screen = try RowScreen(rows: 1...3, answer: 20)
        screen.list.contentInset.bottom = 120
        screen.window.layoutIfNeeded()
        screen.scrollToEnd()
        try await screen.stream(1)
        screen.frames.showAll()
        let log = MarkdownDocument(ListScreen.text(7), isComplete: false)
        let title = MarkdownScrollView.Section(id: "log", items: [screen.title(of: 7)])
        var row = title
        row.items.append(.init(id: "log", document: log))
        screen.apply(open: [], more: [title])
        screen.frames.showAll()
        screen.scrollToEnd()
        screen.apply(open: [], more: [row])
        var count = 0
        while screen.frames.isWaiting, count < 600 {
            screen.frames.show()
            try #require(screen.restBelow > -0.5)
            count += 1
        }
        #expect(count > 15 && abs(screen.restBelow) < 0.5)
    }

    @Test("A keyboard that comes up while a row opens does not take the reader past the content")
    func contentGoesOnlyToItsEnd() async throws {
        let screen = try RowScreen(rows: 1...8, answer: 1)
        try await screen.stream(1)
        screen.scrollToEnd()
        screen.apply(open: [8], anchor: "title 8")
        for _ in 0..<3 {
            screen.frames.show()
        }
        screen.list.contentInset.bottom = 300
        screen.window.layoutIfNeeded()
        var count = 0
        while screen.frames.isWaiting, count < 600 {
            try #require(screen.restBelow > -0.5)
            screen.frames.show()
            count += 1
        }
        #expect(count > 10)
    }

    @Test("The text of a reader stays while the app opens and closes a row above the screen")
    func textStaysBelowARow() async throws {
        let screen = try RowScreen(rows: 1...3, answer: 20)
        await screen.settle()
        screen.scroll(to: 400)
        let earlier = screen.top("answer")
        try #require(earlier < 0)
        for open in [[2], []] {
            screen.apply(open: open)
            while screen.frames.isWaiting {
                screen.frames.show()
                try #require(abs(screen.top("answer") - earlier) < 0.5)
            }
        }
    }

    @Test("The text of a reader in an open body stays while the body grows and its row moves")
    func textStaysInAGrowingBody() async throws {
        let screen = try RowScreen(rows: 1...3, answer: 20)
        screen.body(of: 2).append("\n\n" + ListScreen.text(2, paragraphs: 20))
        screen.apply(open: [2], anchor: "title 2")
        await screen.settle()
        screen.scroll(to: 500)
        let earlier = screen.top("body 2")
        screen.apply(open: [1, 2])
        for _ in 0..<30 {
            screen.body(of: 2).append(" More words for the end of the text.")
            screen.window.layoutIfNeeded()
            screen.frames.show()
            try #require(abs(screen.top("body 2") - earlier) < 0.5)
        }
    }

    @Test("A reader in a body that closes ends at its title, also if the call names it")
    func bodyClosesAroundTheReader() async throws {
        let screen = try RowScreen(rows: 1...3, answer: 20)
        screen.body(of: 2).append("\n\n" + ListScreen.text(2, paragraphs: 20))
        screen.apply(open: [2], anchor: "title 2")
        await screen.settle()
        screen.scroll(to: 500)
        screen.apply(open: [], anchor: "title 2")
        screen.frames.showAll()
        #expect(abs(screen.top("title 2")) < 0.5)
    }

    @Test("A row goes on in a view of another size, and with the keyboard", arguments: [0, 260])
    func rowMovesInAnotherSize(inset: CGFloat) async throws {
        let screen = try RowScreen(rows: 1...6, answer: 20)
        await screen.settle()
        let title = screen.top("title 2")
        screen.apply(open: [2], anchor: "title 2")
        for _ in 0..<5 {
            screen.frames.show()
        }
        let place = screen.top("title 3")
        UIView.animate(withDuration: 0.3) {
            if inset > 0 {
                screen.list.contentInset.bottom = inset
            } else {
                screen.list.frame.size = CGSize(width: 600, height: 360)
            }
            screen.window.layoutIfNeeded()
        }
        #expect(abs(screen.top("title 2") - title) < 0.5)
        #expect(screen.top("title 3") > title + 40)
        #expect(inset == 0 || abs(screen.top("title 3") - place) < 0.5)
        await screen.settle()
        let height = try #require(screen.list.frame(ofItem: "body 2")).height
        #expect(abs(screen.top("title 2") - title) < 0.5)
        #expect(abs(screen.top("title 3") - title - 40 - height) < 0.5)
    }

    @Test("A selection loses the body that closes and keeps the rest")
    func selectionLosesTheBody() throws {
        let screen = try RowScreen(rows: 1...2, answer: 1)
        screen.list.isSelectable = true
        screen.apply(open: [1, 2], anchor: "title 1")
        screen.frames.showAll()
        screen.list.selectAll(nil)
        let list = screen.list
        let all = try #require(list.selectedTextRange.flatMap(list.text))
        #expect(all.contains("Item 1 part") && all.contains("Item 2 part"))
        screen.apply(open: [1], anchor: "title 2")
        let left = try #require(list.selectedTextRange.flatMap(list.text))
        #expect(left.contains("Item 1 part") && !left.contains("Item 2 part"))
        #expect(left.contains("Item 0 part"))
        screen.frames.showAll()
        #expect(list.selectedTextRange.flatMap(list.text) == left)
    }

    @Test("A view shows another configuration in place, and another view for one of another type")
    func viewShowsAnotherConfiguration() throws {
        let screen = try RowScreen(rows: 1...3)
        let earlier = try #require(screen.titleView(of: 1))
        let below = screen.top("title 2")
        screen.titleHeights[1] = 70
        screen.apply(open: [])
        #expect(screen.titleView(of: 1) === earlier)
        #expect(screen.top("title 2") == below + 30)
        let other = UIListContentConfiguration.cell()
        screen.titles[1] = .init(id: "title 1", view: other, estimatedHeight: 40)
        screen.apply(open: [])
        let later = try #require(screen.titleView(of: 1))
        #expect(later !== earlier && !later.isHidden && earlier.isHidden)
    }

    @Test("A body is at its place at once and fades in without motion")
    func bodyFadesIn() throws {
        let screen = try RowScreen(rows: 1...3)
        screen.list.reducesMotion = { true }
        let title = screen.top("title 2")
        screen.apply(open: [2], anchor: "title 2")
        #expect(!screen.frames.isWaiting)
        let body = try #require(screen.list.frame(ofItem: "body 2"))
        #expect(screen.top("title 2") == title)
        #expect(abs(screen.top("title 3") - title - 40 - body.height) < 0.5)
        let view = try #require(screen.bodyView(of: 2))
        #expect(view.layer.animation(forKey: "opacity") != nil && view.layer.mask == nil)
        #expect(screen.titleView(of: 3)?.layer.animation(forKey: "opacity") == nil)
        screen.apply(open: [], anchor: "title 2")
        #expect(screen.top("title 3") == title + 40 && screen.bodyView(of: 2) == nil)
    }

    @Test("A touch below the part of a body that shows goes to the row there")
    func touchGoesToTheNextRow() throws {
        let screen = try RowScreen(rows: 1...4)
        screen.apply(open: [2], anchor: "title 2")
        for _ in 0..<3 {
            screen.frames.show()
        }
        let title = try #require(screen.titleView(of: 3))
        let point = CGPoint(x: title.frame.midX, y: title.frame.midY)
        try #require(screen.bodyView(of: 2)?.frame.contains(point) == true)
        let touched = try #require(screen.list.hitTest(point, with: nil))
        #expect(touched.isDescendant(of: title))
    }

    @Test("Another item can take the document of a body that closes")
    func documentMovesToAnotherItem() throws {
        let screen = try RowScreen(rows: 1...3, answer: 1)
        let list = screen.list
        list.isSelectable = true
        screen.apply(open: [2], anchor: "title 2")
        screen.frames.showAll()
        let document = screen.body(of: 2)
        let copy = MarkdownScrollView.Section(
            id: "copy",
            items: [.init(id: "copy", document: document)]
        )
        screen.apply(open: [], anchor: "title 2", more: [copy])
        screen.frames.show()
        list.selectAll(nil)
        let all = try #require(list.selectedTextRange.flatMap(list.text))
        #expect(all.components(separatedBy: "Item 2 part 0").count == 2)
        #expect(all.contains("Item 9 part 0"))
        screen.frames.showAll()
        #expect(list.selectedTextRange.flatMap(list.text) == all)
        let view = try #require(screen.bodyView(of: 2))
        #expect(view.layer.mask == nil && document.scrollView === screen.list)
        #expect(screen.list.frame(ofItem: "copy")?.minY == view.frame.minY)
    }

    @Test("A selection starts in the text that shows, and not behind it")
    func selectionStartsInWhatShows() throws {
        let screen = try RowScreen(rows: 1...2, answer: 2)
        screen.list.isSelectable = true
        screen.apply(open: [2], anchor: "title 2")
        for _ in 0..<3 {
            screen.frames.show()
        }
        let body = try #require(screen.bodyView(of: 2)).frame
        let answer = try #require(screen.list.frame(ofItem: "answer"))
        let point = CGPoint(x: 20, y: answer.minY + 10)
        try #require(body.contains(point))
        let place = try #require(screen.list.item(nearestTo: point))
        #expect(screen.list.items[place.id]?.id == AnyHashable("answer"))
    }

    @Test("A list that leaves its window lets go of a body that closes")
    func hiddenListClosesAtOnce() throws {
        let screen = try RowScreen(rows: 1...3)
        screen.apply(open: [2], anchor: "title 2")
        screen.frames.showAll()
        screen.apply(open: [], anchor: "title 2")
        screen.frames.show()
        try #require(screen.body(of: 2).scrollView === screen.list)
        screen.list.removeFromSuperview()
        #expect(screen.body(of: 2).scrollView == nil)
        #expect(screen.top("title 3") - screen.top("title 2") == 40)
    }

    @Test("A list that nobody sees opens a row at once")
    func hiddenListOpensAtOnce() throws {
        let screen = try RowScreen(rows: 1...3)
        screen.list.removeFromSuperview()
        screen.apply(open: [2], anchor: "title 2")
        screen.list.layoutIfNeeded()
        let height = try #require(screen.list.frame(ofItem: "body 2")).height
        #expect(abs(screen.top("title 3") - screen.top("title 2") - 40 - height) < 0.5)
        #expect(!screen.frames.isWaiting)
    }

    /// Returns the largest difference between two moves that follow each other.
    private func largestChange(in places: [CGFloat], from start: CGFloat) -> CGFloat {
        let moves = zip(places, [start] + places).map { $0 - $1 }
        return zip(moves.dropFirst(), moves).map { abs($0 - $1) }.max() ?? 0
    }
}

/// A list of rows with a title and a body each, between a question and an answer that still grows.
@MainActor
private final class RowScreen {
    let window: UIWindow
    let list = MarkdownScrollView(frame: .zero)
    let frames: ListFrames
    var titleHeights: [Int: CGFloat] = [:]

    /// Titles in place of the ones that the screen makes.
    var titles: [Int: MarkdownScrollView.Item] = [:]

    /// Bodies that are views and not documents.
    var views: [Int: MarkdownScrollView.Item] = [:]
    private let rows: ClosedRange<Int>
    private let answer: MarkdownDocument
    private let question = MarkdownDocument("Item 0 part 0.", isComplete: true)
    private var bodies: [Int: MarkdownDocument] = [:]

    init(rows: ClosedRange<Int>, answer paragraphs: Int = 0) throws {
        self.rows = rows
        answer = MarkdownDocument(
            ListScreen.text(9, paragraphs: paragraphs),
            isComplete: paragraphs == 0
        )
        frames = ListFrames(of: list)
        window = try makeWindow()
        window.frame = CGRect(x: 0, y: 0, width: 360, height: 600)
        list.contentInsetAdjustmentBehavior = .never
        list.frame = window.bounds
        window.addSubview(list)
        window.isHidden = false
        apply(open: [], isAnimated: false)
    }

    func body(of row: Int) -> MarkdownDocument {
        let body = bodies[row] ?? MarkdownDocument(ListScreen.text(row, paragraphs: 3))
        bodies[row] = body
        return body
    }

    func apply(
        open: [Int],
        anchor: AnyHashable? = nil,
        isAnimated: Bool = true,
        more: [MarkdownScrollView.Section] = []
    ) {
        var sections = [
            MarkdownScrollView.Section(
                id: "question",
                items: [.init(id: "question", document: question)]
            )
        ]
        for row in rows {
            var items = [titles[row] ?? title(of: row)]
            if open.contains(row) {
                items.append(views[row] ?? .init(id: "body \(row)", document: body(of: row)))
            }
            sections.append(.init(id: row, items: items))
        }
        sections.append(.init(id: "answer", items: [.init(id: "answer", document: answer)]))
        list.apply(sections + more, animatingDifferences: isAnimated, anchor: anchor)
        window.layoutIfNeeded()
    }

    func title(of row: Int) -> MarkdownScrollView.Item {
        let height = titleHeights[row] ?? 40
        let view = UIHostingConfiguration { Text("Row \(row)").frame(height: height) }
        return .init(
            id: "title \(row)",
            view: view.margins(.all, 0),
            estimatedHeight: 40
        )
    }

    /// Returns where an item starts on the screen.
    func top(_ id: String) -> CGFloat {
        (list.frame(ofItem: id)?.minY ?? .nan) - list.contentOffset.y
    }

    /// Shows frames until nothing moves, and returns where an item was in each.
    func placesUntilRest(of id: String) -> [CGFloat] {
        var places: [CGFloat] = []
        while frames.isWaiting, places.count < 600 {
            frames.show()
            places.append(top(id))
        }
        return places
    }

    func titleView(of row: Int) -> UIView? {
        view(at: "title \(row)") { $0 is ContentItemView }
    }

    func bodyView(of row: Int) -> UIView? {
        list.subviews.compactMap { $0 as? MarkdownSurfaceView }
            .first { !$0.isHidden && $0.document === body(of: row) }
    }

    private func view(at id: String, where matches: (UIView) -> Bool) -> UIView? {
        guard let frame = list.frame(ofItem: id) else {
            return nil
        }
        return list.subviews.first {
            matches($0) && !$0.isHidden && abs($0.frame.minY - frame.minY) < 0.5
        }
    }

    var restBelow: CGFloat {
        list.contentSize.height + list.contentInset.bottom - list.contentOffset.y
            - list.bounds.height
    }

    func scroll(to offset: CGFloat) {
        list.contentOffset.y = offset
        window.layoutIfNeeded()
    }

    func scrollToEnd() {
        scroll(to: max(0, list.contentOffset.y + restBelow))
    }

    /// Adds paragraphs to the answer.
    func stream(_ paragraphs: Int) async throws {
        answer.append("\n\n" + ListScreen.text(9, paragraphs: paragraphs))
        await answer.storage?.layout.waitForLayout()
        window.layoutIfNeeded()
    }

    /// Waits until every document has its exact height and nothing moves.
    func settle() async {
        for document in [question, answer] + bodies.values {
            await document.storage?.layout.waitForLayout()
        }
        window.layoutIfNeeded()
        frames.showAll()
    }
}
