public import SwiftUI

/// A type that sets the look of every thematic break in the Markdown views inside a view.
///
/// A thematic break is the line across the reply that `---` draws after an empty line. Apply a
/// style with ``SwiftUICore/View/markdownThematicBreakStyle(_:)``. A view calls
/// ``makeBody(configuration:)`` when it appears and again after the environment changes, not for
/// every update of its text.
///
/// ```swift
/// struct WideThematicBreakStyle: MarkdownThematicBreakStyle {
///     func makeBody(configuration: Configuration) -> MarkdownBlock {
///         configuration.content
///             .foregroundStyle(.gray)
///             .contentMargins(.vertical, 16)
///     }
/// }
/// ```
///
/// The foreground style is the color of the line, also inside a list or a quote. A break at the top
/// level of the reply is as tall as its line, so its margins and padding are all the space around
/// the line. A break has no text, so a font and a line height have no effect on it.
@MainActor
@preconcurrency
public protocol MarkdownThematicBreakStyle {
    /// The properties of thematic breaks.
    typealias Configuration = MarkdownThematicBreakStyleConfiguration

    /// Returns the look of thematic breaks.
    func makeBody(configuration: Configuration) -> MarkdownBlock
}

/// The properties of thematic breaks that a thematic break style receives.
public struct MarkdownThematicBreakStyleConfiguration: Sendable {
    /// The default look of thematic breaks.
    ///
    /// The line has the system's separator color. At the standard text size it has 10 points of
    /// space above and below, which grow with the text.
    public let content: MarkdownBlock
}

extension View {
    /// Sets the style of thematic breaks in the Markdown views inside this view.
    ///
    /// The style closest to a Markdown view applies.
    public func markdownThematicBreakStyle(_ style: some MarkdownThematicBreakStyle) -> some View {
        environment(\.markdownThematicBreakStyle, MarkdownThematicBreakStyleBox(style))
    }
}

/// A thematic break style in the environment, which a view compares by identity to tell whether the
/// style may have changed.
@MainActor
final class MarkdownThematicBreakStyleBox {
    private let style: any MarkdownThematicBreakStyle

    init(_ style: some MarkdownThematicBreakStyle) {
        self.style = style
    }

    func makeBody(configuration: MarkdownThematicBreakStyleConfiguration) -> MarkdownBlock {
        style.makeBody(configuration: configuration)
    }
}

extension EnvironmentValues {
    @Entry var markdownThematicBreakStyle: MarkdownThematicBreakStyleBox? = nil
}
