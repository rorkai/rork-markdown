import RorkMarkdown
import Testing
import UIKit

/// Returns the elements of a view in the order that VoiceOver reads them, with those in tables.
@MainActor
private func elements(of surface: MarkdownSurfaceView) -> [UIAccessibilityElement] {
    (surface.accessibilityElements ?? []).flatMap { element -> [UIAccessibilityElement] in
        guard let table = element as? TableAccessibilityElement else {
            return [element as? UIAccessibilityElement].compactMap(\.self)
        }
        return (0..<table.accessibilityElementCount())
            .compactMap { table.accessibilityElement(at: $0) as? UIAccessibilityElement }
    }
}

@MainActor
private func actionNames(of surface: MarkdownSurfaceView) -> [[String]] {
    elements(of: surface).map { ($0.accessibilityCustomActions ?? []).map(\.name) }
}

@MainActor
@Test("Each text that VoiceOver reads offers the app's menu for its whole paragraph")
func actionsGetTheWholeParagraph() async throws {
    let code = (1...200).map { "let a\($0) = \($0)" }.joined(separator: "\n")
    let hosted = try await HostedSurface(
        text: """
            ## `  A` **plan**

            Solve $x$ by [hand](https://example.com).

            - one $y$ here
              - two
            - [x] three
            - ```
              make
              ```

            > quoted

            | Day | Rain |
            | --- | --- |
            | *Monday* | [4 mm](https://example.com/4) |

            ```swift
            \(code)
            ```

            ***
            """,
        mathDelimiters: .all
    )
    hosted.surface.allowsTextSelection = true
    var quoted: [String] = []
    hosted.surface.editMenu = MarkdownEditMenu { selection, _ in
        UIMenu(children: [UIAction(title: "Quote") { _ in quoted.append(selection.markdown) }])
    }
    let texts = elements(of: hosted.surface).map { element in
        quoted = []
        let actions = element.accessibilityCustomActions ?? []
        for action in actions {
            #expect(action.category == UIAccessibilityCustomAction.editCategory)
            #expect(action.actionHandler?(action) == true)
        }
        return "\(element.accessibilityLabel ?? "") = \(quoted.joined())"
    }
    let sentence = "Solve $x$ by [hand](https://example.com)."
    #expect(
        texts.prefix(19) == [
            "A plan = ## `  A` **plan**",
            "Solve = \(sentence)", "x = \(sentence)", "by hand. = \(sentence)", "hand = ",
            "\u{2022}\tone = - one $y$ here", "y = - one $y$ here", "here = - one $y$ here",
            "\u{25E6}\ttwo = - two", "three = - [x] three",
            "\(copyLabel) = ", "make = ```\nmake\n```",
            "quoted = quoted",
            "Day = Day", "Rain = Rain", "Monday = *Monday*",
            "4 mm = [4 mm](https://example.com/4)",
            "Swift = ", "\(copyLabel) = ",
        ]
    )
    let pieces = texts.dropFirst(19)
    #expect(pieces.count > 1)
    #expect(pieces.allSatisfy { $0.hasSuffix(" = ```swift\n\(code)\n```") })
}

@MainActor
@Test("An element that VoiceOver holds offers the menu for the text that has arrived since")
func actionsGetTheLatestText() async throws {
    let hosted = try await HostedSurface(text: "One **tw", isComplete: false)
    hosted.surface.allowsTextSelection = true
    var texts: [MarkdownSelection] = []
    hosted.surface.editMenu = MarkdownEditMenu { selection, _ in
        texts.append(selection)
        return nil
    }
    let element = try #require(elements(of: hosted.surface).first)
    #expect(element.accessibilityCustomActions?.count == 1)
    hosted.document.update(text: "One **two** three", isComplete: true)
    await hosted.document.layout.waitForLayout()
    #expect(element.accessibilityCustomActions?.count == 1)
    #expect(
        texts == [
            MarkdownSelection(text: "One tw", markdown: "One **tw**"),
            MarkdownSelection(text: "One two three", markdown: "One **two** three"),
        ]
    )
    hosted.surface.layout = nil
    #expect(element.accessibilityCustomActions == nil)
}

@MainActor
@Test(
    "The text that VoiceOver reads offers Copy unless the app turns selection off or leaves it out"
)
func actionsFollowTheAppsMenu() async throws {
    let hosted = try await HostedSurface(text: "One")
    let surface = hosted.surface
    #expect(actionNames(of: surface) == [[]])
    surface.allowsTextSelection = true
    #expect(actionNames(of: surface) == [[copyLabel]])
    #expect(elements(of: surface)[0].accessibilityCustomActions?.first?.image != nil)

    let quote = UIAction(title: "Quote") { _ in }
    let hidden = UIAction(title: "Hidden", attributes: .hidden) { _ in }
    let disabled = UIAction(title: "Disabled", attributes: .disabled) { _ in }
    let command = UICommand(title: "Command", action: #selector(UIResponder.copy(_:)))
    surface.editMenu = MarkdownEditMenu { _, suggestedActions in
        UIMenu(
            children: [
                UIMenu(options: .displayInline, children: [quote, hidden]), disabled, command,
            ] + suggestedActions
        )
    }
    #expect(actionNames(of: surface) == [["Quote", copyLabel]])
    surface.editMenu = MarkdownEditMenu { _, _ in UIMenu(children: [quote]) }
    #expect(actionNames(of: surface) == [["Quote"]])
    surface.editMenu = MarkdownEditMenu { _, _ in nil }
    #expect(actionNames(of: surface) == [[copyLabel]])
}
