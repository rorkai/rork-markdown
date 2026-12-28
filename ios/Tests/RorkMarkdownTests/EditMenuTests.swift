@testable import RorkMarkdown
import SwiftUI
import Testing
import UIKit

/// Shows a view in a window and returns the view of Markdown text in it.
@MainActor
private func surface(of host: UIHostingController<AnyView>) throws -> MarkdownSurfaceView {
    host.view.window?.layoutIfNeeded()
    return try #require(markdownSurface(in: host.view))
}

@MainActor
private func select(_ text: String? = nil, in surface: MarkdownSurfaceView) throws -> UITextRange {
    let all = try #require(
        surface.textRange(from: surface.beginningOfDocument, to: surface.endOfDocument)
    )
    let shown = try #require(surface.text(in: all)) as NSString
    let range = text.map { shown.range(of: $0) } ?? NSRange(0..<shown.length)
    let start = try #require(surface.position(from: all.start, offset: range.location))
    let end = try #require(surface.position(from: start, offset: range.length))
    let selected = try #require(surface.textRange(from: start, to: end))
    surface.selectedTextRange = selected
    return selected
}

@MainActor
@Test("The menu of selected text comes from the app's newest closure")
func editMenuComesFromTheNewestClosure() throws {
    let window = try makeWindow()
    let markdown = Markdown("One **bold word** two\n\n***")
    let host = UIHostingController(rootView: AnyView(markdown))
    window.rootViewController = host
    window.isHidden = false
    let copy = UIAction(title: "Copy") { _ in }

    let plain = try surface(of: host)
    let word = try select("word", in: plain)
    #expect(plain.editMenu(for: word, suggestedActions: [copy]) == nil)

    var selections: [MarkdownSelection] = []
    func show(_ title: String) throws -> MarkdownSurfaceView {
        host.rootView = AnyView(
            markdown.markdownEditMenu { selection, suggestedActions in
                selections.append(selection)
                return UIMenu(children: [UIAction(title: title) { _ in }] + suggestedActions)
            }
        )
        return try surface(of: host)
    }
    let first = try show("Quote")
    var range = try select("word", in: first)
    var menu = first.editMenu(for: range, suggestedActions: [copy])
    #expect(menu?.children.map(\.title) == ["Quote", "Copy"])
    #expect(selections == [MarkdownSelection(text: "word", markdown: "**word**")])

    let second = try show("Reply")
    #expect(second === first)
    menu = second.editMenu(for: range, suggestedActions: [copy])
    #expect(menu?.children.map(\.title) == ["Reply", "Copy"])

    selections = []
    range = try select("\u{200B}", in: second)
    #expect(second.editMenu(for: range, suggestedActions: [copy]) == nil)
    #expect(selections.isEmpty)
}
