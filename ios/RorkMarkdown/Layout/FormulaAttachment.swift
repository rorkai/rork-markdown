package import Foundation

/// A formula in the text of a fragment, which a reader selects as one character and copies as its
/// source.
package struct FormulaAttachment: Equatable, Sendable {
    /// The UTF-16 offsets of the formula in ``LayoutFragment/text``.
    ///
    /// They take in the U+2066 before an ``isIsolated`` formula and the U+2069 after a closed one.
    package var range: Range<Int>

    /// The delimiter before the formula in the source text, with the line break and the blank lines
    /// after it.
    package var opening: String

    /// The delimiter after the formula in the source text, with the line break before it.
    ///
    /// An open formula has no delimiter there, but its last command can be incomplete. The text
    /// leaves such a command out, and it stands here.
    package var closing: String

    package var isDisplay: Bool

    /// Whether the formula lies between U+2066 and U+2069, as every inline formula and a display
    /// formula after the marker of a list item do.
    package var isIsolated: Bool

    /// Whether the formula's closing delimiter has arrived.
    package var isClosed: Bool

    /// Whether the layout shows the formula's source, because the core cannot typeset it.
    package var showsSource: Bool

    /// Returns the formula's TeX without its delimiters.
    ///
    /// - Parameter text: The text of the fragment that holds the formula.
    /// - Returns: The TeX, with a line feed at each of its line breaks.
    package func content(in text: NSString) -> String {
        var range = range
        if isIsolated, !range.isEmpty {
            range = (range.lowerBound + 1)..<range.upperBound
            if isClosed, !range.isEmpty {
                range = range.lowerBound..<(range.upperBound - 1)
            }
        }
        return text.substring(with: NSRange(range))
            .replacingOccurrences(of: "\u{2028}", with: "\n")
    }

    /// Returns the formula as the source text has it, without the markers of the quotes and lists
    /// around it.
    ///
    /// - Parameter text: The text of the fragment that holds the formula.
    /// - Returns: The TeX between its delimiters.
    package func source(in text: NSString) -> String {
        opening + content(in: text) + closing
    }
}

extension [FormulaAttachment] {
    /// Returns the formulas that a range of the fragment's text touches.
    ///
    /// The formulas are those of one fragment in the order of its text.
    package func touching(_ range: Range<Int>) -> ArraySlice<FormulaAttachment> {
        let first = partitioningIndex { $0.range.upperBound > range.lowerBound }
        return self[first...].prefix { $0.range.lowerBound < range.upperBound }
    }
}
