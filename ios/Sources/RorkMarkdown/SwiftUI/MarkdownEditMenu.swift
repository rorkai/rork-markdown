public import SwiftUI
public import UIKit

/// The part of a Markdown view's text that an entry of the edit menu works on.
///
/// It is the text that the reader selected, or the paragraph that VoiceOver reads. The value keeps
/// the text that was on the screen when the view asked for the menu, also while the text of
/// the view goes on growing.
public struct MarkdownSelection: Equatable, Sendable {
    /// Where the text and the Markdown come from.
    private enum Source: Sendable {
        case text(String, markdown: String)
        case excerpt(DocumentExcerpt, text: String)

        /// The items of a scroll view, which can hold so much text that a menu opens late if it waits
        /// for it.
        case items(CopiedItems)
    }

    /// The text as the reader sees it, which Copy gives as plain text.
    ///
    /// Blocks have an empty line between them, and the cells of a table row a tab. List items keep
    /// their markers and numbers. A formula is its TeX, and an image its alternative text.
    public var text: String {
        switch source {
        case .text(let text, _), .excerpt(_, let text): text
        case .items(let items): items.plainText
        }
    }

    private let source: Source

    /// The selected part as Markdown.
    ///
    /// The Markdown gives the same text with the same formatting. A selection can start inside bold
    /// text or below the header row of a table, so the Markdown can differ from the source of the
    /// text. A selected word of bold text has its own asterisks, several cells are a table with
    /// the header row, and a link holds its address. A formula and an image come whole.
    ///
    /// A selection that stays inside one paragraph or table cell, or takes only a part of one
    /// heading, gives just the text with its inline formatting, so that it fits into a line. A part
    /// of one line of a code block is inline code. A single block inside a list or a quote comes
    /// without the list or the quote, unless the marker of the list item is selected too.
    ///
    /// The property writes the Markdown each time you read it. The time grows with the length of the
    /// selection and of the paragraphs that it cuts.
    public var markdown: String {
        switch source {
        case .text(_, let markdown): markdown
        case .excerpt(let excerpt, let text): excerpt.markdown() ?? text
        case .items(let items): items.markdown
        }
    }

    /// Creates a selection from its two forms, such as for a test of your menu.
    ///
    /// - Parameters:
    ///   - text: The text as the reader sees it.
    ///   - markdown: The same text as Markdown.
    public init(text: String, markdown: String) {
        source = .text(text, markdown: markdown)
    }

    /// Creates a selection from the text that Copy gives and the part of the document that it is.
    init(text: String, excerpt: DocumentExcerpt) {
        source = .excerpt(excerpt, text: text)
    }

    /// Creates a selection over items of a scroll view, whose text is written when the app reads it.
    init(_ items: CopiedItems) {
        source = .items(items)
    }

    /// Returns whether two selections have the same text and the same Markdown.
    ///
    /// The comparison goes by Unicode scalars. It writes the Markdown of both if their texts are the
    /// same.
    public static func == (first: MarkdownSelection, second: MarkdownSelection) -> Bool {
        first.text.unicodeScalars.elementsEqual(second.text.unicodeScalars)
            && first.markdown.unicodeScalars.elementsEqual(second.markdown.unicodeScalars)
    }
}

extension View {
    /// Sets the menu that the Markdown views inside this view show for selected text.
    ///
    /// The view calls the closure each time the system is about to show the menu, such as after a
    /// long press or when the reader lets go of a handle of the selection. Return a menu that holds
    /// your entries and the suggested actions in the order that you want. An iPhone shows the first
    /// few entries at once and the others after a tap on the arrow at the end of the menu.
    ///
    /// ```swift
    /// Markdown(message.text)
    ///     .markdownEditMenu { selection, suggestedActions in
    ///         let quote = UIAction(title: "Quote") { _ in
    ///             draft.quote(selection.markdown)
    ///         }
    ///         return UIMenu(children: [quote] + suggestedActions)
    ///     }
    /// ```
    ///
    /// The suggested actions hold the entries of the system, such as Copy, Look Up and Translate. They
    /// also hold commands that the view cannot carry out, such as Cut, which the system hides.
    ///
    /// VoiceOver cannot select text in the view, so it offers the entries as actions of the text that
    /// it reads. The view also calls the closure for them, although no menu opens. The selection is
    /// then the whole paragraph, heading or table cell, or the whole block of code or HTML.
    /// Paragraphs that follow each other in a list item or a quote come together. Copy is the only
    /// suggested action. VoiceOver gets the entries of the type `UIAction` that have a title and are
    /// neither hidden nor disabled, also those in a submenu.
    ///
    /// The system shows its own menu when the selection holds no text, such as a thematic break
    /// alone. If several of these modifiers apply to a Markdown view, the closest one sets the menu.
    /// The menu of a link is a different one, and this modifier does not change it.
    ///
    /// - Parameter menu: Returns the menu for the selected text, or `nil` for the menu of the system.
    ///   The first argument is the selection, and the second one holds the suggested actions.
    /// - Returns: A view whose Markdown views show the menu.
    public func markdownEditMenu(
        _ menu:
            @escaping @MainActor (
                _ selection: MarkdownSelection, _ suggestedActions: [UIMenuElement]
            ) -> UIMenu?
    ) -> some View {
        modifier(EditMenuModifier(menu: menu))
    }
}

/// The newest closure that builds the app's menu for selected text.
///
/// The environment holds this object and not the closure. SwiftUI cannot compare two closures, so
/// each update of the app's view would update every Markdown view that reads the closure.
@MainActor
package final class MarkdownEditMenu {
    package typealias Provider = @MainActor (MarkdownSelection, [UIMenuElement]) -> UIMenu?

    package fileprivate(set) var provider: Provider

    package init(_ provider: @escaping Provider) {
        self.provider = provider
    }
}

private struct EditMenuModifier: ViewModifier {
    @State private var editMenu: MarkdownEditMenu
    private let menu: MarkdownEditMenu.Provider

    init(menu: @escaping MarkdownEditMenu.Provider) {
        self.menu = menu
        _editMenu = State(initialValue: MarkdownEditMenu(menu))
    }

    func body(content: Content) -> some View {
        editMenu.provider = menu
        return content.environment(\.markdownEditMenu, editMenu)
    }
}

extension EnvironmentValues {
    @Entry var markdownEditMenu: MarkdownEditMenu?
}
