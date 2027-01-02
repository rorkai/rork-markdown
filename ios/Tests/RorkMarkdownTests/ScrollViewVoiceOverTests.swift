import SwiftUI
import Testing
import UIKit

@_spi(TextEngine) @testable import RorkMarkdown
@testable import RorkMarkdownScrollView

@MainActor
@Suite("VoiceOver in a scroll view of its own")
struct ScrollViewVoiceOverTests {
    @Test("While VoiceOver runs, the items up to a screen beside those on the screen have views")
    func itemsBesideTheScreenHaveViews() async throws {
        let screen = try ListScreen(Array(1...30))
        let list = screen.list
        screen.documents[15]?.append("\n\n" + ListScreen.text(15, paragraphs: 60))
        await screen.settle()
        #expect(!list.isAccessibilityElement)
        for item in [8, 15] {
            let frame = try #require(list.frame(ofItem: item))
            screen.scroll(to: frame.midY)
            #expect(shownItems(of: list) == list.visibleItems.map { $0.id as? Int })
            list.isVoiceOverRunning = { true }
            NotificationCenter.default.post(
                name: UIAccessibility.voiceOverStatusDidChangeNotification,
                object: nil
            )
            screen.window.layoutIfNeeded()
            let frames = list.visibleItems.map(\.frame)
            let top = frames[0].minY - 600
            let bottom = frames[frames.count - 1].maxY + 600
            let near = (1...30).filter { item in
                list.frame(ofItem: item).map { $0.maxY > top && $0.minY < bottom } ?? false
            }
            #expect(shownItems(of: list) == near)
            #expect(near.contains(item - 1) && near.contains(item + 1))
            list.isVoiceOverRunning = { false }
            screen.scroll(to: 0)
        }
    }

    @Test(
        "A growing text moves what VoiceOver reads off the screen, and the reader goes on from there",
        arguments: ["text", "table", "view"]
    )
    func elementStaysOffTheScreen(kind: String) async throws {
        let screen = try ListScreen([])
        let list = screen.list
        list.isVoiceOverRunning = { true }
        let view = UIHostingConfiguration { Text("Weather").frame(height: 60) }
        let text = kind == "table" ? "| Day | Rain |\n|---|---|\n| Monday | 4 mm |" : "A walk."
        list.apply([
            kind == "view"
                ? .init(id: 1, view: view, estimatedHeight: 60)
                : screen.item(1, text: text, isComplete: true),
            screen.item(2, text: ListScreen.text(2)),
            screen.item(3, text: ListScreen.text(3)),
            screen.item(4, text: ListScreen.text(4)),
        ])
        screen.window.layoutIfNeeded()
        await screen.settle()
        let number = try #require(list.order.first)
        func viewOfItem() -> UIView? {
            list.documentViews[number] ?? list.contentViews[number]
        }
        let holder = try #require(viewOfItem())
        let element = try #require(self.element(in: holder, kind: kind))
        list.elementThatVoiceOverReads = { element }
        for item in [3, 4] {
            screen.documents[item]?.append("\n\n" + ListScreen.text(item, paragraphs: 60))
            await screen.settle()
        }
        screen.scroll(to: list.contentSize.height - 600)
        await screen.settle()
        try #require(list.contentOffset.y > 3_000)
        #expect(holder.superview === list && !holder.isHidden)
        #expect(viewOfItem() === holder && shownItems(of: list).contains(2))
        #expect(self.element(in: holder, kind: kind) === element)
        list.elementThatVoiceOverReads = { nil }
        screen.scroll(to: list.contentOffset.y - 1)
        #expect(viewOfItem() == nil)
    }

