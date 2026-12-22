public import SwiftUI

/// A type that sets the look of every display formula in the Markdown views inside a view.
///
/// Apply a style with `markdownMathBlockStyle(_:)`. A view calls ``makeBody(configuration:)`` when
/// it appears and again after the environment changes, not for every update of its text.
///
/// ```swift
/// struct CardMathBlockStyle: MarkdownMathBlockStyle {
///     func makeBody(configuration: Configuration) -> MarkdownBlock {
///         configuration.content
///             .foregroundStyle(.indigo)
///             .padding(12)
///             .background(Color(.secondarySystemBackground), in: .rect(cornerRadius: 12))
///             .blockSpacing(16)
///     }
/// }
/// ```
///
/// The font sets the size of the formulas. A line height has no effect on them. The color applies
/// inside a list or a quote too, but only a display formula at the top level of the reply gets the
/// padding, the background and the border. A formula that the view cannot typeset shows its source
/// in the color of the style.
@_spi(Math)
@MainActor
@preconcurrency
public protocol MarkdownMathBlockStyle {
    /// The properties of display formulas.
    typealias Configuration = MarkdownMathBlockStyleConfiguration

    /// Returns the look of display formulas.
    func makeBody(configuration: Configuration) -> MarkdownBlock
}

/// The properties of display formulas that a math block style receives.
@_spi(Math)
public struct MarkdownMathBlockStyleConfiguration: Sendable {
    /// The default look of display formulas.
    ///
    /// A formula takes the size and the color of the text around it. It has 4 points of padding
    /// above and below and no background.
    public let content: MarkdownBlock
}

extension View {
    /// Sets the style of display formulas in the Markdown views inside this view.
    ///
    /// The style closest to a Markdown view applies.
    @_spi(Math)
    public func markdownMathBlockStyle(_ style: some MarkdownMathBlockStyle) -> some View {
        environment(\.markdownMathBlockStyle, MarkdownMathBlockStyleBox(style))
    }
}

/// A math block style in the environment, which a view compares by identity to tell whether the
/// style may have changed.
@MainActor
final class MarkdownMathBlockStyleBox {
    private let style: any MarkdownMathBlockStyle

    init(_ style: some MarkdownMathBlockStyle) {
        self.style = style
    }

    func makeBody(configuration: MarkdownMathBlockStyleConfiguration) -> MarkdownBlock {
        style.makeBody(configuration: configuration)
    }
}

extension EnvironmentValues {
    @Entry var markdownMathBlockStyle: MarkdownMathBlockStyleBox? = nil
}
