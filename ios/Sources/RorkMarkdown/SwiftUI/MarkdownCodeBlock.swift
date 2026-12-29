public import SwiftUI

/// The look of code blocks, with the row at their top that names the language of the code and
/// holds a button that copies it.
///
/// A code block style receives the default look as `configuration.content` and returns it with the
/// changes it wants. A property that the style does not set keeps the default.
///
/// ```swift
/// struct CompactCodeBlockStyle: MarkdownCodeBlockStyle {
///     func makeBody(configuration: Configuration) -> MarkdownCodeBlock {
///         configuration.content
///             .font(.footnote.monospaced())
///             .contentMargins(12)
///             .headerFont(.caption.weight(.medium))
///             .headerForegroundStyle(.secondary)
///     }
/// }
/// ```
public struct MarkdownCodeBlock: Hashable, Sendable {
    struct Border: Hashable, Sendable {
        var color: Color
        var width: CGFloat
    }

    /// The look of the code and of the box around it.
    var block = MarkdownBlock()
    var headerFont: Font?
    var headerForegroundColor: Color?
    var headerBorder: Border?
    var headerVisibility: Visibility = .automatic

    /// Returns the code block with a font for its code.
    public func font(_ font: Font) -> MarkdownCodeBlock {
        var code = self
        code.block = block.font(font)
        return code
    }

    /// Returns the code block with a color for its code.
    ///
    /// Code that a highlighter colors keeps the highlighter's colors. The color follows the
    /// appearance and the contrast setting of the view without a new layout, as any SwiftUI color
    /// does.
    public func foregroundStyle(_ color: Color) -> MarkdownCodeBlock {
        var code = self
        code.block = block.foregroundStyle(color)
        return code
    }

    /// Returns the code block with a distance between the baselines of its lines.
    ///
    /// A line is never shorter than the natural height of its fonts, as
    /// `lineHeight(_:)` describes for the document's text.
    public func lineHeight(_ lineHeight: AttributedString.LineHeight) -> MarkdownCodeBlock {
        var code = self
        code.block = block.lineHeight(lineHeight)
        return code
    }

    /// Returns the code block with more space between its edges and its code.
    ///
    /// The space adds to any padding that the code block already has. Space at the top lies below
    /// the row with the language. The row takes the space at the leading and trailing edges too.
    ///
    /// - Parameters:
    ///   - edges: The edges that get the space.
    ///   - length: The space in points.
    /// - Returns: A copy of the code block with the added space.
    public func padding(_ edges: Edge.Set, _ length: CGFloat) -> MarkdownCodeBlock {
        var code = self
        code.block = block.padding(edges, length)
        return code
    }

    /// Returns the code block with the same space added between each of its edges and its code.
    ///
    /// - Parameter length: The space in points.
    /// - Returns: A copy of the code block with the added space.
    public func padding(_ length: CGFloat) -> MarkdownCodeBlock {
        padding(.all, length)
    }

    /// Returns the code block with a space of its own between its edges and its code, in place of
    /// the space that it has there.
    ///
    /// The space replaces padding from earlier modifiers too, and padding from later modifiers adds
    /// to it. Edges that are not in `edges` keep their space. Space at the top lies below the row
    /// with the language.
    ///
    /// - Parameters:
    ///   - edges: The edges that get the space.
    ///   - length: The space in points.
    /// - Returns: A copy of the code block with the space.
    public func contentMargins(_ edges: Edge.Set, _ length: CGFloat) -> MarkdownCodeBlock {
        var code = self
        code.block = block.contentMargins(edges, length)
        return code
    }

    /// Returns the code block with the same space of its own between each of its edges and its
    /// code, in place of the space that it has there.
    ///
    /// - Parameter length: The space in points.
    /// - Returns: A copy of the code block with the space.
    public func contentMargins(_ length: CGFloat) -> MarkdownCodeBlock {
        contentMargins(.all, length)
    }

    /// Returns the code block with a color behind its code and its padding, in a box with square
    /// corners.
    ///
    /// The color follows the appearance and the contrast setting of the view without a new layout.
    ///
    /// - Parameter color: The color of the box.
    /// - Returns: A copy of the code block with the background.
    public func background(_ color: Color) -> MarkdownCodeBlock {
        var code = self
        code.block = block.background(color)
        return code
    }

