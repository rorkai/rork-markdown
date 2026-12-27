import CRorkMarkdown

/// A set of the TeX delimiters that the parser reads as math.
///
/// The empty set turns math off, so a document reads the way CommonMark and GitHub Flavored
/// Markdown read it. Set the delimiters of a view with
/// ``SwiftUICore/View/markdownMathDelimiters(_:)``.
public struct MarkdownMathDelimiters: OptionSet, Hashable, Sendable {
    /// The bits of the delimiters in the set.
    public let rawValue: UInt32

    /// Creates a set from the bits of its delimiters.
    ///
    /// - Parameter rawValue: The bits, as ``rawValue`` gives them for another set. A view shows its
    ///   text as plain text if the set holds a bit that no delimiter has.
    public init(rawValue: UInt32) {
        self.rawValue = rawValue
    }

    /// A single `$` on each side of an inline formula, as in `$x^2$`.
    public static let dollar = Self(rawValue: RMD_PARSER_MATH_DOLLAR)

    /// `$$` at the start of a line, which opens a display formula that `$$` closes.
    public static let doubleDollar = Self(rawValue: RMD_PARSER_MATH_DOUBLE_DOLLAR)

    /// `\(` and `\)` around an inline formula.
    public static let parentheses = Self(rawValue: RMD_PARSER_MATH_PARENTHESES)

    /// `\[` at the start of a line, which opens a display formula that `\]` closes.
    public static let brackets = Self(rawValue: RMD_PARSER_MATH_BRACKETS)

    /// A fenced code block whose info string is `math`, which holds a display formula.
    ///
    /// Leave it out to draw such a block with a ``MarkdownCodeBlockRenderer`` of your own, which
    /// gets code blocks and no formulas.
    public static let fence = Self(rawValue: RMD_PARSER_MATH_FENCE)

    /// Every delimiter.
    public static let all = Self(rawValue: RMD_PARSER_MATH_ALL)
}
