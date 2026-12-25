public import SwiftUI

/// How a Markdown view shows the content that it gains while a reply streams.
public struct MarkdownContentTransition: Equatable, Sendable {
    let fadesNewContent: Bool

    /// New content appears at once.
    public static let identity = MarkdownContentTransition(fadesNewContent: false)

    /// New content fades in.
    ///
    /// A word takes a quarter of a second to fade in. The words of one update start shortly after
    /// one another, in the order of the text. However much text the update adds, its last word
    /// starts within a quarter of a second, so the fade never trails far behind a fast reply.
    ///
    /// A code block, a table, a formula or an image that an update adds fades in as a whole. A row
    /// that joins a table fades in as one piece with its background and its line, while the rows
    /// above it stay as they are. What an update adds to a formula that shows already appears at
    /// once. So does text that joins a paragraph, a list item or a quote of more than 16,384 UTF-16
    /// code units. Code counts in groups of up to 32 lines.
    public static let opacity = MarkdownContentTransition(fadesNewContent: true)
}

extension View {
    /// Sets how the Markdown views inside this view show the content that they gain while a reply
    /// streams.
    ///
    /// New content appears at once by default. With `.opacity`, it fades in.
    ///
    /// ```swift
    /// Markdown(message.text, isComplete: !message.isWriting)
    ///     .markdownContentTransition(.opacity)
    /// ```
    ///
    /// Only content that a view gains after it first shows a reply fades in. A reply that is
    /// complete when the view first shows it appears at once, and so does the text that is there
    /// when the reader scrolls back to a row in the middle of a reply. Text that shows already never
    /// fades again, for example when the view rotates, when its text size or its colors change, or
    /// when later text turns a word into a link or a heading.
    ///
    /// The reader can select and copy a word, open a link and hear the text with VoiceOver as soon
    /// as the text holds them, also while they still fade in. The fade moves nothing, so it stays
    /// when Reduce Motion is on.
    ///
    /// SwiftUI's own `contentTransition(_:)` has no effect on Markdown views, so use this modifier
    /// instead.
    ///
    /// - Parameter transition: `.opacity` to fade new content in, or `.identity`.
    /// - Returns: A view whose Markdown views show new content with the transition.
    public func markdownContentTransition(_ transition: MarkdownContentTransition) -> some View {
        environment(\.markdownContentTransition, transition)
    }
}

extension EnvironmentValues {
    @Entry var markdownContentTransition = MarkdownContentTransition.identity
}
