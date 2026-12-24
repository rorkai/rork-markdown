public import SwiftUI
import UIKit

/// The look of the lists of a reply at one level.
///
/// A list style receives the default look as `configuration.content` and returns it with the
/// changes it wants. A property that no style sets keeps the default, which grows with the text
/// size. A length that a style sets stays as it is at every text size, unless the style scales it.
///
/// ```swift
/// struct ChatListStyle: MarkdownListStyle {
///     func makeBody(configuration: Configuration) -> MarkdownList {
///         configuration.content
///             .indentationWidth(configuration.isOrdered ? 36 : 16)
///             .markerSpacing(10)
///             .bulletSize(6)
///             .tint(.accentColor)
///     }
/// }
/// ```
public struct MarkdownList: Hashable, Sendable {
    var indentationWidth: CGFloat?
    var markerSpacing: CGFloat?
    var markerColor: Color?
    var bulletSize: CGFloat?
    var tint: Color?
    var paragraphSpacing: CGFloat?

    /// Returns the list with a distance from the leading edge of the text around it to the text of
    /// its items.
    ///
    /// The width is the least distance, and an item whose marker needs more room together with the
    /// ``markerSpacing(_:)`` starts its text further in. In a bulleted list, markers start at the
    /// leading edge. In an ordered list, they end right before the text.
    ///
    /// All items of an ordered list start their text at the same place. The list keeps room for
    /// numbers of two digits from its first item, so the text stays in place when the tenth item
    /// streams in. At the default text size and spacing, that takes 32 points, also if the width is
    /// smaller. When the numbers of a list that streams in reach 100 and the width has no room for
    /// three digits, the text of all its items moves further in once, and some lines can wrap again.
    ///
    /// Indents stop growing at half the width of the reply, so that a deep list keeps room for its
    /// text.
    ///
    /// - Parameter width: The distance in points.
    /// - Returns: A copy of the list with the indent.
    public func indentationWidth(_ width: CGFloat) -> MarkdownList {
        var list = self
        list.indentationWidth = width
        return list
    }

    /// Returns the list with a space between each marker and the text of its item.
    ///
    /// In an ordered list, every number stands this far from its text, and at least one point. In a
    /// bulleted list, the spacing is the least space, and it is larger where the marker needs less
    /// room than the ``indentationWidth(_:)`` leaves. A marker that needs more moves the text of its
    /// item.
    ///
    /// - Parameter spacing: The space in points.
    /// - Returns: A copy of the list with the space.
    public func markerSpacing(_ spacing: CGFloat) -> MarkdownList {
        var list = self
        list.markerSpacing = spacing
        return list
    }

    /// Returns the list with a color for its bullets, its numbers and the boxes of open tasks.
    ///
    /// The color follows the appearance and the contrast setting of the view without a new layout,
    /// as any SwiftUI color does.
    public func markerForegroundStyle(_ color: Color) -> MarkdownList {
        var list = self
        list.markerColor = color
        return list
    }

    /// Returns the list with a size for its bullets.
    ///
    /// The size is the width of the disc that marks the items of the first level. The circle of the
    /// second level and the square of the third cover the same area, so the circle is a little wider
    /// and the square a little narrower. A large bullet does not make its line taller.
    ///
    /// Without a size, the disc is as large as the bullet character of the text's font.
    ///
    /// - Parameter size: The width of the disc in points.
    /// - Returns: A copy of the list with the size.
    public func bulletSize(_ size: CGFloat) -> MarkdownList {
        var list = self
        list.bulletSize = size
        return list
    }

    /// Returns the list with a color for the boxes of done tasks.
    ///
    /// The check mark keeps the color of the system's background, which is white in light mode and
    /// black in dark mode.
    public func tint(_ color: Color) -> MarkdownList {
        var list = self
        list.tint = color
        return list
    }

    /// Returns the list with a space between its items when the list is loose.
    ///
    /// A list is loose when an empty line separates two of its items or two paragraphs of one item.
    /// The space then separates all its items and the paragraphs inside them. The items of any
    /// other list have no space between them. Code blocks and tables in a list keep the space
    /// around them that `markdownBlockSpacing(_:)` and their own styles set.
    ///
    /// - Parameter spacing: The space in points.
    /// - Returns: A copy of the list with the space.
    public func paragraphSpacing(_ spacing: CGFloat) -> MarkdownList {
        var list = self
        list.paragraphSpacing = spacing
        return list
    }

    /// Sets the properties that a style gave the list in the look of a level.
    func apply(to level: inout ListLevelStyle) {
        if let indentationWidth {
            level.indent = max(0, indentationWidth)
        }
        if let markerSpacing {
            level.markerSpacing = max(0, markerSpacing)
        }
        if let markerColor {
            level.markerColor = UIColor(markerColor)
            level.taskBox.borderColor = UIColor(markerColor)
        }
        if let tint {
            level.taskBox.fillColor = UIColor(tint)
        }
        level.bulletSize = bulletSize.map { max(0, $0) }
        level.paragraphSpacing = paragraphSpacing.map { max(0, $0) }
    }
}
