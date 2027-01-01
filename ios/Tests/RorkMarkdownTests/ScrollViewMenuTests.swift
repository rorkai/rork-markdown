import SwiftUI
import Testing
import UIKit

@_spi(TextEngine) @testable import RorkMarkdown

@MainActor
@Suite("Links, tasks and the menu in a scroll view of its own")
struct ScrollViewMenuTests {
    @Test("A link and a task reach the app with the id of their item, also in a view used again")
    func actionsGetTheItem() async throws {
        let screen = try ListScreen([])
        let list = screen.list
        list.apply(
            (1...20).map { item in
                let text = "[Map](https://example.com/\(item))\n\n- [ ] Milk\n\n"
                return screen.item(item, text: text + ListScreen.text(item), isComplete: true)
            }
        )
        await screen.settle()
        var opened: [String] = []
        list.linkHandler = { view, url, item in
            #expect(view === list)
            opened.append("\(url) of \(item)")
        }
        list.taskHandler = { _, task, item in
            if let document = (item.base as? Int).flatMap({ screen.documents[$0] }) {
                task.toggle(in: &document.text)
            }
        }
        for item in [1, 15] {
            screen.scroll(to: try #require(list.frame(ofItem: item)).minY)
            let document = try #require(screen.documents[item])
            let view = try #require(list.documentViews.values.first { $0.document === document })
            view.onOpenLink?("https://example.com/\(item)")
            #expect(opened.last == "https://example.com/\(item) of \(item)")
            let start = document.text.utf8.count - ListScreen.text(item).utf8.count - 10
            let task = try #require(view.taskResponder?.task(markedAt: start, isChecked: false))
            #expect(view.taskResponder?.perform(task) == true)
            #expect(document.text.contains("- [x] Milk"))
        }
        let view = try #require(list.documentViews.values.first)
        list.taskHandler = nil
        #expect(view.taskResponder == nil)
        list.apply([])
        screen.window.layoutIfNeeded()
        #expect(view.onOpenLink == nil)
    }

    @Test("The app's menu gets the selected text of all items, after a gesture and after a drag")
    func menuGetsTheSelection() throws {
        let screen = try ListScreen(items: [
            "One **bold word** two", "@Weather", "- Milk\n- Bread",
        ])
        let list = screen.list
        let copy = UIAction(title: "Copy") { _ in }
        func titles() throws -> [[String]?] {
            let range = try #require(list.selectedTextRange)
            let configuration = UIEditMenuConfiguration(identifier: nil, sourcePoint: .zero)
            return [
                list.editMenu(for: range, suggestedActions: [copy]),
                list.editMenuInteraction(
                    list.editMenu,
                    menuFor: configuration,
                    suggestedActions: [copy]
                ),
            ].map { $0?.children.map(\.title) }
        }
        screen.select(from: try screen.position(4, in: 0), to: try screen.position(6, in: 2))
        #expect(try titles() == [nil, nil])
        var selections: [MarkdownSelection] = []
        list.editMenuProvider = { view, selection, suggestedActions in
            #expect(view === list)
            selections.append(selection)
            return UIMenu(children: [UIAction(title: "Quote") { _ in }] + suggestedActions)
        }
        #expect(try titles() == [["Quote", "Copy"], ["Quote", "Copy"]])
        let all = MarkdownSelection(
            text: "bold word two\n\nWeather\n\n•\tMilk",
            markdown: "**bold word** two\n\nWeather\n\n- Milk"
        )
        #expect(selections == [all, all])
        selections = []
        screen.select(from: try screen.position(4, in: 0), to: try screen.position(8, in: 0))
        #expect(try titles() == [["Quote", "Copy"], ["Quote", "Copy"]])
        let word = MarkdownSelection(text: "bold", markdown: "**bold**")
        #expect(selections == [word, word])
    }

    @Test("VoiceOver offers the entries of the app's menu for a text")
    func voiceOverOffersTheMenu() throws {
        let screen = try ListScreen(items: ["A walk."])
        screen.list.editMenuProvider = { _, _, suggestedActions in
            UIMenu(children: [UIAction(title: "Quote") { _ in }] + suggestedActions)
        }
        let view = try #require(screen.list.documentViews.values.first)
        let element = try #require(view.accessibilityElements?.first as? NSObject)
        #expect(element.accessibilityCustomActions?.map(\.name) == ["Quote", "Copy"])
    }
}
