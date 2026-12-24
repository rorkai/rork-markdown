public import SwiftUI

/// A type that sets the look of every list in the Markdown views inside a view.
///
/// Apply a style with ``SwiftUICore/View/markdownListStyle(_:)``. A view calls
/// ``makeBody(configuration:)`` for the levels of bulleted and of ordered lists when it appears and
/// again after the environment changes, not for every update of its text.
///
/// ```swift
/// struct CompactListStyle: MarkdownListStyle {
///     func makeBody(configuration: Configuration) -> MarkdownList {
///         configuration.content
///             .indentationWidth(configuration.level == 1 ? 16 : 22)
///             .markerForegroundStyle(.primary)
///     }
/// }
/// ```
///
/// The style applies to the lists inside quotes too. The text of the items has the font and the
/// color of the text around the list.
@MainActor
@preconcurrency
public protocol MarkdownListStyle {
    /// The properties of the lists at one level.
    typealias Configuration = MarkdownListStyleConfiguration

    /// Returns the look of the lists at one level.
    func makeBody(configuration: Configuration) -> MarkdownList
}

/// The properties of the lists at one level that a list style receives.
public struct MarkdownListStyleConfiguration: Sendable {
    /// The default look of the lists.
    ///
    /// At the standard text size, the text of a bulleted list starts 22 points from the leading edge
    /// of the list. The text of an ordered list starts 32 points from it, which leaves room for
    /// numbers of two digits. At least 6 points separate the text from the marker. Bullets, numbers
    /// and open tasks have the secondary label color, and done tasks the label color. The disc is as
    /// large as the bullet of the text's font.
    public let content: MarkdownList

    /// The level of the lists, which is 1 for a list that is in no other list.
    ///
    /// Lists count whether they are bulleted or ordered. A style gives a look to ten levels, and a
    /// list that is deeper takes the look of the tenth.
    public let level: Int

    /// Whether the lists number their items.
    public let isOrdered: Bool
}

extension View {
    /// Sets the style of lists in the Markdown views inside this view.
    ///
    /// The style closest to a Markdown view applies.
    public func markdownListStyle(_ style: some MarkdownListStyle) -> some View {
        environment(\.markdownListStyle, MarkdownListStyleBox(style))
    }
}

/// A list style in the environment, which a view compares by identity to tell whether the style may
/// have changed.
@MainActor
final class MarkdownListStyleBox {
    private let style: any MarkdownListStyle

    init(_ style: some MarkdownListStyle) {
        self.style = style
    }

    func makeBody(configuration: MarkdownListStyleConfiguration) -> MarkdownList {
        style.makeBody(configuration: configuration)
    }
}

extension EnvironmentValues {
    @Entry var markdownListStyle: MarkdownListStyleBox? = nil
}
