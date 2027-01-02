import Observation
import SwiftUI
import Testing
import UIKit

@_spi(TextEngine) @testable import RorkMarkdown
@_spi(UIKit) @testable import RorkMarkdownScrollView

@MainActor
@Suite("A scroll view for SwiftUI")
struct MarkdownScrollTests {
    @Test("A text grows in the document that its item has already")
    func textGrowsInItsDocument() throws {
        let screen = try NotesScreen([Note(0, "One", isComplete: false), Note(1, "Two")])
        let documents = screen.documents
        #expect(documents.map(\.text) == ["One", "Two"])
        screen.change { $0.notes[0].text = "One more" }
        #expect(screen.documents.map(ObjectIdentifier.init) == documents.map(ObjectIdentifier.init))
        #expect(documents[0].text == "One more")
        #expect(!documents[0].isComplete)
        screen.change { $0.notes[0].isComplete = true }
        #expect(documents[0].isComplete)
        screen.change { $0.notes[1].text = "caf\u{65}\u{301}" }
        screen.change { $0.notes[1].text = "caf\u{e9}" }
        #expect(documents[1].text.utf8.count == 5)
        screen.change { $0.notes[1].text = "Two" }
        screen.change { $0.notes.swapAt(0, 1) }
        #expect(screen.documents.map(\.text) == ["Two", "One more"])
        #expect(screen.documents[1] === documents[0])
    }

    @Test("Other math delimiters read the texts again")
    func otherMathDelimiters() throws {
        let screen = try NotesScreen([Note(0, "$x$")])
        let document = try #require(screen.documents.first)
        screen.change { $0.hasMath = false }
        #expect(screen.documents.first !== document)
        #expect(screen.documents.first?.mathDelimiters == [])
        #expect(screen.documents.first?.text == "$x$")
    }

    @Test("The first of two items or sections with the same id shows, and the app goes on")
    func repeatedIDs() throws {
        let screen = try NotesScreen([Note(0, "One"), Note(1, "Two"), Note(0, "Again")])
        #expect(screen.documents.map(\.text) == ["One", "Two"])
        screen.change { $0.notes[1].id = 0 }
        #expect(screen.documents.map(\.text) == ["One"])
        screen.change { $0.notes = [Note(2, "Three"), Note(3, "Four")] }
        #expect(screen.documents.map(\.text) == ["Three", "Four"])
    }

    @Test("The first of two items with the same document shows")
    func repeatedDocument() throws {
        let (document, other) = (MarkdownDocument("One"), MarkdownDocument("Two"))
        let screen = try ScrollScreen(
            MarkdownScroll {
                MarkdownScrollView.Section(id: 0) {
                    MarkdownScrollView.Item(id: 0, document: document)
                    MarkdownScrollView.Item(id: 1, document: document)
                    MarkdownScrollView.Item(id: 0, document: other)
                    MarkdownScrollView.Item(id: 2, document: other)
                }
            }
        )
        #expect(screen.ids == [0, 2])
    }

    @Test("A builder takes conditions, loops and arrays")
    func builder() throws {
        func scroll(_ number: Int?) -> MarkdownScroll {
            MarkdownScroll {
                for id in 0..<2 {
                    MarkdownScrollView.Section(id: id) {
                        MarkdownScrollView.Item(id: "title \(id)", markdown: "Title")
                        if id == 1 {
                            MarkdownScrollView.Item(id: "body \(id)", markdown: "Body")
                        }
                    }
                }
                switch number {
                case .some(let number): MarkdownScrollView.Section(id: number) {}
                case nil: [3, 4].map { MarkdownScrollView.Section(id: $0) {} }
                }
            }
        }
        let screen = try ScrollScreen(scroll(nil))
        #expect(screen.ids == ["title 0", "title 1", "body 1"])
        #expect(try ScrollScreen(scroll(8)).ids == ["title 0", "title 1", "body 1"])
    }

