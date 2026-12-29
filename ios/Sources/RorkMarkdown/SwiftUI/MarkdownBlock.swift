public import SwiftUI

/// The look of one kind of block, such as a heading, a display formula or a thematic break.
///
/// A block style receives the default look of its blocks as `configuration.content` and returns
/// it with the changes it wants. A property that no style sets keeps the default. Headings take
/// their default color and line height from the document's text, and display formulas take their
/// color from it. Code blocks have a type of their own, ``MarkdownCodeBlock``.
///
/// Inside a list or a quote, a block keeps its font, but gets no padding, background, border or
/// space of its own. A heading in a quote takes the color of the quote.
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
    var leadingPadding: CGFloat = 0
    var bottomPadding: CGFloat = 0
    var trailingPadding: CGFloat = 0
    var backgroundColor: Color?
    var cornerRadius: CGFloat = 0
    var borderColor: Color?
    var borderWidth: CGFloat = 0
    var borderEdges = Set(Edge.allCases)
    var spacingBelow: CGFloat?

    /// Returns the block with a font for its text.
    ///
    /// Inline code in the block keeps the font of code spans.
    public func font(_ font: Font) -> MarkdownBlock {
        var block = self
        block.font = font
        return block
    }

    /// Returns the block with a color for its text.
    ///
    /// The color follows the appearance and the contrast setting of the view without a new
    /// layout, as any SwiftUI color does.
    public func foregroundStyle(_ color: Color) -> MarkdownBlock {
        var block = self
        block.foregroundColor = color
        return block
    }

    /// Returns the block with a distance between the baselines of its lines.
    ///
    /// A line is never shorter than the natural height of its fonts, as
    /// `lineHeight(_:)` describes for the document's text.
    public func lineHeight(_ lineHeight: AttributedString.LineHeight) -> MarkdownBlock {
        var block = self
        block.lineHeight = lineHeight
        return block
    }

    /// Returns the block with more space between its edges and its text.
    ///
    /// Space at the top or the bottom adds to the spacing between blocks and to any padding the
    /// block already has. A block at the top or the bottom of the document keeps its padding
    /// there too. Space at the leading or trailing edge moves the text in from that edge of the
    /// view. Text wraps at the narrower width. A background fills the padding as well as the text.
    ///
    /// ```swift
    /// configuration.content
    ///     .padding(12)
    ///     .background(Color(.secondarySystemBackground), in: .rect(cornerRadius: 12))
    /// ```
    ///
    /// - Parameters:
    ///   - edges: The edges that get the space.
    ///   - length: The space in points.
    /// - Returns: A copy of the block with the added space.
    public func padding(_ edges: Edge.Set, _ length: CGFloat) -> MarkdownBlock {
        var block = self
        if edges.contains(.top) {
            block.topPadding += length
        }
        if edges.contains(.leading) {
            block.leadingPadding += length
        }
        if edges.contains(.bottom) {
            block.bottomPadding += length
        }
        if edges.contains(.trailing) {
            block.trailingPadding += length
        }
        return block
    }

    /// Returns the block with the same space between each of its edges and its text.
    ///
    /// - Parameter length: The space in points.
    /// - Returns: A copy of the block with the added space.
    public func padding(_ length: CGFloat) -> MarkdownBlock {
        padding(.all, length)
    }

    /// Returns the block with a space of its own between its edges and its text, in place of the
    /// space that it has there.
    ///
    /// Use it to set a space without knowing the default one, which `padding(_:_:)` adds to. The
    /// space replaces padding that the block has from earlier modifiers too, and padding from later
    /// modifiers adds to it. Edges that are not in `edges` keep their space.
    ///
    /// ```swift
    /// configuration.content
    ///     .contentMargins(.horizontal, 12)
    ///     .contentMargins(.vertical, 8)
    /// ```
    ///
    /// - Parameters:
    ///   - edges: The edges that get the space.
    ///   - length: The space in points.
    /// - Returns: A copy of the block with the space.
    public func contentMargins(_ edges: Edge.Set, _ length: CGFloat) -> MarkdownBlock {
        var block = self
        if edges.contains(.top) {
            block.topPadding = length
        }
        if edges.contains(.leading) {
            block.leadingPadding = length
        }
        if edges.contains(.bottom) {
            block.bottomPadding = length
        }
        if edges.contains(.trailing) {
            block.trailingPadding = length
        }
        return block
    }

    /// Returns the block with the same space of its own between each of its edges and its text, in
    /// place of the space that it has there.
    ///
    /// - Parameter length: The space in points.
    /// - Returns: A copy of the block with the space.
    public func contentMargins(_ length: CGFloat) -> MarkdownBlock {
        contentMargins(.all, length)
    }

    /// Returns the block with a box of a color behind its text and its padding.
    ///
    /// The box spans the width of the view and has square corners. Its color follows the appearance
    /// and the contrast setting of the view without a new layout.
    ///
    /// - Parameter color: The color of the box.
    /// - Returns: A copy of the block with the background.
    public func background(_ color: Color) -> MarkdownBlock {
        background(color, in: RoundedRectangle(cornerRadius: 0))
    }

    /// Returns the block with a box of a color in the shape of a rounded rectangle behind its text
    /// and its padding.
    ///
    /// The box spans the width of the view and takes the corner radius of `shape`. Its corners are
    /// continuous, whatever the style of `shape`. Its color follows the appearance and the contrast
    /// setting of the view without a new layout.
    ///
    /// ```swift
    /// configuration.content
    ///     .background(Color(.secondarySystemBackground), in: .rect(cornerRadius: 12))
    /// ```
    ///
    /// - Parameters:
    ///   - color: The color of the box.
    ///   - shape: The shape of the box, whose corner width in points rounds its corners.
    /// - Returns: A copy of the block with the background.
    public func background(_ color: Color, in shape: RoundedRectangle) -> MarkdownBlock {
        var block = self
        block.backgroundColor = color
        block.cornerRadius = shape.cornerSize.width
        return block
    }

    /// Returns the block with a line of a color along edges of its background, in place of any
    /// border that it has.
    ///
    /// The line lies inside the edges, over the padding of the block. It adds no space to the block,
    /// so the padding makes the room for it. This example draws a line of 1 point below a heading and
    /// leaves 6 points between the two.
    ///
    /// ```swift
    /// configuration.content
    ///     .padding(.bottom, 7)
    ///     .border(Color(.separator), edges: .bottom)
    /// ```
    ///
    /// The leading and trailing edges follow the layout direction of the view. A border on all edges
    /// follows the rounded corners of the background. On some of the edges, each line is straight,
    /// and the rounded corners cut off its ends.
    ///
    /// The color follows the appearance and the contrast setting of the view without a new layout. A
    /// block without a background color draws the lines along the edges of a clear box.
    ///
    /// - Parameters:
    ///   - color: The color of the line.
    ///   - width: The width of the line in points.
    ///   - edges: The edges that get the line.
    /// - Returns: A copy of the block with the border.
    public func border(
        _ color: Color,
        width: CGFloat = 1,
        edges: Edge.Set = .all
    ) -> MarkdownBlock {
        var block = self
        block.borderColor = color
        block.borderWidth = width
        block.borderEdges = Set(Edge.allCases.filter { edges.contains(Edge.Set($0)) })
        return block
    }

    /// Returns the block with a space of its own below it, in place of the spacing that
    /// `markdownBlockSpacing(_:)` sets.
    ///
    /// The padding of the two blocks adds to the space.
    ///
    /// - Parameter spacing: The distance in points between the block and the next one.
    /// - Returns: A copy of the block with the space below it.
    public func blockSpacing(_ spacing: CGFloat) -> MarkdownBlock {
        var block = self
        block.spacingBelow = spacing
        return block
    }

    /// Returns the block with numbers, a font and a line height that a layout can use.
    ///
    /// The padding is the sum of what several calls add, and some of them can be negative, so only
    /// the block that a style returns has the length to check.
    func limited() -> MarkdownBlock {
        var block = self
        block.font = font.equalToItself
        block.lineHeight = lineHeight.equalToItself
        block.topPadding = .styleLength(topPadding)
        block.leadingPadding = .styleLength(leadingPadding)
        block.bottomPadding = .styleLength(bottomPadding)
        block.trailingPadding = .styleLength(trailingPadding)
        block.cornerRadius = .styleLength(cornerRadius)
        block.borderWidth = .styleLength(borderWidth)
        block.spacingBelow = spacingBelow.map { .styleLength($0) }
        return block
    }
}
