public import SwiftUI

/// The look of the quotes of a document.
///
/// A block quote style receives the default look as `configuration.content` and returns it with the
/// changes it wants. A property that no style sets keeps the default, which grows with the text
/// size. A length that a style sets stays as it is at every text size, unless the style scales it.
///
/// ```swift
/// struct ChatQuoteStyle: MarkdownBlockQuoteStyle {
///     func makeBody(configuration: Configuration) -> MarkdownBlockQuote {
///         configuration.content
///             .font(.callout)
///             .leadingBorder(.accentColor, width: 2)
///             .indentationWidth(12)
///     }
/// }
/// ```
public struct MarkdownBlockQuote: Hashable, Sendable {
    struct Border: Hashable, Sendable {
        var color: Color
        var width: CGFloat
    }

    var font: Font?
    var foregroundColor: Color?
    var lineHeight: AttributedString.LineHeight?
    var indentationWidth: CGFloat?
    var leadingBorder: Border?
    var paragraphSpacing: CGFloat?

    /// Returns the quote with a font for its text.
    ///
    /// Headings and code in the quote keep their own fonts.
    public func font(_ font: Font) -> MarkdownBlockQuote {
        var quote = self
        quote.font = font
        return quote
    }

    /// Returns the quote with a color for its text and its headings.
    ///
    /// The color follows the appearance and the contrast setting of the view without a new layout,
    /// as any SwiftUI color does.
    public func foregroundStyle(_ color: Color) -> MarkdownBlockQuote {
        var quote = self
        quote.foregroundColor = color
        return quote
    }

    /// Returns the quote with a distance between the baselines of its lines.
    ///
    /// A line is never shorter than the natural height of its fonts, as
    /// `lineHeight(_:)` describes for the document's text.
    public func lineHeight(_ lineHeight: AttributedString.LineHeight) -> MarkdownBlockQuote {
        var quote = self
        quote.lineHeight = lineHeight
        return quote
    }

    /// Returns the quote with a distance from its leading edge to its text.
    ///
    /// The line of the ``leadingBorder(_:width:)`` lies inside the distance, which is never less
    /// than the width of the line. Each quote in another quote moves its text by the distance once
    /// more, up to three fifths of the width of the view.
    ///
    /// - Parameter width: The distance in points.
    /// - Returns: A copy of the quote with the indent.
    public func indentationWidth(_ width: CGFloat) -> MarkdownBlockQuote {
        var quote = self
        quote.indentationWidth = width
        return quote
    }

    /// Returns the quote with a line of a color along its leading edge.
    ///
    /// The line stands to the left of the text, and to the right of text that runs right to left.
    ///
    /// - Parameters:
    ///   - color: The color of the line.
    ///   - width: The width of the line in points, where 0 draws none.
    /// - Returns: A copy of the quote with the line.
    public func leadingBorder(_ color: Color, width: CGFloat) -> MarkdownBlockQuote {
        var quote = self
        quote.leadingBorder = Border(color: color, width: width)
        return quote
    }

    /// Returns the quote with a space between the paragraphs and the other blocks inside it.
    ///
    /// Only code blocks and tables keep the space around them that `markdownBlockSpacing(_:)` and
    /// their own styles set.
    ///
    /// - Parameter spacing: The space in points.
    /// - Returns: A copy of the quote with the space.
    public func paragraphSpacing(_ spacing: CGFloat) -> MarkdownBlockQuote {
        var quote = self
        quote.paragraphSpacing = spacing
        return quote
    }

    /// Returns the quote with numbers, a font and a line height that a layout can use.
    func limited() -> MarkdownBlockQuote {
        var quote = self
        quote.font = font.equalToItself
        quote.lineHeight = lineHeight.equalToItself
        quote.indentationWidth = indentationWidth.map { .styleLength($0) }
        quote.leadingBorder = leadingBorder.map {
            Border(color: $0.color, width: .styleLength($0.width))
        }
        quote.paragraphSpacing = paragraphSpacing.map { .styleLength($0) }
        return quote
    }
}