    @Test("The reader follows the end after the app sent them there, until they scroll")
    func positionAtTheEnd() throws {
        let screen = try NotesScreen((0..<30).map { Note($0, NotesScreen.text) })
        let list = screen.list
        #expect(list.contentOffset.y == 0)
        screen.change { $0.position.scrollTo(edge: .bottom) }
        #expect(abs(screen.restBelow) < 1)
        screen.change { $0.notes[29].text += "\n\n" + NotesScreen.text }
        screen.frames.showAll()
        #expect(abs(screen.restBelow) < 1)
        #expect(screen.model.position.edge == .bottom)
    }

    @Test(
        "A new item shows after the app sent the reader to the end",
        arguments: [false, true]
    )
    func newItemAtTheEnd(isOneAnimation: Bool) throws {
        let notes = (0..<30).map { Note($0, NotesScreen.text) }
        let screen = try NotesScreen(notes, opensAtEnd: true)
        for id in 30..<32 {
            screen.change { model in
                withAnimation {
                    model.notes.append(Note(id, NotesScreen.text))
                    if isOneAnimation {
                        model.position.scrollTo(edge: .bottom)
                    }
                }
                if !isOneAnimation {
                    model.position.scrollTo(edge: .bottom)
                }
            }
            screen.frames.showAll()
            #expect(abs(screen.restBelow) < 1)
        }
    }

    @Test("The same call goes to the same place again after the reader scrolled")
    func positionAfterAScroll() async throws {
        let screen = try NotesScreen((0..<30).map { Note($0, NotesScreen.text) })
        let list = screen.list
        for _ in 0..<2 {
            screen.change { $0.position.scrollTo(id: 12) }
            #expect(list.frame(ofItem: 12)?.minY == list.contentOffset.y)
            list.contentOffset.y -= 300
            screen.window.layoutIfNeeded()
            screen.change { $0.notes[29].text += " More." }
            #expect(list.frame(ofItem: 12)?.minY != list.contentOffset.y)
            for _ in 0..<100 where screen.model.position != ScrollPosition() {
                await Task.yield()
            }
            #expect(screen.model.position == ScrollPosition())
            screen.window.layoutIfNeeded()
            #expect(list.frame(ofItem: 12)?.minY != list.contentOffset.y)
        }
        screen.change { $0.position.scrollTo(edge: .top) }
        #expect(list.contentOffset.y == 0)
    }

    @Test("A place that the app sets again right after a scroll stays")
    func positionSetAgain() async throws {
        let screen = try NotesScreen((0..<30).map { Note($0, NotesScreen.text) })
        let list = screen.list
        screen.change { $0.position.scrollTo(id: 12) }
        list.contentOffset.y -= 300
        screen.change { $0.position = ScrollPosition() }
        screen.change { $0.position.scrollTo(id: 12) }
        for _ in 0..<20 {
            await Task.yield()
        }
        #expect(screen.model.position.viewID(type: Int.self) == 12)
        #expect(list.frame(ofItem: 12)?.minY == list.contentOffset.y)
    }

    @Test(
        "A place that the app sets again after it loaded its items again counts",
        arguments: [nil, Edge.top]
    )
    func positionAfterAReload(edge: Edge?) throws {
        let notes = (0..<30).map { Note($0, NotesScreen.text) }
        let screen = try NotesScreen(notes)
        screen.change { $0.position.scrollTo(id: 12) }
        screen.change {
            $0.notes = []
            $0.position = edge.map { ScrollPosition(edge: $0) } ?? ScrollPosition()
        }
        screen.change { $0.position.scrollTo(id: 12) }
        screen.change { $0.notes = notes }
        #expect(screen.list.contentOffset.y > 0)
        #expect(screen.list.frame(ofItem: 12)?.minY == screen.list.contentOffset.y)
    }