    @Test("VoiceOver hears of items that come and go, and leaves the body of a row that closes")
    func voiceOverHearsOfItems() async throws {
        let screen = try ListScreen([])
        let list = screen.list
        var calls: [UIView?] = []
        var element: Any?
        list.isVoiceOverRunning = { true }
        list.postLayoutChange = { calls.append($0) }
        list.elementThatVoiceOverReads = { element }
        func show(isOpen: Bool) throws -> MarkdownSurfaceView? {
            let title = screen.item(1, text: "Title", isComplete: true)
            let items = isOpen ? [title, screen.item(2, isComplete: true)] : [title]
            list.apply(
                [.init(id: 1, items: items), .init(id: 2, items: [screen.item(3)])],
                animatingDifferences: true,
                anchor: 1
            )
            #expect(calls.isEmpty)
            screen.window.layoutIfNeeded()
            return list.documentViews.values.first { $0.document === screen.documents[2] }
        }
        _ = try show(isOpen: false)
        #expect(calls == [nil])
        calls = []
        let body = try #require(try show(isOpen: true))
        #expect(calls == [nil] && elements(of: list)[1] === body)
        calls = []
        screen.documents[3]?.append("\n\n" + ListScreen.text(3))
        _ = try show(isOpen: true)
        #expect(calls.isEmpty)
        await screen.settle()
        #expect(calls == [nil])
        calls = []
        element = body.accessibilityElements?.last
        #expect(try show(isOpen: false) === body)
        #expect(!elements(of: list).contains(body))
        let title = list.documentViews.values.first { $0.document === screen.documents[1] }
        #expect(calls == [title])
        calls = []
        #expect(try show(isOpen: true) === body)
        #expect(calls == [nil] && elements(of: list)[1] === body)
    }

    @Test("VoiceOver goes on in the new view of an item that shows something else")
    func voiceOverStaysWithTheItem() throws {
        let screen = try ListScreen([])
        let list = screen.list
        var calls: [UIView?] = []
        var element: Any?
        list.isVoiceOverRunning = { true }
        list.postLayoutChange = { calls.append($0) }
        list.elementThatVoiceOverReads = { element }
        func show(_ item: MarkdownScrollView.Item) throws -> UIView {
            calls = []
            list.apply([screen.item(1, isComplete: true), item] + others)
            screen.window.layoutIfNeeded()
            let view = try #require(elements(of: list).dropFirst().first)
            element = self.element(in: view, kind: "text")
            return view
        }
        let others = (3...5).map { item in
            screen.item(item, text: ListScreen.text(item, paragraphs: 40), isComplete: true)
        }
        let text = Text("Loading")
        let loading = UIHostingConfiguration { text }
        let first = try show(.init(id: 2, view: loading, estimatedHeight: 40))
        #expect(try show(.init(id: 2, view: loading, estimatedHeight: 40)) === first)
        #expect(calls.isEmpty)
        let picture = UIHostingConfiguration { Image(systemName: "map") }
        let second = try show(.init(id: 2, view: picture, estimatedHeight: 40))
        #expect(second !== first && calls == [second])
        let third = try show(.init(id: 2, document: MarkdownDocument("Done.")))
        #expect(third is MarkdownSurfaceView && calls == [third])
        let fourth = try show(.init(id: 2, document: MarkdownDocument("Done again.")))
        #expect(calls == [fourth])
        screen.scroll(to: list.contentSize.height - 600)
        try #require(list.contentOffset.y > 4_000)
        let fifth = try show(.init(id: 2, document: MarkdownDocument("Done at last.")))
        #expect(calls == [fifth])
    }

