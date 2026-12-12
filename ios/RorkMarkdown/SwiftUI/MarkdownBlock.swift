public import SwiftUI

/// The look of one kind of block, such as a heading or a code block.
///
/// A block style receives the default look of its blocks as `configuration.content` and returns
/// it with the changes it wants. A property that no style sets keeps the default, and the default
/// colour and line height are those of the reply's text.
///
/// ```swift
/// struct ChatHeadingStyle: MarkdownHeadingStyle {
///     func makeBody(configuration: Configuration) -> MarkdownBlock {
///         configuration.content
///             .font(configuration.level == 1 ? .title2.bold() : .headline)
///             .padding(.top, 6)
///     }
/// }
/// ```
public struct MarkdownBlock: Hashable, Sendable {
    var font: Font?
    var foregroundColor: Color?
    var lineHeight: AttributedString.LineHeight?
    var topPadding: CGFloat = 0
    var bottomPadding: CGFloat = 0

    /// Returns the block with a font for its text.
    ///
    /// Inline code in the block keeps the font of code spans.
    public func font(_ font: Font) -> MarkdownBlock {
        var block = self
        block.font = font
        return block
    }

    /// Returns the block with a colour for its text.
    ///
    /// The colour follows the appearance and the contrast setting of the view without a new
    /// layout, as any SwiftUI colour does.
    public func foregroundStyle(_ color: Color) -> MarkdownBlock {
        var block = self
        block.foregroundColor = color
        return block
    }

    /// Returns the block with a distance between the baselines of its lines.
    ///
    /// A line is never shorter than the natural height of its fonts, as
    /// `lineHeight(_:)` describes for the reply's text.
    public func lineHeight(_ lineHeight: AttributedString.LineHeight) -> MarkdownBlock {
        var block = self
        block.lineHeight = lineHeight
        return block
    }

    /// Returns the block with more space above or below its text.
    ///
    /// The space adds to the spacing between blocks and to any padding the block already has. A
    /// block at the top or the bottom of the reply keeps its padding there too. Only headings and
    /// code blocks at the top level of the reply get padding, not those inside a list or a quote.
    ///
    /// - Parameters:
    ///   - edges: The edges that get the space.
    ///   - length: The space in points.
    /// - Returns: A copy of the block with the added space.
    public func padding(_ edges: VerticalEdge.Set, _ length: CGFloat) -> MarkdownBlock {
        var block = self
        if edges.contains(.top) {
            block.topPadding += length
        }
        if edges.contains(.bottom) {
            block.bottomPadding += length
        }
        return block
    }
}
