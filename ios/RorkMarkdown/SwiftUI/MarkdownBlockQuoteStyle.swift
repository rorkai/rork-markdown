public import SwiftUI

/// A type that sets the look of every quote in the Markdown views inside a view.
///
/// Apply a style with ``SwiftUICore/View/markdownBlockQuoteStyle(_:)``. A view calls
/// ``makeBody(configuration:)`` when it appears and again after the environment changes, not for
/// every update of its text.
///
/// ```swift
/// struct PlainQuoteStyle: MarkdownBlockQuoteStyle {
///     func makeBody(configuration: Configuration) -> MarkdownBlockQuote {
///         configuration.content
///             .foregroundStyle(.primary)
///             .paragraphSpacing(4)
///     }
/// }
/// ```
///
/// The style applies to the quotes inside lists and inside other quotes too.
@MainActor
@preconcurrency
public protocol MarkdownBlockQuoteStyle {
    /// The properties of quotes.
    typealias Configuration = MarkdownBlockQuoteStyleConfiguration

    /// Returns the look of quotes.
    func makeBody(configuration: Configuration) -> MarkdownBlockQuote
}

/// The properties of quotes that a block quote style receives.
public struct MarkdownBlockQuoteStyleConfiguration: Sendable {
    /// The default look of quotes.
    ///
    /// The text has the font of the text around the quote and the secondary label color. At the
    /// standard text size it starts 14 points from the leading edge, where a line of 3 points in
    /// the system's separator color stands.
    public let content: MarkdownBlockQuote
}

extension View {
    /// Sets the style of quotes in the Markdown views inside this view.
    ///
    /// The style closest to a Markdown view applies.
    public func markdownBlockQuoteStyle(_ style: some MarkdownBlockQuoteStyle) -> some View {
        environment(\.markdownBlockQuoteStyle, MarkdownBlockQuoteStyleBox(style))
    }
}

/// A block quote style in the environment, which a view compares by identity to tell whether the
/// style may have changed.
@MainActor
final class MarkdownBlockQuoteStyleBox {
    private let style: any MarkdownBlockQuoteStyle

    init(_ style: some MarkdownBlockQuoteStyle) {
        self.style = style
    }

    func makeBody(configuration: MarkdownBlockQuoteStyleConfiguration) -> MarkdownBlockQuote {
        style.makeBody(configuration: configuration)
    }
}

extension EnvironmentValues {
    @Entry var markdownBlockQuoteStyle: MarkdownBlockQuoteStyleBox? = nil
}
