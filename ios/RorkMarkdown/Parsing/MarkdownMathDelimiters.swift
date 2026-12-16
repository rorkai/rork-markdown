import CRorkMarkdown

/// A set of the TeX delimiters that the parser reads as math.
///
/// The empty set keeps math off, so a reply reads the way CommonMark and GitHub Flavored Markdown
/// read it.
@_spi(Math) public struct MarkdownMathDelimiters: OptionSet, Hashable, Sendable {
    /// The `RMD_PARSER_MATH_*` flags of the C API that the set holds.
    public let rawValue: UInt32

    /// Creates the set of the delimiters whose `RMD_PARSER_MATH_*` flags `rawValue` holds.
    ///
    /// - Parameter rawValue: The flags. The parser rejects a bit that the C API does not define.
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
    public static let fence = Self(rawValue: RMD_PARSER_MATH_FENCE)

    /// Every delimiter.
    public static let all = Self(rawValue: RMD_PARSER_MATH_ALL)
}
