import SwiftUI
import Testing
import UIKit

@_spi(TextEngine) @testable import RorkMarkdown
@_spi(UIKit) @testable import RorkMarkdownScrollView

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

    @Test("The menu of a link opens nothing for the item that took the place of its own")
    func linkMenuKeepsItsItem() throws {
        let screen = try ListScreen(items: ["[Map](/first)"])
        let list = screen.list
        var opened: [AnyHashable] = []
        list.linkHandler = { _, _, item in opened.append(item) }
        let view = try #require(list.documentViews.values.first)
        let link = try #require(view.shownLink(at: CGPoint(x: 5, y: 10)))
        list.apply([screen.item(1, text: "[Map](/second)")])
        screen.window.layoutIfNeeded()
        #expect(list.documentViews.values.first === view)
        link.open()
        #expect(opened.isEmpty)
        view.shownLink(at: CGPoint(x: 5, y: 10))?.open()
        #expect(opened == [1])
        list.showsLinkPreviews = true
        #expect(view.showsLinkPreviews)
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
        var selectedIDs: [AnyHashable] = []
        list.editMenuProvider = { view, selection, itemIDs, suggestedActions in
            #expect(view === list)
            selections.append(selection)
            selectedIDs = itemIDs
            return UIMenu(children: [UIAction(title: "Quote") { _ in }] + suggestedActions)
        }
        #expect(try titles() == [["Quote", "Copy"], ["Quote", "Copy"]])
        let all = MarkdownSelection(
            text: "bold word two\n\nWeather\n\n•\tMilk",
            markdown: "**bold word** two\n\nWeather\n\n- Milk"
        )
        #expect(selections == [all, all])
        #expect(selectedIDs == [0, 1, 2])
        selections = []
        screen.select(from: try screen.position(4, in: 0), to: try screen.position(8, in: 0))
        #expect(try titles() == [["Quote", "Copy"], ["Quote", "Copy"]])
        let word = MarkdownSelection(text: "bold", markdown: "**bold**")
        #expect(selections == [word, word])
        #expect(selectedIDs == [0])
    }

    @Test("The app can read the selected text later, as it was when the menu opened, on any thread")
    func selectionKeepsItsText() async throws {
        let screen = try ListScreen(items: ["One **bold** word", "@Weather", "Let $x^2$ be."])
        let list = screen.list
        var selection: MarkdownSelection?
        list.editMenuProvider = {
            selection = $1
            return UIMenu(children: $3)
        }
        list.selectAll(nil)
        #expect(list.menuOfSelection([]) != nil)
        for document in screen.documents.values {
            document.text = "Other"
        }
        list.apply([])
        let kept = try #require(selection)
        let forms = await Task.detached { [kept.text, kept.markdown] }.value
        #expect(
            forms == [
                "One bold word\n\nWeather\n\nLet $x^2$ be.",
                "One **bold** word\n\nWeather\n\nLet $x^2$ be.",
            ]
        )
        selection = nil
        #expect(list.menuOfSelection([]) == nil)
        #expect(selection == nil)
    }

    @Test(
        "A selection without text, and no selection, open the menu of the system",
        arguments: [["---", "@"], ["", "@ "]]
    )
    func menuNeedsText(items: [String]) throws {
        let screen = try ListScreen(items: items)
        screen.list.editMenuProvider = { _, _, _, _ in
            Issue.record("The app got a selection without text")
            return nil
        }
        #expect(screen.list.menuOfSelection([]) == nil)
        screen.list.selectAll(nil)
        #expect(screen.list.menuOfSelection([]) == nil)
    }

    @Test(
        "A tap opens a link of a document only if the text still has it when the finger lifts",
        arguments: ["[Other](/second)\n\n[Map](/first)", "Map"]
    )
    func tapOpensTheLinkThatIsStillThere(newText: String) throws {
        let screen = try ListScreen(items: ["[Map](/first)"])
        let list = screen.list
        var opened: [URL] = []
        list.linkHandler = { _, url, _ in opened.append(url) }
        let view = try #require(list.documentViews.values.first)
        let finger = Finger()
        finger.place = view.convert(CGPoint(x: 5, y: 10), to: nil)
        finger.target = view
        #expect(list.hitTest(list.convert(finger.place, from: nil), with: nil) === view)
        #expect(list.hitTest(CGPoint(x: 200, y: 10), with: nil) === list)
        let tap = try #require(list.gestureRecognizers?.first { $0.delegate === view })
        #expect(view.gestureRecognizer(tap, shouldReceive: finger))
        screen.documents.values.first?.text = newText
        screen.window.layoutIfNeeded()
        view.didTap()
        #expect(opened == (newText == "Map" ? [] : [URL(string: "/first")]))
    }

    @Test("A tap close beside a link opens it, and a double tap there selects the word")
    func tapBesideALinkOpensIt() throws {
        let screen = try ListScreen(items: ["[Map](/first) and more", "[Map](/second)"])
        let list = screen.list
        let views = list.documentViews.values.sorted { $0.frame.minY < $1.frame.minY }
        let (first, second) = (try #require(views.first), try #require(views.last))
        let link = try #require(
            first.layout?.allFragments().first?.layout.links.first?.frames.first
        )
        let finger = Finger()
        func tap(
            _ distance: CGFloat,
            besideLinkOf view: MarkdownSurfaceView,
            on target: UIView
        ) throws -> [Bool] {
            let point = CGPoint(x: link.maxX + distance, y: link.midY)
            finger.place = view.convert(point, to: nil)
            finger.target = target
            return try views.map { view in
                let tap = try #require(list.gestureRecognizers?.first { $0.delegate === view })
                return view.gestureRecognizer(tap, shouldReceive: finger)
                    && view.gestureRecognizerShouldBegin(tap)
            }
        }
        #expect(try tap(-4, besideLinkOf: first, on: first) == [true, false])
        #expect(try tap(4, besideLinkOf: first, on: list) == [true, false])
        #expect(try tap(4, besideLinkOf: second, on: list) == [false, true])
        #expect(try tap(6, besideLinkOf: first, on: list) == [false, false])
        first.showTop(link.midY - 2)
        #expect(try tap(4, besideLinkOf: first, on: list) == [false, false])
        first.showTop(link.midY + 2)
        #expect(try tap(4, besideLinkOf: first, on: list) == [false, false])
        first.showTop(nil)

        #expect(try tap(4, besideLinkOf: first, on: list) == [true, false])
        let recognizer = try #require(list.gestureRecognizers?.first { $0.delegate === first })
        let gestures = try #require(list.textInteraction?.gesturesForFailureRequirements)
        for other in gestures.compactMap({ $0 as? UITapGestureRecognizer }) {
            let waits = first.gestureRecognizer(recognizer, shouldRequireFailureOf: other)
            #expect(waits == (other.numberOfTapsRequired > 1))
        }

        screen.select(from: try screen.position(0, in: 1), to: try screen.position(2, in: 1))
        #expect(try tap(4, besideLinkOf: first, on: list) == [false, false])
        #expect(try tap(-4, besideLinkOf: first, on: list) == [false, false])
        #expect(try tap(-4, besideLinkOf: first, on: first) == [true, false])
        let cover = UIView()
        list.addSubview(cover)
        #expect(try tap(-4, besideLinkOf: first, on: cover) == [false, false])
        #expect(first.gestureRecognizerShouldBegin(recognizer))
        finger.place = second.convert(CGPoint(x: 5, y: link.midY), to: nil)
        #expect(!first.gestureRecognizer(recognizer, shouldReceive: finger))
        #expect(first.gestureRecognizerShouldBegin(recognizer))
        list.isSelectable = false
        #expect(first.gestureRecognizers?.contains { $0.delegate === first } == true)
    }

    @Test("A right click selects the word below it, and nothing on a link or in the selection")
    func rightClickSelectsAWord() throws {
        let screen = try ListScreen(items: ["[Map](/map) and **more** text", "@View"])
        let list = screen.list
        func click(at offset: Int, _ button: UIEvent.ButtonMask = .secondary) throws -> String {
            let character = try screen.position(offset, in: 0)
            let caret = list.caretRect(for: character)
            _ = list.hitTest(
                CGPoint(x: caret.midX + 2, y: caret.midY),
                with: Click(button, keys: [])
            )
            return list.selectedTextRange.flatMap(list.text) ?? ""
        }
        #expect(try click(at: 9, .primary) == "")
        #expect(try click(at: 1) == "")
        #expect(try click(at: 9) == "more")
        #expect(try click(at: 1) == "more")
        #expect(try click(at: 5) == "and")
        let line = list.caretRect(for: try screen.position(17, in: 0))
        _ = list.hitTest(
            CGPoint(x: line.maxX + 60, y: line.midY),
            with: Click(.secondary, keys: [])
        )
        #expect(list.selectedTextRange.flatMap(list.text) == "and")
        list.selectAll(nil)
        let all = try #require(list.selectedTextRange)
        #expect(try click(at: 9) == list.text(in: all))
        list.selectedTextRange = nil
        let place = try #require(list.frame(ofItem: 1))
        _ = list.hitTest(
            CGPoint(x: place.midX, y: place.midY),
            with: Click(.secondary, keys: [])
        )
        #expect(list.selectedTextRange == nil)
    }

    @Test("A right click selects the word below it, or the closer one between two words")
    func rightClickSelectsTheWordUnderIt() throws {
        let screen = try ListScreen(items: [#"Use (\(x\)y) here now"#])
        let list = screen.list
        func select(
            _ distance: CGFloat,
            from offset: Int,
            besideSelection: Bool = false
        ) throws -> String? {
            if !besideSelection {
                list.selectedTextRange = nil
            }
            let caret = list.caretRect(for: try screen.position(offset, in: 0))
            _ = list.hitTest(
                CGPoint(x: caret.minX + distance, y: caret.midY),
                with: Click(.secondary, keys: [])
            )
            return list.selectedTextRange.flatMap(list.text)
        }
        #expect(try select(-1, from: 8)?.contains("x") == true)
        #expect(try select(1, from: 8, besideSelection: true) == "y")
        #expect(try select(1, from: 5)?.contains("x") == true)
        #expect(try select(1, from: 15) == "here")
        #expect(try select(-1, from: 16) == "now")
    }

    @Test("VoiceOver offers the entries of the app's menu for a text")
    func voiceOverOffersTheMenu() throws {
        let screen = try ListScreen(items: ["@Weather", "A walk."])
        var ids: [AnyHashable] = []
        screen.list.editMenuProvider = { _, _, itemIDs, suggestedActions in
            ids = itemIDs
            return UIMenu(children: [UIAction(title: "Quote") { _ in }] + suggestedActions)
        }
        let view = try #require(screen.list.documentViews.values.first)
        let element = try #require(view.accessibilityElements?.first as? NSObject)
        #expect(element.accessibilityCustomActions?.map(\.name) == ["Quote", "Copy"])
        #expect(ids == [1])
        screen.list.editMenuProvider = nil
        #expect(element.accessibilityCustomActions?.map(\.name) == ["Copy"])
    }
}