    @Test("An update that comes while the app makes the content of an item wins")
    func updateWhileContentIsMade() throws {
        let screen = try ListScreen([])
        func sections(
            _ text: String,
            height: CGFloat,
            whileMade change: @escaping () -> Void = {}
        ) -> [MarkdownScrollView.Section] {
            [
                MarkdownScrollView.Section(id: 0) {
                    MarkdownScrollView.Item(id: 0, markdown: text)
                    MarkdownScrollView.Item(id: 1) {
                        let _ = change()
                        Color.teal.frame(height: height)
                    }
                }
            ]
        }
        let list = screen.list
        list.apply(sections("One", height: 20))
        screen.window.layoutIfNeeded()
        var isNested = false
        list.apply(
            sections("Two", height: 40) {
                if !isNested {
                    isNested = true
                    list.apply(sections("Three", height: 60))
                }
            },
            anchor: 1
        )
        screen.window.layoutIfNeeded()
        screen.frames.showAll()
        #expect(isNested)
        #expect(list.order.first.flatMap { list.items[$0]?.content.document }?.text == "Three")
        #expect(list.frame(ofItem: 1)?.height == 60)
    }

    @Test("An update that comes while a text moves the reader wins")
    func updateWhileATextMovesTheReader() throws {
        let screen = try ListScreen([])
        let list = screen.list
        func sections(_ first: String, _ last: String) -> [MarkdownScrollView.Section] {
            [
                MarkdownScrollView.Section(id: 0) {
                    MarkdownScrollView.Item(id: 0, markdown: first)
                    for id in 1..<20 {
                        MarkdownScrollView.Item(id: id, markdown: NotesScreen.text)
                    }
                    MarkdownScrollView.Item(id: 20, markdown: last)
                }
            ]
        }
        list.apply(sections("One", "One"))
        screen.window.layoutIfNeeded()
        list.contentOffset.y = 200
        let scrolls = FinishedScrolls()
        list.delegate = scrolls
        defer { scrolls.onScroll = {} }
        scrolls.onScroll = {
            scrolls.onScroll = {}
            list.apply(sections("Three\n\nThree", "Three"))
        }
        list.apply(sections("Two\n\nTwo", "Two"))
        let texts = list.order.compactMap { list.items[$0]?.content.document?.text }
        #expect(list.contentOffset.y > 200)
        #expect(texts.first == "Three\n\nThree")
        #expect(texts.last == "Three")
    }

    @Test(
        "The state of a SwiftUI view does not go to the view of another item",
        arguments: [false, true]
    )
    func stateStaysWithItsItem(isConfiguration: Bool) throws {
        var starts: [Int: Int] = [:]
        let screen = try ListScreen([])
        let list = screen.list
        func view(_ id: Int) -> some View {
            StateView(id: id) { starts[id] = $0 }.frame(height: 100)
        }
        let items = (0..<100).map { (id: Int) in
            isConfiguration
                ? MarkdownScrollView.Item(id: id, view: UIHostingConfiguration { view(id) })
                : MarkdownScrollView.Item(id: id) { view(id) }
        }
        list.apply(items)
        var views: Set<UIView> = []
        for _ in 0..<12 {
            list.contentOffset.y += 500
            screen.window.layoutIfNeeded()
            views.formUnion(list.subviews.filter { $0 is ContentItemView })
        }
        #expect(starts.count > 50)
        #expect(starts.filter { $0.key != $0.value }.isEmpty)
        #expect(isConfiguration ? views.count > 50 : views.count < 40)
    }

    @Test("A view keeps its state while an item comes above it")
    func stateStaysInAnUpdate() throws {
        var starts: [Int: Int] = [:]
        let screen = try ListScreen([])
        func show(_ ids: [Int], start: Int) {
            let items = ids.enumerated().map { index, id in
                var item = MarkdownScrollView.Item(id: index) {
                    StateView(id: start) { starts[id] = $0 }.frame(height: 100)
                }
                item.id = "note \(id)"
                return item
            }
            screen.list.apply(items)
            screen.window.layoutIfNeeded()
        }
        show([1, 2, 3], start: 0)
        show([4, 1, 2, 3], start: 1)
        #expect(starts == [1: 0, 2: 0, 3: 0, 4: 1])
    }

