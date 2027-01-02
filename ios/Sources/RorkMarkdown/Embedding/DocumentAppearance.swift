import SwiftUI

/// What a document takes from the view that shows it, apart from its width.
///
/// A document has none of it until a view gives it one, and it keeps the last one when that view
/// goes away. It then has its layout ready for the next view with the same appearance.
@MainActor
package struct DocumentAppearance {
    /// The fonts, colors and spacing, which documents with equal themes share.
    package let style: SharedLayoutStyle

    /// The highlighter that colors code blocks, or `nil` for code in one color.
    var codeHighlighter: CodeHighlighter?

    /// The renderers of the app that draw code blocks, the first one to try first.
    var codeBlockRenderers: [CodeBlockRenderer] = []

    /// The renderer that draws images, or `nil` to show their alternative text.
    var imageRenderer: ImageRenderer?

    /// Creates an appearance from a theme.
    ///
    /// - Parameters:
    ///   - theme: The fonts, colors and spacing.
    ///   - codeHighlighter: The highlighter that colors code blocks.
    ///   - codeBlockRenderers: The renderers of the app that draw code blocks.
    ///   - imageRenderer: The renderer that draws images.
    package init(
        theme: MarkdownTheme,
        codeHighlighter: CodeHighlighter? = nil,
        codeBlockRenderers: [CodeBlockRenderer] = [],
        imageRenderer: ImageRenderer? = nil
    ) {
        self.init(
            style: SharedLayoutStyle.of(theme),
            codeHighlighter: codeHighlighter,
            codeBlockRenderers: codeBlockRenderers,
            imageRenderer: imageRenderer
        )
    }

    init(
        style: SharedLayoutStyle,
        codeHighlighter: CodeHighlighter?,
        codeBlockRenderers: [CodeBlockRenderer],
        imageRenderer: ImageRenderer?
    ) {
        self.style = style
        self.codeHighlighter = codeHighlighter
        self.codeBlockRenderers = codeBlockRenderers
        self.imageRenderer = imageRenderer
    }

    /// The fonts, colors and spacing.
    package var theme: MarkdownTheme {
        style.theme
    }

    /// Returns whether a document looks the same with the other appearance.
    package func isSame(as other: Self) -> Bool {
        style === other.style && codeHighlighter == other.codeHighlighter
            && ImageRenderer.isSame(imageRenderer, other.imageRenderer)
            && codeBlockRenderers.elementsEqual(other.codeBlockRenderers) { $0.isSame(as: $1) }
    }
}
