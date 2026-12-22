public import SwiftUI

/// A type that sets the look of every table in the Markdown views inside a view.
///
/// Apply a style with ``SwiftUICore/View/markdownTableStyle(_:)``. A view calls
/// ``makeBody(configuration:)`` when it appears and again after the environment changes, not for
/// every update of its text.
///
/// The columns of a table take their widths from the text of its cells, and long text wraps. When
/// the columns are wider than the reply together, the reader scrolls the table sideways. Tables
/// inside lists and quotes have neither columns nor a style yet.
///
/// The header row takes the bold face of the table's font, unless ``MarkdownTable/headerFont(_:)``
/// gives it a font of its own. The space in a cell is never narrower than the lines of the table,
/// so no line runs through the text.
@MainActor
@preconcurrency
public protocol MarkdownTableStyle {
    /// The properties of tables.
    typealias Configuration = MarkdownTableStyleConfiguration

    /// Returns the look of tables.
    func makeBody(configuration: Configuration) -> MarkdownTable
}

/// The properties of tables that a table style receives.
public struct MarkdownTableStyleConfiguration: Sendable {
    /// The default look of tables.
    ///
    /// The text has the font and the color of the reply, and the header row is bold on a gray
    /// background. A thin border with rounded corners surrounds the table, and lines in the same
    /// color lie between its rows and columns. The rows below the header have no background.
    public let content: MarkdownTable
}

extension View {
    /// Sets the style of tables in the Markdown views inside this view.
    ///
    /// The style closest to a Markdown view applies.
    public func markdownTableStyle(_ style: some MarkdownTableStyle) -> some View {
        environment(\.markdownTableStyle, MarkdownTableStyleBox(style))
    }
}

/// A table style in the environment, which a view compares by identity to tell whether the style may
/// have changed.
@MainActor
final class MarkdownTableStyleBox {
    private let style: any MarkdownTableStyle

    init(_ style: some MarkdownTableStyle) {
        self.style = style
    }

    func makeBody(configuration: MarkdownTableStyleConfiguration) -> MarkdownTable {
        style.makeBody(configuration: configuration)
    }
}

extension EnvironmentValues {
    @Entry var markdownTableStyle: MarkdownTableStyleBox? = nil
}