    @Test("A view starts at the end or at its first position")
    func firstPosition() throws {
        let notes = (0..<30).map { Note($0, NotesScreen.text) }
        let opened = try NotesScreen(notes, opensAtEnd: true)
        #expect(abs(opened.restBelow) < 1)
        let placed = try NotesScreen(notes, position: ScrollPosition(id: 10))
        #expect(placed.list.frame(ofItem: 10)?.minY == placed.list.contentOffset.y)
        let loaded = try NotesScreen([], position: ScrollPosition(id: 10))
        loaded.change { $0.notes = notes }
        #expect(loaded.list.contentOffset.y > 0)
        #expect(loaded.list.frame(ofItem: 10)?.minY == loaded.list.contentOffset.y)
        let loadedAtEnd = try NotesScreen([], position: ScrollPosition(edge: .bottom))
        loadedAtEnd.change { $0.notes = notes }
        #expect(loadedAtEnd.list.contentOffset.y > 0)
        #expect(abs(loadedAtEnd.restBelow) < 1)
    }

    @Test("Rows open in an animation of the app and are there at once without one")
    func changesAnimate() throws {
        let screen = try NotesScreen((0..<3).map { Note($0, "Title") })
        screen.change { $0.notes.insert(Note(3, NotesScreen.text), at: 1) }
        #expect(!screen.list.layout.isAnimating)
        screen.change { model in
            withAnimation { model.notes.insert(Note(4, NotesScreen.text), at: 1) }
        }
        #expect(screen.list.layout.isAnimating)
        screen.frames.showAll()
        #expect(!screen.list.layout.isAnimating)
    }

    @Test("The anchor of a transaction stays where the reader sees it")
    func anchorStays() throws {
        let screen = try NotesScreen((0..<30).map { Note($0, "Title \($0)") }, opensAtEnd: true)
        let list = screen.list
        func top() throws -> CGFloat {
            try #require(list.frame(ofItem: 28)).minY - list.contentOffset.y
        }
        let place = try top()
        var transaction = Transaction(animation: .default)
        transaction.markdownScrollAnchor = 28
        screen.change { model in
            withTransaction(transaction) {
                model.notes.insert(Note(40, NotesScreen.text), at: 29)
            }
        }
        #expect(list.layout.isAnimating)
        screen.frames.showAll()
        #expect(try abs(top() - place) < 1)
        #expect(screen.restBelow > 1)
    }

    @Test("The anchor stays where the reader sees it while the text below it gets longer")
    func anchorStaysAboveALongerText() async throws {
        let screen = try NotesScreen((0..<30).map { Note($0, "Title \($0)") }, opensAtEnd: true)
        let list = screen.list
        func top() throws -> CGFloat {
            try #require(list.frame(ofItem: 28)).minY - list.contentOffset.y
        }
        let place = try top()
        var transaction = Transaction(animation: .default)
        transaction.markdownScrollAnchor = 28
        screen.change { model in
            withTransaction(transaction) {
                model.notes[29].text += "\n\n" + NotesScreen.text
            }
        }
        await screen.documents.last?.storage?.layout.waitForLayout()
        screen.window.layoutIfNeeded()
        screen.frames.showAll()
        #expect(try abs(top() - place) < 1)
        #expect(screen.restBelow > 1)
    }

    @Test("The anchor stays where the reader sees it while its own view gets higher")
    func anchorStaysAtTheTopOfAHigherView() throws {
        let screen = try ListScreen([])
        let list = screen.list
        func show(height: CGFloat, _ text: String, anchor: AnyHashable? = nil) {
            let sections = (0..<32).map { (id: Int) in
                MarkdownScrollView.Section(id: id) {
                    switch id {
                    case 30:
                        MarkdownScrollView.Item(id: id) { Color.teal.frame(height: height) }
                    case 31:
                        MarkdownScrollView.Item(id: id, markdown: text, isComplete: false)
                    default:
                        MarkdownScrollView.Item(id: id, markdown: "Title")
                    }
                }
            }
            list.apply(sections, animatingDifferences: anchor != nil, anchor: anchor)
            screen.window.layoutIfNeeded()
        }
        func top() throws -> CGFloat {
            try #require(list.frame(ofItem: 30)).minY - list.contentOffset.y
        }
        list.opensAtEnd = true
        show(height: 20, "One")
        show(height: 20, "One two")
        screen.frames.showAll()
        let place = try top()
        show(height: 200, "One two", anchor: 30)
        screen.frames.showAll()
        #expect(list.frame(ofItem: 30)?.height == 200)
        #expect(try abs(top() - place) < 1)
    }

