public import SwiftUI

extension View {
    /// Sets the TeX delimiters that the Markdown views inside this view read as math.
    ///
    /// Every delimiter is on by default. Leave out the ones that your text uses for something
    /// else, or pass an empty set to turn math off.
    ///
    /// ```swift
    /// Markdown(message.text)
    ///     .markdownMathDelimiters([.doubleDollar, .parentheses, .brackets, .fence])
    /// ```
    ///
    /// A single `$` opens a formula only where it does not look like a price or a shell variable,
    /// so `$5 and $10` stays text. While a reply streams in, text after such a `$` that can still
    /// be either one stays hidden for at most 400 milliseconds.
    ///
    /// A view that gets a new set reads its whole text again and drops the reader's selection. A
    /// view that shows a document of its host keeps the delimiters of the document.
    ///
    /// - Parameter delimiters: The delimiters to read as math.
    /// - Returns: A view whose Markdown views typeset the formulas between those delimiters.
    public func markdownMathDelimiters(_ delimiters: MarkdownMathDelimiters) -> some View {
        environment(\.markdownMathDelimiters, delimiters)
    }
}

extension EnvironmentValues {
    @Entry var markdownMathDelimiters: MarkdownMathDelimiters = .all
}
