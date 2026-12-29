public import SwiftUI

/// The look of the tables of a document.
///
/// A table style receives the default look of tables as `configuration.content` and returns it with
/// the changes it wants. A property that no style sets keeps the default. The text takes its
/// default font, color and line height from the document's text, and the header row is bold.
///
/// ```swift
/// struct ChatTableStyle: MarkdownTableStyle {
///     func makeBody(configuration: Configuration) -> MarkdownTable {
///         configuration.content
///             .font(.subheadline)
///             .headerForegroundStyle(.secondary)
///             .background(Color(.secondarySystemBackground), in: .rect(cornerRadius: 8))
///             .cellPadding(.horizontal, 16)
///     }
/// }
/// ```
public struct MarkdownTable: Hashable, Sendable {
    var font: Font?
    var foregroundColor: Color?
    var lineHeight: AttributedString.LineHeight?
    var headerFont: Font?
    var headerForegroundColor: Color?
    var headerBackgroundColor: Color
    var backgroundColor: Color
    var cornerRadius: CGFloat
    var borderColor: Color
    var borderWidth: CGFloat
    var cellTopPadding: CGFloat
    var cellLeadingPadding: CGFloat
    var cellBottomPadding: CGFloat
    var cellTrailingPadding: CGFloat
    var spacingBelow: CGFloat?

    /// Returns the table with a font for its text.
    ///
    /// The header row takes the bold face of the font, unless ``headerFont(_:)`` gives it a font of
    /// its own. Inline code in the table keeps the font of code spans.
    public func font(_ font: Font) -> MarkdownTable {
        var table = self
        table.font = font
        return table
    }

    /// Returns the table with a color for its text.
    ///
    /// The header row takes the color too, unless ``headerForegroundStyle(_:)`` gives it a color of
    /// its own. The color follows the appearance and the contrast setting of the view without a new
    /// layout, as any SwiftUI color does.
    public func foregroundStyle(_ color: Color) -> MarkdownTable {
        var table = self
        table.foregroundColor = color
        return table
    }

    /// Returns the table with a distance between the baselines of the lines in a cell.
    ///
    /// A line is never shorter than the natural height of its fonts, as
    /// `lineHeight(_:)` describes for the document's text.
    public func lineHeight(_ lineHeight: AttributedString.LineHeight) -> MarkdownTable {
        var table = self
        table.lineHeight = lineHeight
        return table
    }

    /// Returns the table with a font for its header row.
    ///
    /// The text takes the font as it is, so ask for a bold font to keep the header row bold.
    public func headerFont(_ font: Font) -> MarkdownTable {
        var table = self
        table.headerFont = font
        return table
    }

    /// Returns the table with a color for the text of its header row.
    public func headerForegroundStyle(_ color: Color) -> MarkdownTable {
        var table = self
        table.headerForegroundColor = color
        return table
    }

    /// Returns the table with a color behind its header row.
    ///
    /// The color lies on top of the table's own background. Pass `.clear` for a header row that
    /// shows the table's background.
    public func headerBackground(_ color: Color) -> MarkdownTable {
        var table = self
        table.headerBackgroundColor = color
        return table
    }

    /// Returns the table with a box of a color in the shape of a rounded rectangle behind its rows.
    ///
    /// The box is as wide as the table's columns, and at most as wide as the view. It takes the
    /// corner radius of `shape`, and it cuts off the rows and the border at its corners. Its
    /// corners are continuous, whatever the style of `shape`. A table has a clear box unless a
    /// style gives it a color, and `.clear` changes only the corners.
    ///
    /// ```swift
    /// configuration.content
    ///     .background(Color(.secondarySystemBackground), in: .rect(cornerRadius: 8))
    /// ```
    ///
    /// - Parameters:
    ///   - color: The color of the box.
    ///   - shape: The shape of the box, whose corner width in points rounds its corners.
    /// - Returns: A copy of the table with the background.
    public func background(_ color: Color, in shape: RoundedRectangle) -> MarkdownTable {
        var table = self
        table.backgroundColor = color
        table.cornerRadius = shape.cornerSize.width
        return table
    }

    /// Returns the table with a line of a color along its edge and between its rows and columns.
    ///
    /// A translucent color can be darker where a line between two cells meets the edge.
    ///
    /// - Parameters:
    ///   - color: The color of the lines.
    ///   - width: The width of each line in points, where 0 draws none.
    /// - Returns: A copy of the table with the lines.
    public func border(_ color: Color, width: CGFloat = 1) -> MarkdownTable {
        var table = self
        table.borderColor = color
        table.borderWidth = width
        return table
    }

    /// Returns the table with a space between some edges of each cell and the cell's text.
    ///
    /// The space replaces the one that the table has at those edges. It is never narrower than the
    /// lines of the table, so that no line runs through the text beside it. A letter that leans out
    /// of its own width, such as an italic j, can still touch one. Where the space is small, the
    /// rounded corners of the table can cut into the text of the cells there.
    ///
    /// - Parameters:
    ///   - edges: The edges that get the space.
    ///   - length: The space in points.
    /// - Returns: A copy of the table with the space in its cells.
    public func cellPadding(_ edges: Edge.Set, _ length: CGFloat) -> MarkdownTable {
        var table = self
        if edges.contains(.top) {
            table.cellTopPadding = length
        }
        if edges.contains(.leading) {
            table.cellLeadingPadding = length
        }
        if edges.contains(.bottom) {
            table.cellBottomPadding = length
        }
        if edges.contains(.trailing) {
            table.cellTrailingPadding = length
        }
        return table
    }

    /// Returns the table with a space of its own below it, in place of the spacing that
    /// `markdownBlockSpacing(_:)` sets.
    ///
    /// The space lies outside the border, and the padding of the next block adds to it.
    ///
    /// - Parameter spacing: The distance in points between the table and the next block.
    /// - Returns: A copy of the table with the space below it.
    public func blockSpacing(_ spacing: CGFloat) -> MarkdownTable {
        var table = self
        table.spacingBelow = spacing
        return table
    }

    /// Returns the table with numbers, fonts and a line height that a layout can use.
    func limited() -> MarkdownTable {
        var table = self
        table.font = font.equalToItself
        table.lineHeight = lineHeight.equalToItself
        table.headerFont = headerFont.equalToItself
        table.cornerRadius = .styleLength(cornerRadius)
        table.borderWidth = .styleLength(borderWidth)
        table.cellTopPadding = .styleLength(cellTopPadding)
        table.cellLeadingPadding = .styleLength(cellLeadingPadding)
        table.cellBottomPadding = .styleLength(cellBottomPadding)
        table.cellTrailingPadding = .styleLength(cellTrailingPadding)
        table.spacingBelow = spacingBelow.map { .styleLength($0) }
        return table
    }
}