    @Test(
        "The anchor stays where the reader sees it while the row above it closes",
        arguments: [false, true],
        [false, true]
    )
    func anchorStaysBelowARowThatCloses(hasTexts: Bool, isAnimated: Bool) async throws {
        let screen = try ListScreen([])
        let list = screen.list
        var tops: [CGFloat] = []
        func show(open: Int, anchor: AnyHashable? = nil) async throws {
            let sections = (0..<60).map { (id: Int) in
                MarkdownScrollView.Section(id: id) {
                    if hasTexts {
                        let text = id == open ? "Title\n\n" + ListScreen.text(id) : "Title"
                        MarkdownScrollView.Item(id: id, markdown: text)
                    } else {
                        MarkdownScrollView.Item(id: id) {
                            Color.teal.frame(height: id == open ? 200 : 20)
                        }
                    }
                }
            }
            list.apply(sections, animatingDifferences: isAnimated, anchor: anchor)
            for document in list.order.compactMap({ list.items[$0]?.content.document }) {
                await document.storage?.layout.waitForLayout()
            }
            screen.window.layoutIfNeeded()
            let number = try #require(list.order.dropFirst(32).first)
            for _ in 0..<600 {
                let place = try #require(list.layout.place(of: number))
                tops.append(place.shownFrame.minY - list.contentOffset.y)
                guard screen.frames.isWaiting else {
                    return
                }
                screen.frames.show()
            }
        }
        try await show(open: 30)
        list.contentOffset.y = try #require(list.frame(ofItem: 29)).minY
        screen.window.layoutIfNeeded()
        let place = try #require(list.frame(ofItem: 32)).minY - list.contentOffset.y
        tops = []
        try await show(open: 32, anchor: 32)
        #expect(tops.allSatisfy { abs($0 - place) < 1 })
        #expect(tops.count > (isAnimated && !hasTexts ? 10 : 0))
        #expect(try #require(list.frame(ofItem: 32)).height > 100)
    }

    @Test(
        "The anchor stays at the end of the content while one row closes and another one opens",
        arguments: [false, true]
    )
    func anchorStaysAtTheEnd(isAnimated: Bool) throws {
        let screen = try ListScreen([])
        let list = screen.list
        list.opensAtEnd = true
        list.apply(Self.rows(0..<30, bodyBelow: 29), animatingDifferences: false)
        screen.window.layoutIfNeeded()
        let place = try #require(list.frame(ofItem: 28)).minY - list.contentOffset.y
        list.apply(
            Self.rows(0..<30, bodyBelow: 28),
            animatingDifferences: isAnimated,
            anchor: 28
        )
        screen.window.layoutIfNeeded()
        screen.frames.showAll()
        #expect(try abs(#require(list.frame(ofItem: 28)).minY - list.contentOffset.y - place) < 1)
    }

    @Test(
        "The anchor stays where the reader sees it while a row opens above it",
        arguments: [false, true]
    )
    func anchorStaysBelowANewView(isAnimated: Bool) throws {
        let screen = try ListScreen([])
        let list = screen.list
        list.apply(Self.rows(0..<60, bodyBelow: nil), animatingDifferences: false)
        screen.window.layoutIfNeeded()
        list.contentOffset.y = 410
        screen.window.layoutIfNeeded()
        let place = try #require(list.frame(ofItem: 30)).minY - list.contentOffset.y
        list.apply(
            Self.rows(0..<60, bodyBelow: 25),
            animatingDifferences: isAnimated,
            anchor: 30
        )
        screen.window.layoutIfNeeded()
        screen.frames.showAll()
        #expect(try abs(#require(list.frame(ofItem: 30)).minY - list.contentOffset.y - place) < 1)
    }

