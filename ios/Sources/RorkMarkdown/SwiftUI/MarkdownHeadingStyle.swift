public import SwiftUI

/// A type that sets the look of every heading in the Markdown views inside a view.
///
/// Apply a style with ``SwiftUICore/View/markdownHeadingStyle(_:)``. A view calls
/// ``makeBody(configuration:)`` once for each heading level when it appears and again after the
/// environment changes, not for every update of its text.
@MainActor
@preconcurrency
public protocol MarkdownHeadingStyle {
    /// The properties of the headings at one level.
    typealias Configuration = MarkdownHeadingStyleConfiguration

    /// Returns the look of the headings at one level.
    func makeBody(configuration: Configuration) -> MarkdownBlock
}

/// The properties of the headings at one level that a heading style receives.
public struct MarkdownHeadingStyleConfiguration: Sendable {
    /// The level of the headings, from 1 for the largest to 6.
    public let level: Int

    /// The default look of the headings at this level.
    ///
    /// The default font is the system's title, title 2 or title 3 text style in bold or
    /// semibold for levels 1 to 3, then headline, subheadline and footnote in semibold.
    public let content: MarkdownBlock
}

extension View {
    /// Sets the style of headings in the Markdown views inside this view.
    ///
    /// The style closest to a Markdown view applies.
    public func markdownHeadingStyle(_ style: some MarkdownHeadingStyle) -> some View {
        environment(\.markdownHeadingStyle, MarkdownHeadingStyleBox(style))
    }
}

/// A heading style in the environment, which a view compares by identity to tell whether the
/// style may have changed.
@MainActor
final class MarkdownHeadingStyleBox {
    private let style: any MarkdownHeadingStyle

    init(_ style: some MarkdownHeadingStyle) {
        self.style = style
    }

    func makeBody(configuration: MarkdownHeadingStyleConfiguration) -> MarkdownBlock {
        style.makeBody(configuration: configuration)
    }
}

extension EnvironmentValues {
    @Entry var markdownHeadingStyle: MarkdownHeadingStyleBox? = nil
}
