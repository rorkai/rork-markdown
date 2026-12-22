public import SwiftUI

/// A kind of text inside the blocks of a Markdown view that text attributes apply to.
public struct MarkdownInlineElement: Hashable, Sendable {
    private enum Kind: Hashable, Sendable {
        case text
        case codeSpan
        case link
        case math
    }

    private let kind: Kind

    /// The text of every block, which code spans and links inside it build on.
    ///
    /// A font for this element takes the place of the environment's font. Background colors and
    /// underlines have no effect on it.
    public static let text = MarkdownInlineElement(kind: .text)

    /// Code that the source wraps in backticks.
    ///
    /// By default it shows in the system's monospaced font at the callout size on the system's
    /// secondary fill color.
    public static let codeSpan = MarkdownInlineElement(kind: .codeSpan)

    /// The text of a link.
    ///
    /// By default it shows in the system's link color without an underline.
    public static let link = MarkdownInlineElement(kind: .link)

    /// A formula in a line of text.
    ///
    /// By default it takes the color of the text around it. Only the foreground color has an
    /// effect on it, also in a quote or a link.
    @_spi(Math) public static let math = MarkdownInlineElement(kind: .math)
}

extension View {
    /// Sets text attributes for one kind of inline text in the Markdown views inside this view.
    ///
    /// A Markdown view reads the font, the foreground color, the background color and the
    /// underline style of the SwiftUI attribute scope, and ignores other attributes. Attributes
    /// that a call closer to the view sets replace the ones that a call further out sets, and
    /// the others stay.
    ///
    /// ```swift
    /// Markdown(reply)
    ///     .markdownTextAttributes(
    ///         AttributeContainer().foregroundColor(.orange).underlineStyle(.single),
    ///         for: .link
    ///     )
    /// ```
    ///
    /// - Parameters:
    ///   - attributes: The attributes to set.
    ///   - element: The kind of text that the attributes apply to.
    /// - Returns: A view whose Markdown views draw that kind of text with the attributes.
    public func markdownTextAttributes(
        _ attributes: AttributeContainer,
        for element: MarkdownInlineElement
    ) -> some View {
        transformEnvironment(\.markdownTextAttributes) { values in
            values[element, default: AttributeContainer()].merge(attributes)
        }
    }

    /// Sets the space between the blocks of the Markdown views inside this view.
    ///
    /// - Parameter spacing: The distance in points between two blocks, such as a paragraph and
    ///   the list after it, or `nil` for the default. The default is 8 points at the default text
    ///   size, and it grows with Dynamic Type.
    /// - Returns: A view whose Markdown views put that space between their blocks.
    public func markdownBlockSpacing(_ spacing: CGFloat?) -> some View {
        environment(\.markdownBlockSpacing, spacing)
    }
}

extension EnvironmentValues {
    @Entry var markdownTextAttributes: [MarkdownInlineElement: AttributeContainer] = [:]
    @Entry var markdownBlockSpacing: CGFloat? = nil
}
