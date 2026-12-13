public import SwiftUI

/// A type that sets the look of every code block in the Markdown views inside a view.
///
/// Apply a style with ``SwiftUICore/View/markdownCodeBlockStyle(_:)``. A view calls
/// ``makeBody(configuration:)`` when it appears and again after the environment changes, not for
/// every update of its text. Until math gets a style of its own, it takes the font, colour and
/// line height of this style as well, but not its padding or its background.
@MainActor
@preconcurrency
public protocol MarkdownCodeBlockStyle {
    /// The properties of code blocks.
    typealias Configuration = MarkdownCodeBlockStyleConfiguration

    /// Returns the look of code blocks.
    func makeBody(configuration: Configuration) -> MarkdownBlock
}

/// The properties of code blocks that a code block style receives.
public struct MarkdownCodeBlockStyleConfiguration: Sendable {
    /// The default look of code blocks, in the system's monospaced font at the footnote size.
    public let content: MarkdownBlock
}

extension View {
    /// Sets the style of code blocks in the Markdown views inside this view.
    ///
    /// The style closest to a Markdown view applies.
    public func markdownCodeBlockStyle(_ style: some MarkdownCodeBlockStyle) -> some View {
        environment(\.markdownCodeBlockStyle, MarkdownCodeBlockStyleBox(style))
    }
}

/// A code block style in the environment, which a view compares by identity to tell whether the
/// style may have changed.
@MainActor
final class MarkdownCodeBlockStyleBox {
    private let style: any MarkdownCodeBlockStyle

    init(_ style: some MarkdownCodeBlockStyle) {
        self.style = style
    }

    func makeBody(configuration: MarkdownCodeBlockStyleConfiguration) -> MarkdownBlock {
        style.makeBody(configuration: configuration)
    }
}

extension EnvironmentValues {
    @Entry var markdownCodeBlockStyle: MarkdownCodeBlockStyleBox? = nil
}