    /// Returns the code block with a color in the shape of a rounded rectangle behind its code and
    /// its padding.
    ///
    /// The box takes the corner radius of `shape`. Its corners are continuous, whatever the style
    /// of `shape`. The color follows the appearance and the contrast setting of the view without a
    /// new layout.
    ///
    /// - Parameters:
    ///   - color: The color of the box.
    ///   - shape: The shape of the box, whose corner width in points rounds its corners.
    /// - Returns: A copy of the code block with the background.
    public func background(_ color: Color, in shape: RoundedRectangle) -> MarkdownCodeBlock {
        var code = self
        code.block = block.background(color, in: shape)
        return code
    }

    /// Returns the code block with a line of a color along the edge of its background.
    ///
    /// The line follows the corners of the background and draws over code that scrolls under it.
    /// Its color follows the appearance and the contrast setting of the view without a new layout.
    ///
    /// - Parameters:
    ///   - color: The color of the line.
    ///   - width: The width of the line in points, inside the edge of the background.
    /// - Returns: A copy of the code block with the border.
    public func border(_ color: Color, width: CGFloat = 1) -> MarkdownCodeBlock {
        var code = self
        code.block = block.border(color, width: width)
        return code
    }

    /// Returns the code block with a space of its own below it, in place of the spacing that
    /// `markdownBlockSpacing(_:)` sets.
    ///
    /// - Parameter spacing: The distance in points between the code block and the next block.
    /// - Returns: A copy of the code block with the space below it.
    public func blockSpacing(_ spacing: CGFloat) -> MarkdownCodeBlock {
        var code = self
        code.block = block.blockSpacing(spacing)
        return code
    }

    /// Returns the code block with a font for the name of the language.
    ///
    /// The symbol of the copy button and the height of the row follow the size of the font.
    public func headerFont(_ font: Font) -> MarkdownCodeBlock {
        var code = self
        code.headerFont = font
        return code
    }

    /// Returns the code block with a color for the name of the language and the copy button.
    ///
    /// The color follows the appearance and the contrast setting of the view without a new layout.
    public func headerForegroundStyle(_ color: Color) -> MarkdownCodeBlock {
        var code = self
        code.headerForegroundColor = color
        return code
    }

    /// Returns the code block with a line of its own between the row with the language and the
    /// code.
    ///
    /// A code block whose style sets no line has one in the color of the system's separators. That
    /// line is one pixel high, while `width` counts points. The line shows once the block has code,
    /// and goes away with a hidden row.
    ///
    /// The line goes from one side of the block to the other, and code that scrolls sideways moves
    /// below it. Its color follows the appearance and the contrast setting of the view without a
    /// new layout.
    ///
    /// - Parameters:
    ///   - color: The color of the line.
    ///   - width: The height of the line in points, inside the bottom edge of the row, where 0
    ///     draws none.
    /// - Returns: A copy of the code block with the line.
    public func headerBorder(_ color: Color, width: CGFloat = 1) -> MarkdownCodeBlock {
        var code = self
        code.headerBorder = Border(color: color, width: width)
        return code
    }

    /// Returns the code block with or without the row that names the language and holds the copy
    /// button.
    ///
    /// The row shows unless a style hides it. It lies above the top padding, and its height adds to
    /// the space above the code.
    ///
    /// ```swift
    /// configuration.content
    ///     .headerVisibility(.hidden)
    /// ```
    ///
    /// - Parameter visibility: Whether the row shows. `.automatic` and `.visible` show it.
    /// - Returns: A copy of the code block with the visibility of the row.
    public func headerVisibility(_ visibility: Visibility) -> MarkdownCodeBlock {
        var code = self
        code.headerVisibility = visibility
        return code
    }

    /// Returns the code block with numbers, fonts and a line height that a layout can use.
    func limited() -> MarkdownCodeBlock {
        var code = self
        code.block = block.limited()
        code.headerFont = headerFont.equalToItself
        code.headerBorder = headerBorder.map {
            Border(color: $0.color, width: .styleLength($0.width))
        }
        return code
    }
}