    @Test("The anchor of the newest update wins over one whose text is not ready")
    func newestAnchorWins() async throws {
        let screen = try ListScreen([])
        let list = screen.list
        func show(hasBody: Bool, isLong: Bool, anchor: AnyHashable? = nil) {
            let text = "Title" + (isLong ? "\n\n" + ListScreen.text(0) : "")
            let item = MarkdownScrollView.Section(id: "text") {
                MarkdownScrollView.Item(id: "text", markdown: text)
            }
            let rows = Self.rows(0..<60, bodyBelow: hasBody ? 22 : nil)
            let sections = Array(rows[..<22]) + [item] + Array(rows[22...])
            list.apply(sections, animatingDifferences: false, anchor: anchor)
            screen.window.layoutIfNeeded()
        }
        show(hasBody: true, isLong: false)
        list.contentOffset.y = 400
        screen.window.layoutIfNeeded()
        show(hasBody: true, isLong: true, anchor: 21)
        let place = try #require(list.frame(ofItem: 24)).minY - list.contentOffset.y
        show(hasBody: false, isLong: true, anchor: 24)
        for document in list.order.compactMap({ list.items[$0]?.content.document }) {
            await document.storage?.layout.waitForLayout()
        }
        screen.window.layoutIfNeeded()
        #expect(try #require(list.frame(ofItem: "text")).height > 100)
        #expect(try abs(#require(list.frame(ofItem: 24)).minY - list.contentOffset.y - place) < 1)
    }

    /// Returns titles of 20 points, one of them with a body of 200 points below it.
    private static func rows(
        _ ids: Range<Int>,
        bodyBelow open: Int?
    ) -> [MarkdownScrollView.Section] {
        ids.map { (id: Int) in
            MarkdownScrollView.Section(id: id) {
                MarkdownScrollView.Item(id: id) { Color.teal.frame(height: 20) }
                if id == open {
                    MarkdownScrollView.Item(id: "body \(id)") { Color.red.frame(height: 200) }
                }
            }
        }
    }

    @Test("A scroll of the reader wins over an anchor whose row is not ready")
    func scrollEndsTheAnchor() async throws {
        let screen = try ListScreen([])
        let list = screen.list
        func show(open: Int?, anchor: AnyHashable? = nil) {
            let sections = (0..<60).map { (id: Int) in
                MarkdownScrollView.Section(id: id) {
                    let text = id == open ? "Title\n\n" + ListScreen.text(id) : "Title"
                    MarkdownScrollView.Item(id: id, markdown: text)
                }
            }
            list.apply(sections, animatingDifferences: false, anchor: anchor)
            screen.window.layoutIfNeeded()
        }
        show(open: nil)
        list.contentOffset.y = 200
        screen.window.layoutIfNeeded()
        let top = try #require(list.visibleItemIDs.first)
        show(open: 15, anchor: 20)
        list.contentOffset.y += 5
        let place = try #require(list.frame(ofItem: top)).minY - list.contentOffset.y
        for document in list.order.compactMap({ list.items[$0]?.content.document }) {
            await document.storage?.layout.waitForLayout()
        }
        screen.window.layoutIfNeeded()
        #expect(try #require(list.frame(ofItem: 15)).height > 100)
        #expect(try abs(#require(list.frame(ofItem: top)).minY - list.contentOffset.y - place) < 1)
    }

    @Test("The texts and the views take the environment of the view around them")
    func environmentReachesItems() throws {
        let screen = try NotesScreen([Note(0, "One")])
        let document = try #require(screen.documents.first)
        let list = screen.list
        #expect(document.appearance?.theme.font == .body)
        #expect(screen.model.latestName == "first")
        #expect(list.isSelectable)
        screen.change {
            $0.font = .largeTitle
            $0.name = "second"
            $0.isSelectable = false
            $0.direction = .rightToLeft
        }
        #expect(document.appearance?.theme.font == .largeTitle)
        #expect(screen.model.latestName == "second")
        #expect(!list.isSelectable)
        #expect(list.effectiveUserInterfaceLayoutDirection == .rightToLeft)
        #expect(document.appearance?.theme.layoutDirection == .rightToLeft)
    }

