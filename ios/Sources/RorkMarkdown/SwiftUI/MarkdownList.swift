public import SwiftUI
import UIKit

/// The look of the lists of a document at one level.
///
/// A list style receives the default look as `configuration.content` and returns it with the
/// changes it wants. A property that no style sets keeps the default, which grows with the text
/// size. A length that a style sets stays as it is at every text size, unless the style scales it.
///
/// ```swift
/// struct ChatListStyle: MarkdownListStyle {
///     func makeBody(configuration: Configuration) -> MarkdownList {
///         configuration.content
///             .indentationWidth(36)
///             .markerSpacing(8)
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
    /// Without a width, the text of every list starts at the same place, which leaves room for a
    /// number of two digits. The text therefore stays in place when the tenth item of a numbered
    /// list streams in.
    ///
    /// The width is the least distance. Text starts further in where a marker and the
    /// ``markerSpacing(_:)`` after it need more room, and numbers always need the room of two
    /// digits. When the numbers of a list that streams in reach 100 and the width has no room for
    /// three digits, the text of all its items moves further in once, and some lines can wrap again.
    ///
    /// Indents stop growing at two fifths of the width of the view, so that a deep list keeps room
    /// for its text.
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
    /// Every number, bullet and task box ends this far before the text.
    ///
    /// - Parameter spacing: The space in points, which is at least one point.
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

    /// Returns the list with numbers that a layout can use.
    func limited() -> MarkdownList {
        var list = self
        list.indentationWidth = indentationWidth.map { .styleLength($0) }
        list.markerSpacing = markerSpacing.map { .styleLength($0, atLeast: 1) }
        list.bulletSize = bulletSize.map { .styleLength($0) }
        list.paragraphSpacing = paragraphSpacing.map { .styleLength($0) }
        return list
    }

    /// Sets the properties that a style gave the list in the look of a level.
    func apply(to level: inout ListLevelStyle) {
        if let indentationWidth {
            level.indent = indentationWidth
        }
        if let markerSpacing {
            level.markerSpacing = markerSpacing
        }
        if let markerColor {
            level.markerColor = UIColor(markerColor)
            level.taskBox.borderColor = UIColor(markerColor)
        }
        if let tint {
            level.taskBox.fillColor = UIColor(tint)
        }
        level.bulletSize = bulletSize
        level.paragraphSpacing = paragraphSpacing
    }
}
