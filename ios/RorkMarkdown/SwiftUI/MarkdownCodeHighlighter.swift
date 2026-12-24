public import SwiftUI

/// A type that colors the code in the code blocks of Markdown views.
///
/// An app that shows code in replies can color it by its syntax. A highlighter receives the
/// text of one code block with the language that its fence names, and returns the runs of the
/// text that get a color of their own. Text outside every run keeps the color of the code block
/// style.
///
/// A Markdown view calls ``highlights(for:)`` off the main actor. While a reply streams, the view
/// calls it each time a line of a code block ends, with the text of the block's finished lines,
/// so the line that is still arriving shows in the code block's color. When the reply is
/// complete, it calls it once more for a block whose last line has no line break. A view runs at
/// most one call for a block at a time. If more lines end during a call, the view waits for the
/// call to return and then passes only the newest text.
///
/// After each call, the view waits as long as the call took before it calls again for the same
/// block. The calls for one block then take at most half of one core, however long each call
/// takes. A slow highlighter colors new lines later instead of taking more time.
///
/// Each call receives the block from its first line, so the time that a streamed block spends in
/// calls grows with the number of its lines times its length. Prepare what the highlighter needs,
/// such as compiled patterns, once and not in every call.
///
/// After a call, the view lays out the block again from the first line whose colors changed.
/// Colors compare with `==`, so create each color once and return the same value in every
/// call. A color made anew in each call from a closure, such as a `UIColor` with a dynamic
/// provider, never equals the one before, and the whole block then lays out again.
///
/// A view compares highlighters with `==` and colors its code again only when the highlighter
/// changes. Markdown views also share the colors of finished code that they showed recently, as
/// long as the code is not very long and the colors take little memory. A new view of the same
/// text and language with an equal highlighter then takes them without a call. The built-in code
/// block shows them in its first frame, unless the document was laid out before it had a view.
/// Equal highlighters must therefore return the same runs for the same code. When a highlighter
/// returns no runs, the next view calls it again.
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
    /// Returns the runs of a code block's text that get a color of their own.
    ///
    /// - Parameter code: The text of the code block and the language that its fence names.
    /// - Returns: The runs in any order. Where two runs overlap, the later one's color shows. A
    ///   view cuts each run to the text. A character that a run starts or ends inside, such as an
    ///   emoji with a skin tone, takes the color of its first part. Return no runs to show the
    ///   code in the code block's color, for example for a language that the highlighter does
    ///   not know.
    func highlights(for code: MarkdownCode) -> [MarkdownCodeHighlight]
}

/// The text of one code block that a highlighter colors.
///
/// Two values are equal only if their text and language have the same Unicode scalars. This
/// differs from `==` on `String`, which treats "é" and "e" followed by a combining acute accent as
/// equal although their indexes differ. A highlighter can cache its runs by the code without
/// reusing the ranges of other text.
public struct MarkdownCode: Hashable, Sendable {
    /// The lines of the block without its fences, joined by line feeds, with no line feed after
    /// the last line.
    public let text: String

    /// The first word of the block's info string, such as `swift`, or `nil` if the block names no
    /// language.
    public let language: String?

    /// Creates the code of a block, for example to test a highlighter.
    ///
    /// - Parameters:
    ///   - text: The lines of the block, joined by line feeds.
    ///   - language: The first word of the block's info string, or `nil` if the block names no
    ///     language.
    public init(text: String, language: String? = nil) {
        self.text = text
        self.language = language
    }

    /// Returns whether two blocks have the same text and language, compared by their UTF-8
    /// bytes.
    public static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.text.utf8.elementsEqual(rhs.text.utf8) && sameBytes(lhs.language, rhs.language)
    }

    /// Hashes the UTF-8 bytes of the text and the language.
    public func hash(into hasher: inout Hasher) {
        var text = text
        text.withUTF8 { hasher.combine(bytes: UnsafeRawBufferPointer($0)) }
        hasher.combine(text.utf8.count)
        if var language {
            language.withUTF8 { hasher.combine(bytes: UnsafeRawBufferPointer($0)) }
            hasher.combine(language.utf8.count)
        } else {
            hasher.combine(-1)
        }
    }

    private static func sameBytes(_ lhs: String?, _ rhs: String?) -> Bool {
        guard let lhs, let rhs else {
            return lhs == nil && rhs == nil
        }
        return lhs.utf8.elementsEqual(rhs.utf8)
    }
}

/// A run of code that a highlighter colors.
public struct MarkdownCodeHighlight: Hashable, Sendable {
    /// The characters of the run in ``MarkdownCode/text``.
    public var range: Range<String.Index>

    /// The color of the run's text.
    ///
    /// The color follows the appearance and the contrast setting of the view without a new
    /// layout, as any SwiftUI color does.
    public var color: Color

    /// Creates a run of code with a color.
    ///
    /// - Parameters:
    ///   - range: The characters of the run in ``MarkdownCode/text``. A highlighter that finds
    ///     runs as `NSRange` values can convert them with `Range(_:in:)`.
    ///   - color: The color of the run's text.
    public init(range: Range<String.Index>, color: Color) {
        self.range = range
        self.color = color
    }
}

extension View {
    /// Sets the highlighter that colors the code blocks of the Markdown views inside this view.
    ///
    /// The highlighter closest to a Markdown view applies.
    ///
    /// - Parameter highlighter: The highlighter, or `nil` to show code in the color of the code
    ///   block style.
    /// - Returns: A view whose Markdown views color their code blocks with the highlighter.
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

    /// Returns the runs that the highlighter colors in a block's code.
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