    @Test("A view of the app is as high as it needs, and its height changes with it")
    func viewHasItsHeight() throws {
        let screen = try NotesScreen([Note(0, "One")])
        #expect(screen.list.frame(ofItem: "view")?.height == 20)
        #expect(screen.list.frame(ofItem: "view")?.width == 360)
        screen.change { $0.height = 90 }
        screen.frames.showAll()
        #expect(screen.list.frame(ofItem: "view")?.height == 90)
    }

    @Test("The actions with ids win over those for every text")
    func actionsOfTheApp() throws {
        var calls: [String] = []
        var url: URL?
        func scroll(hasOwnActions: Bool) -> some View {
            var scroll = MarkdownScroll {
                MarkdownScrollView.Section(id: 0) {
                    MarkdownScrollView.Item(id: 7, markdown: "- [ ] Milk")
                }
            }
            if hasOwnActions {
                scroll =
                    scroll
                    .taskAction { _, id in calls.append("task of \(id)") }
                    .editMenu { _, ids, _ in
                        calls.append("menu of \(ids.map(\.description))")
                        return nil
                    }
            }
            return
                scroll
                .markdownTaskAction { _ in calls.append("task") }
                .markdownEditMenu { _, _ in
                    calls.append("menu")
                    return nil
                }
                .environment(
                    \.openURL,
                    OpenURLAction {
                        url = $0
                        return .handled
                    }
                )
        }
        let screen = try ScrollScreen(scroll(hasOwnActions: false))
        let list = screen.list
        func run() throws {
            let surface = try #require(list.documentViews.values.first)
            let box = try #require(surface.accessibilityElements?.first as? UIAccessibilityElement)
            #expect(box.accessibilityActivate())
            _ = list.editMenuProvider?(list, MarkdownSelection(text: "", markdown: ""), [7], [])
        }
        try run()
        screen.show(scroll(hasOwnActions: true))
        try run()
        #expect(calls == ["task", "menu", "task of 7", "menu of [\"7\"]"])
        let address = try #require(URL(string: "https://example.com"))
        list.linkHandler?(list, address, 7)
        #expect(url == address)
    }

    @Test("The content starts and ends at the edges of the bars around it")
    func contentKeepsOutOfBars() throws {
        let scroll = MarkdownScroll(opensAtEnd: true) {
            MarkdownScrollView.Section(id: 0) {
                for id in 0..<30 {
                    MarkdownScrollView.Item(id: id, markdown: NotesScreen.text)
                }
            }
        }
        let screen = try ScrollScreen(
            scroll
                .safeAreaInset(edge: .top, spacing: 0) { Color.red.frame(height: 50) }
                .safeAreaInset(edge: .bottom, spacing: 0) { Color.red.frame(height: 70) }
        )
        let list = screen.list
        let safeArea = screen.window.safeAreaInsets
        #expect(list.frame == screen.window.bounds)
        #expect(list.adjustedContentInset.top == safeArea.top + 50)
        #expect(list.adjustedContentInset.bottom == safeArea.bottom + 70)
        #expect(abs(screen.restBelow + safeArea.bottom + 70) < 1)
    }

    @Test("A rectangle of SwiftUI gives the background its color and its corners")
    func backgroundOfASection() throws {
        let section = MarkdownScrollView.Section(id: 0) {}
            .background(.red, in: RoundedRectangle(cornerRadius: 12))
        let background = try #require(section.background)
        #expect(background.cornerRadius == 12)
        #expect(background.backgroundColor == UIColor(.red))
    }
}

/// A text of the app.
private struct Note {
    var id: Int
    var text: String
    var isComplete: Bool

    init(_ id: Int, _ text: String, isComplete: Bool = true) {
        self.id = id
        self.text = text
        self.isComplete = isComplete
    }
}