    @Test("VoiceOver goes to the closest item above a document that another list takes")
    func voiceOverStaysWithTheList() throws {
        let screen = try ListScreen([1, 2, 3])
        let other = try ListScreen([])
        let list = screen.list
        var calls: [UIView?] = []
        list.isVoiceOverRunning = { true }
        list.postLayoutChange = { calls.append($0) }
        let document = screen.documents[2]
        let read = list.documentViews.values.first { $0.document === document }
        let element = read?.accessibilityElements?.first
        list.elementThatVoiceOverReads = { element }
        other.list.apply([.init(id: 1, document: try #require(document))])
        screen.window.layoutIfNeeded()
        let first = list.documentViews.values.first { $0.document === screen.documents[1] }
        #expect(calls == [first])
    }

    @Test("VoiceOver stays in a body that opens again at once, and hears nothing once it stops")
    func severalChangesCountAsOne() throws {
        let screen = try ListScreen([])
        let list = screen.list
        var calls: [UIView?] = []
        var element: Any?
        list.isVoiceOverRunning = { true }
        list.postLayoutChange = { calls.append($0) }
        list.elementThatVoiceOverReads = { element }
        func apply(_ ids: [Int]) {
            let items = ids.map { screen.item($0, text: "Item \($0)", isComplete: true) }
            list.apply([.init(id: 1, items: items)], animatingDifferences: true)
        }
        apply([1, 2, 3])
        screen.window.layoutIfNeeded()
        func view(_ item: Int) -> MarkdownSurfaceView? {
            list.documentViews.values.first { $0.document === screen.documents[item] }
        }
        element = view(3)?.accessibilityElements?.first
        calls = []
        apply([1, 2])
        apply([1, 2, 3])
        screen.window.layoutIfNeeded()
        #expect(calls == [nil])
        calls = []
        apply([1, 2])
        apply([1])
        screen.window.layoutIfNeeded()
        #expect(calls == [view(1)])
        calls = []
        apply([1, 2])
        list.isVoiceOverRunning = { false }
        screen.window.layoutIfNeeded()
        list.isVoiceOverRunning = { true }
        screen.scroll(to: 1)
        #expect(calls.isEmpty)
    }

    @Test("VoiceOver offers Copy for a text in a list whose text the reader can select")
    func textHasCopy() throws {
        let screen = try ListScreen([1])
        screen.list.isSelectable = false
        let view = try #require(screen.list.documentViews.values.first)
        let element = try #require(self.element(in: view, kind: "text"))
        #expect(element.accessibilityCustomActions == nil)
        screen.list.isSelectable = true
        #expect(element.accessibilityCustomActions?.map(\.name) == ["Copy"])
    }

    @Test("VoiceOver hears of the first items once the list has a width and a window")
    func firstItemsWaitForAWidth() throws {
        let screen = try ListScreen([])
        let list = screen.list
        var calls: [UIView?] = []
        list.isVoiceOverRunning = { true }
        list.postLayoutChange = { calls.append($0) }
        list.frame.size.width = 0
        list.apply((1...50).map { screen.item($0, margins: .zero) })
        screen.window.layoutIfNeeded()
        #expect(list.documentViews.isEmpty && calls.isEmpty)
        list.removeFromSuperview()
        list.frame.size.width = 360
        list.layoutIfNeeded()
        #expect(calls.isEmpty)
        screen.window.addSubview(list)
        list.setNeedsLayout()
        screen.window.layoutIfNeeded()
        #expect(calls == [nil] && !list.documentViews.isEmpty)
    }

    @Test("VoiceOver goes from a body that closes to its title, also if that is far away now")
    func voiceOverGoesToAFarTitle() async throws {
        let screen = try ListScreen([])
        let list = screen.list
        list.isVoiceOverRunning = { true }
        func text(_ id: Int) -> MarkdownScrollView.Item {
            screen.item(id, text: ListScreen.text(id), isComplete: true)
        }
        func show(_ first: [Int], then others: [Int]) {
            list.apply(
                [.init(id: 1, items: first.map(text)), .init(id: 2, items: others.map(text))],
                animatingDifferences: true
            )
            screen.window.layoutIfNeeded()
        }
        func view(_ item: Int) -> MarkdownSurfaceView? {
            list.documentViews.values.first { $0.document === screen.documents[item] }
        }
        show([1, 2, 3], then: Array(4...20))
        await screen.settle()
        let element = view(3)?.accessibilityElements?.first
        list.elementThatVoiceOverReads = { element }
        var calls: [UIView?] = []
        list.postLayoutChange = { calls.append($0) }
        show([1], then: Array(4...20) + [2])
        #expect(view(2) != nil && calls == [view(2)])
    }

    private func elements(of list: MarkdownScrollView) -> [UIView] {
        list.accessibilityElements?.compactMap { $0 as? UIView } ?? []
    }

    /// Returns the last element in the view of an item.
    private func element(in view: UIView, kind: String) -> NSObject? {
        guard let view = view as? MarkdownSurfaceView else {
            return view.subviews.first
        }
        let last = view.accessibilityElements?.last as? NSObject
        guard kind == "table", let table = last as? TableAccessibilityElement else {
            return last
        }
        return table.accessibilityDataTableCellElement(forRow: 1, column: 1) as? NSObject
    }

    /// Returns the documents that have a view, from top to bottom.
    private func shownItems(of list: MarkdownScrollView) -> [Int?] {
        list.documentViews.sorted { $0.value.frame.minY < $1.value.frame.minY }
            .map { list.items[$0.key]?.id as? Int }
    }
}
