public import SwiftUI

/// A type that colours the code in the code blocks of Markdown views.
///
/// An app that shows code in replies can colour it by its syntax. A highlighter receives the
/// text of one code block with the language that its fence names, and returns the runs of the
/// text that get a colour of their own. Text outside every run keeps the colour of the code block
/// style. Code blocks inside a list or a quote are not coloured.
///
/// A Markdown view calls ``highlights(for:)`` off the main actor. While a reply streams, the view
/// calls it each time a line of a code block ends, with the text of the block's finished lines,
/// so the line that is still arriving shows in the code block's colour. When the reply is
/// complete, it calls it once more for a block whose last line has no line break. A view runs at
/// most one call for a block at a time. If more lines end during a call, the view waits for the
/// call to return and then passes only the newest text.
///
/// After each call, the view waits as long as the call took before it calls again for the same
/// block. The calls for one block then take at most half of one core, however long each call
/// takes. A slow highlighter colours new lines later instead of taking more time.
///
/// Each call receives the block from its first line, so the time that a streamed block spends in
/// calls grows with the number of its lines times its length. Prepare what the highlighter needs,
/// such as compiled patterns, once and not in every call.
///
/// After a call, the view lays out the block again from the first line whose colours changed.
/// Colours compare with `==`, so create each colour once and return the same value in every
/// call. A colour made anew in each call from a closure, such as a `UIColor` with a dynamic
/// provider, never equals the one before, and the whole block then lays out again.
///
/// A view compares highlighters with `==` and colours its code again only when the highlighter
/// changes.
///
/// ```swift
/// struct TodoHighlighter: MarkdownCodeHighlighter {
///     func highlights(for code: MarkdownCode) -> [MarkdownCodeHighlight] {
///         code.text.ranges(of: "TODO").map {
///             MarkdownCodeHighlight(range: $0, color: .orange)
///         }
///     }
/// }
///
/// Markdown(reply)
///     .markdownCodeHighlighter(TodoHighlighter())
/// ```
public protocol MarkdownCodeHighlighter: Equatable, Sendable {
    /// Returns the runs of a code block's text that get a colour of their own.
    ///
    /// - Parameter code: The text of the code block and the language that its fence names.
    /// - Returns: The runs in any order. Where two runs overlap, the later one's colour shows. A
    ///   view cuts each run to the text. A character that a run starts or ends inside, such as an
    ///   emoji with a skin tone, takes the colour of its first part. Return no runs to show the
    ///   code in the code block's colour, for example for a language that the highlighter does
    ///   not know.
    func highlights(for code: MarkdownCode) -> [MarkdownCodeHighlight]
}

/// The text of one code block that a highlighter colours.
public struct MarkdownCode: Hashable, Sendable {
    /// The lines of the block without its fences, joined by line feeds, with no line feed after
    /// the last line.
    public let text: String

    /// The first word of the block's info string, such as `swift`, or `nil` if the block names no
    /// language.
    public let language: String?

    package init(text: String, language: String?) {
        self.text = text
        self.language = language
    }
}

/// A run of code that a highlighter colours.
public struct MarkdownCodeHighlight: Hashable, Sendable {
    /// The characters of the run in ``MarkdownCode/text``.
    public var range: Range<String.Index>

    /// The colour of the run's text.
    ///
    /// The colour follows the appearance and the contrast setting of the view without a new
    /// layout, as any SwiftUI colour does.
    public var color: Color

    /// Creates a run of code with a colour.
    ///
    /// - Parameters:
    ///   - range: The characters of the run in ``MarkdownCode/text``. A highlighter that finds
    ///     runs as `NSRange` values can convert them with `Range(_:in:)`.
    ///   - color: The colour of the run's text.
    public init(range: Range<String.Index>, color: Color) {
        self.range = range
        self.color = color
    }
}

extension View {
    /// Sets the highlighter that colours the code blocks of the Markdown views inside this view.
    ///
    /// The highlighter closest to a Markdown view applies.
    ///
    /// - Parameter highlighter: The highlighter, or `nil` to show code in the colour of the code
    ///   block style.
    /// - Returns: A view whose Markdown views colour their code blocks with the highlighter.
    public func markdownCodeHighlighter(
        _ highlighter: (any MarkdownCodeHighlighter)?
    ) -> some View {
        environment(\.markdownCodeHighlighter, highlighter.map(CodeHighlighter.init))
    }
}

/// A code highlighter that the layout compares with the highlighter's own `==`.
package struct CodeHighlighter: Equatable, Sendable {
    private let highlighter: any MarkdownCodeHighlighter

    package init(_ highlighter: any MarkdownCodeHighlighter) {
        self.highlighter = highlighter
    }

    /// Returns the runs that the highlighter colours in a block's code.
    package func highlights(for code: MarkdownCode) -> [MarkdownCodeHighlight] {
        highlighter.highlights(for: code)
    }

    package static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.highlighter.isEqual(to: rhs.highlighter)
    }
}

extension MarkdownCodeHighlighter {
    fileprivate func isEqual(to other: any MarkdownCodeHighlighter) -> Bool {
        guard let other = other as? Self else {
            return false
        }
        return self == other
    }
}

extension EnvironmentValues {
    @Entry var markdownCodeHighlighter: CodeHighlighter? = nil
}