/// A scroll view of SwiftUI in a window, whose frames a test shows.
@MainActor
private class ScrollScreen {
    let window: UIWindow
    let list: MarkdownScrollView
    let frames: ListFrames
    private let host: UIHostingController<AnyView>

    init(_ view: some View) throws {
        window = try makeWindow()
        window.frame = CGRect(x: 0, y: 0, width: 360, height: 600)
        host = UIHostingController(rootView: AnyView(view))
        window.rootViewController = host
        window.isHidden = false
        window.layoutIfNeeded()
        list = try #require(Self.list(in: window))
        frames = ListFrames(of: list)
        frames.time = CACurrentMediaTime()
        window.layoutIfNeeded()
    }

    private static func list(in view: UIView) -> MarkdownScrollView? {
        view as? MarkdownScrollView ?? view.subviews.lazy.compactMap(list(in:)).first
    }

    func show(_ view: some View) {
        host.rootView = AnyView(view)
        window.layoutIfNeeded()
    }

    var ids: [AnyHashable] {
        list.order.compactMap { list.items[$0]?.id }
    }

    var documents: [MarkdownDocument] {
        list.order.compactMap { list.items[$0]?.content.document }
    }

    var restBelow: CGFloat {
        list.contentSize.height - list.contentOffset.y - list.bounds.height
    }
}

/// A scroll view of SwiftUI with notes that a test changes.
@MainActor
private final class NotesScreen: ScrollScreen {
    static let text = "Some words that fill more than one line on a phone, so that the text wraps."

    @MainActor
    @Observable
    final class Model {
        var notes: [Note]
        var position: ScrollPosition
        var hasMath = true
        var isSelectable = true
        var font = Font.body
        var name = "first"
        var height: CGFloat = 20
        var direction = LayoutDirection.leftToRight
        @ObservationIgnored var latestName = ""

        init(_ notes: [Note], _ position: ScrollPosition) {
            self.notes = notes
            self.position = position
        }
    }

    let model: Model

    init(
        _ notes: [Note],
        position: ScrollPosition = ScrollPosition(),
        opensAtEnd: Bool = false
    ) throws {
        model = Model(notes, position)
        try super.init(NotesView(model: model, opensAtEnd: opensAtEnd).ignoresSafeArea())
    }

    /// Changes what the app shows.
    func change(_ change: (Model) -> Void) {
        change(model)
        window.layoutIfNeeded()
    }
}

private struct NotesView: View {
    @Bindable var model: NotesScreen.Model
    let opensAtEnd: Bool

    var body: some View {
        MarkdownScroll(position: $model.position, opensAtEnd: opensAtEnd) {
            for note in model.notes {
                MarkdownScrollView.Section(id: note.id) {
                    MarkdownScrollView.Item(
                        id: note.id,
                        markdown: note.text,
                        isComplete: note.isComplete
                    )
                }
            }
            if model.notes.count == 1 {
                MarkdownScrollView.Section(id: "view") {
                    MarkdownScrollView.Item(id: "view") {
                        NameView(model: model).frame(height: model.height)
                    }
                }
            }
        }
        .font(model.font)
        .markdownMathDelimiters(model.hasMath ? .all : [])
        .environment(\.markdownAllowsTextSelection, model.isSelectable)
        .environment(\.noteName, model.name)
        .environment(\.layoutDirection, model.direction)
    }
}

/// A view that tells which name its environment has.
private struct NameView: View {
    let model: NotesScreen.Model
    @Environment(\.noteName) private var name

    var body: some View {
        model.latestName = name
        return Color.teal
    }
}

/// A view that tells with which id its state began.
private struct StateView: View {
    private let report: (Int) -> Void
    @State private var start: Int

    init(id: Int, report: @escaping (Int) -> Void) {
        self.report = report
        _start = State(initialValue: id)
    }

    var body: some View {
        let _ = report(start)
        Color.teal
    }
}

extension EnvironmentValues {
    @Entry fileprivate var noteName = ""
}
