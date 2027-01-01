import SwiftUI
import Testing
import UIKit

@_spi(TextEngine) @testable import RorkMarkdown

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
            let top = min(frames[0].minY, list.bounds.minY) - 600
            let bottom = max(frames[frames.count - 1].maxY, list.bounds.maxY) + 600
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
        for item in [2, 3] {
            screen.documents[item]?.append("\n\n" + ListScreen.text(item, paragraphs: 60))
            await screen.settle()
        }
        screen.scroll(to: list.contentSize.height - 600)
        await screen.settle()
        try #require(list.contentOffset.y > 3_000)
        #expect(holder.superview === list && !holder.isHidden)
        #expect(viewOfItem() === holder)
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
        await screen.settle()
        #expect(calls.isEmpty)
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
            list.apply([screen.item(1, isComplete: true), item])
            screen.window.layoutIfNeeded()
            let view = try #require(elements(of: list).last)
            element = self.element(in: view, kind: "text")
            return view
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
