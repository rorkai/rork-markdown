public import Observation
public import SwiftUI
public import UIKit

/// A type that draws code blocks of Markdown views with a SwiftUI view of its own once each block
/// has closed.
///
/// A renderer suits content that cannot show half of its source, such as a diagram or a chart
/// that a block describes. While a block streams, the built-in code block draws it. Once a later
/// block starts or the text is complete, the view calls ``makeBody(code:)`` with the block's
/// whole code and shows the result in place of the built-in block.
///
/// The view calls ``makeBody(code:)`` once for each block and measures the result once for each
/// width it lays the text out at. It proposes the width of the built-in block's card and no
/// height, so the result takes its ideal height. Give a view without one, such as a chart, a frame
/// with a height. A view whose height changes later, such as after it loads something, keeps the
/// height of its first measurement, so give it a fixed size while it loads. The view draws in a
/// layer of its own, so its updates never lay out the rest of the text. It takes the place of the
/// card, without the padding, background or header of the code block style.
///
/// The card spans the width of the Markdown view. Inside a list or a quote, it starts where the
/// text around it does. The reader's selection skips the block, and VoiceOver reads what the
/// view's own elements describe.
///
/// A view compares renderers with `==` and makes its blocks' views again only when the renderer
/// changes. If several Markdown views share a renderer, give it the same value each time, so that
/// a parent that runs its body again does not make every view again.
///
/// ```swift
/// struct PaletteRenderer: MarkdownCodeBlockRenderer {
///     func drawsBlocks(in language: String?) -> Bool {
///         language == "palette"
///     }
///
///     func makeBody(code: MarkdownCode) -> some View {
///         PaletteView(colors: code.text.split(separator: "\n"))
///     }
/// }
///
/// Markdown(text)
///     .markdownCodeBlockRenderer(PaletteRenderer())
/// ```
///
/// For code that should stay readable as it streams, the built-in block is the better choice. It
/// lays out each new line off the main actor in about the time a frame allows, scrolls long lines
/// sideways, and lets the reader select the code. See
/// [Drawing Code Blocks with Your Own Views](doc:DrawingCodeBlocksWithYourOwnViews) for how the
/// three kinds of renderer compare.
@MainActor
@preconcurrency
public protocol MarkdownCodeBlockRenderer: Equatable {
    /// The type of view that draws a code block.
    associatedtype Body: View

    /// Returns whether the renderer draws the code blocks whose fence names a language.
    ///
    /// A block that no renderer draws shows as the built-in code block. If several renderers
    /// apply to a Markdown view, the one closest to it that draws the language draws the block.
    ///
    /// - Parameter language: The first word of the block's info string, such as `swift`, or `nil`
    ///   if the block names no language.
    /// - Returns: Whether the renderer draws the block. The default returns `true`.
    func drawsBlocks(in language: String?) -> Bool

    /// Returns the view of a code block that has closed.
    ///
    /// - Parameter code: The block's whole code and its language.
    /// - Returns: The view to show in place of the block.
    @ViewBuilder
    func makeBody(code: MarkdownCode) -> Body
}

extension MarkdownCodeBlockRenderer {
    /// Returns `true`, so the renderer draws every code block.
    public func drawsBlocks(in language: String?) -> Bool {
        true
    }
}

/// A type that draws code blocks of Markdown views with a SwiftUI view of its own, also while
/// they stream.
///
/// The view makes one ``MarkdownStreamingCode`` for each block, as soon as the block appears, and
/// keeps it up to date as lines arrive. It calls ``makeBody(code:)`` as the body of a SwiftUI
/// view, so SwiftUI calls it again when the lines or the state that it reads change. Each line has
/// an id that stays the same as the block grows and text that the view builds off the main actor
/// in the code block style's font and color, with the colors of the code highlighter. A streamed
/// update then changes the last line and adds new ones. The view applies at most one update to
/// the code in each frame, however often the text grows, and measures the body again after each
/// one.
///
/// ```swift
/// struct ConsoleRenderer: MarkdownStreamingCodeBlockRenderer {
///     func makeBody(code: MarkdownStreamingCode) -> some View {
///         VStack(alignment: .leading, spacing: 2) {
///             ForEach(code.lines) { line in
///                 ConsoleLine(line: line)
///             }
///         }
///         .padding(12)
///         .frame(maxWidth: .infinity, alignment: .leading)
///     }
/// }
///
/// struct ConsoleLine: View, Equatable {
///     let line: MarkdownCodeLine
///
///     var body: some View {
///         Text(line.text)
///     }
/// }
/// ```
///
/// SwiftUI draws again only the lines whose text changed, but it visits every line of the body on
/// each update, so the main thread time of an update grows with the block. An `Equatable` view for
/// each line, as above, lets SwiftUI compare a line instead of running its body again. A flexible
/// frame on each line makes the stack size its lines in a slower way, so give the frame to the
/// stack instead. For a block of hundreds of lines, write a
/// ``MarkdownCodeBlockUIViewRepresentable``, whose time per update does not grow with the block.
///
/// The view compares renderers, picks a renderer for each block and places its view the way it
/// does for a ``MarkdownCodeBlockRenderer``.
@MainActor
@preconcurrency
public protocol MarkdownStreamingCodeBlockRenderer: Equatable {
    /// The type of view that draws a code block.
    associatedtype Body: View

    /// Returns whether the renderer draws the code blocks whose fence names a language.
    ///
    /// The view asks when a block appears. A block that no renderer draws shows as the built-in
    /// code block.
    ///
    /// - Parameter language: The first word of the block's info string, such as `swift`, or `nil`
    ///   if the block names no language.
    /// - Returns: Whether the renderer draws the block. The default returns `true`.
    func drawsBlocks(in language: String?) -> Bool

    /// Returns the view of a code block, which shows the block's lines as they arrive.
    ///
    /// - Parameter code: The lines of the block, which the view updates as the block grows.
    /// - Returns: The view to show in place of the block.
    @ViewBuilder
    func makeBody(code: MarkdownStreamingCode) -> Body
}

extension MarkdownStreamingCodeBlockRenderer {
    /// Returns `true`, so the renderer draws every code block.
    public func drawsBlocks(in language: String?) -> Bool {
        true
    }
}

/// A type that draws code blocks of Markdown views with a UIKit view of its own that receives
/// only the text that each update adds.
///
/// A renderer of this kind suits a long block that streams into a view that keeps its own text
/// storage, as the built-in block does. The Markdown view calls ``makeUIView(language:)`` when a
/// block comes near the visible area, then ``append(_:to:)`` with the block's code so far and again
/// with each piece that arrives, at most once in each frame. After each call, it measures the view
/// with `sizeThatFits(_:)` at the width of the built-in block's card and gives the view the height
/// that the result asks for. Both calls run on the main actor once in a frame, so keep their time
/// independent of the length of the block. Lay out only the new lines in ``append(_:to:)``, and
/// compute the result of `sizeThatFits(_:)` from heights you already know. A `UITextView` with scrolling turned
/// off lays out all of its text when it is measured, so it slows down as the block grows.
///
/// Once the block leaves the area near the screen, the Markdown view lets go of its view. If the
/// block comes back, it makes a new view and appends the whole code again. In rare cases, text that
/// arrives later changes code before its end. The view then also starts over with a new view.
///
/// ```swift
/// struct LogRenderer: MarkdownCodeBlockUIViewRepresentable {
///     func makeUIView(language: String?) -> LogView {
///         LogView()
///     }
///
///     func append(_ code: String, to view: LogView) {
///         view.appendText(code)
///     }
/// }
/// ```
///
/// The view compares renderers, picks a renderer for each block and places its view the way it
/// does for a ``MarkdownCodeBlockRenderer``.
@MainActor
@preconcurrency
public protocol MarkdownCodeBlockUIViewRepresentable: Equatable {
    /// The type of view that draws a code block.
    associatedtype UIViewType: UIView

    /// Returns whether the renderer draws the code blocks whose fence names a language.
    ///
    /// The view asks when a block appears. A block that no renderer draws shows as the built-in
    /// code block.
    ///
    /// - Parameter language: The first word of the block's info string, such as `swift`, or `nil`
    ///   if the block names no language.
    /// - Returns: Whether the renderer draws the block. The default returns `true`.
    func drawsBlocks(in language: String?) -> Bool

    /// Returns a new view for a code block, before it holds any code.
    ///
    /// - Parameter language: The first word of the block's info string, or `nil` if the block
    ///   names no language.
    /// - Returns: The view to show in place of the block.
    func makeUIView(language: String?) -> UIViewType

    /// Adds code that arrived at the end of a block to the block's view.
    ///
    /// The pieces of all calls for one view, joined in order, are the block's code. Its lines are
    /// joined by line feeds, and a piece adds the line feed before a line once that line starts.
    ///
    /// - Parameters:
    ///   - code: The code that arrived since the previous call, which is all of the code so far
    ///     in the first call. It is never empty.
    ///   - view: The view that ``makeUIView(language:)`` returned for the block.
    func append(_ code: String, to view: UIViewType)
}

extension MarkdownCodeBlockUIViewRepresentable {
    /// Returns `true`, so the renderer draws every code block.
    public func drawsBlocks(in language: String?) -> Bool {
        true
    }
}

/// The lines of a code block that a ``MarkdownStreamingCodeBlockRenderer`` shows as they arrive.
///
/// The Markdown view changes ``lines`` and ``isComplete`` at most once in each frame, and only on
/// the main actor. SwiftUI then updates the views that read them.
@MainActor
@Observable
public final class MarkdownStreamingCode {
    /// The first word of the block's info string, such as `swift`, or `nil` if the block names no
    /// language.
    public let language: String?

    /// The lines of the block that have arrived, from the first.
    ///
    /// The last line can still grow while ``isComplete`` is `false`.
    public private(set) var lines: [MarkdownCodeLine] = []

    /// Whether the block has closed, so that no more lines arrive and the text of its lines no
    /// longer changes.
    ///
    /// A ``MarkdownCodeHighlighter`` can still color the lines after the block closes.
    public private(set) var isComplete = false

    package init(language: String?) {
        self.language = language
    }

    /// Replaces the lines from an index to the end in one change.
    ///
    /// - Parameters:
    ///   - first: The index of the first line to replace.
    ///   - newLines: The lines from that index to the end of the block.
    package func replaceLines(from first: Int, with newLines: [MarkdownCodeLine]) {
        let start = min(first, lines.count)
        lines.replaceSubrange(start..., with: newLines)
    }

    /// Records whether the block has closed.
    package func setComplete(_ isComplete: Bool) {
        guard isComplete != self.isComplete else {
            return
        }
        self.isComplete = isComplete
    }
}

/// One line of a code block that a ``MarkdownStreamingCodeBlockRenderer`` shows.
public struct MarkdownCodeLine: Identifiable, Equatable, Sendable {
    /// The index of the line in its block, which stays the same as the block grows.
    public let id: Int

    /// The line's text without its line break.
    ///
    /// A line that the Markdown view makes has the font and the color of the code block style,
    /// and the colors that the code highlighter gave its runs, as SwiftUI attributes. A line made
    /// with ``init(id:text:)`` keeps the attributes of its text as they are.
    public let text: AttributedString

    /// Creates a line of a code block, for example to test a view that shows lines.
    ///
    /// The line keeps the attributes of `text`, so a test that needs the font or the colors of
    /// the code block style sets them itself.
    ///
    /// - Parameters:
    ///   - id: The index of the line in its block.
    ///   - text: The line's text without its line break.
    public init(id: Int, text: AttributedString) {
        self.id = id
        self.text = text
    }
}

extension View {
    /// Draws the code blocks of the Markdown views inside this view with a SwiftUI view once each
    /// block has closed.
    ///
    /// If several renderers apply, the one closest to a Markdown view that draws a block's
    /// language draws the block.
    ///
    /// - Parameter renderer: The renderer.
    /// - Returns: A view whose Markdown views draw their code blocks with the renderer.
    public func markdownCodeBlockRenderer(_ renderer: some MarkdownCodeBlockRenderer) -> some View {
        modifier(CodeBlockRendererModifier(renderer: CodeBlockRenderer(renderer)))
    }

    /// Draws the code blocks of the Markdown views inside this view with a SwiftUI view, also
    /// while they stream.
    ///
    /// If several renderers apply, the one closest to a Markdown view that draws a block's
    /// language draws the block.
    ///
    /// - Parameter renderer: The renderer.
    /// - Returns: A view whose Markdown views draw their code blocks with the renderer.
    public func markdownCodeBlockRenderer(
        _ renderer: some MarkdownStreamingCodeBlockRenderer
    ) -> some View {
        modifier(CodeBlockRendererModifier(renderer: CodeBlockRenderer(renderer)))
    }

    /// Draws the code blocks of the Markdown views inside this view with a UIKit view that
    /// receives the text of each block as it arrives.
    ///
    /// If several renderers apply, the one closest to a Markdown view that draws a block's
    /// language draws the block.
    ///
    /// - Parameter renderer: The renderer.
    /// - Returns: A view whose Markdown views draw their code blocks with the renderer.
    public func markdownCodeBlockRenderer(
        _ renderer: some MarkdownCodeBlockUIViewRepresentable
    ) -> some View {
        modifier(CodeBlockRendererModifier(renderer: CodeBlockRenderer(renderer)))
    }
}

/// Puts a code block renderer in front of the renderers that the environment holds.
private struct CodeBlockRendererModifier: ViewModifier {
    let renderer: CodeBlockRenderer

    func body(content: Content) -> some View {
        content.transformEnvironment(\.markdownCodeBlockRenderers) { renderers in
            renderers.insert(renderer, at: 0)
        }
    }
}

/// A code block renderer of any of the three kinds, which a document compares with the
/// renderer's own `==`.
@MainActor
package final class CodeBlockRenderer {
    /// How a renderer draws the blocks it takes.
    package enum Kind {
        /// A SwiftUI view for each block that has closed.
        case closed

        /// A SwiftUI view for each block, which shows the lines as they arrive.
        case streaming

        /// A UIKit view for each block, which receives the code as it arrives.
        case uiKit
    }

    package let kind: Kind
    private let renderer: Any
    private let draws: (String?) -> Bool
    private let isSame: (Any) -> Bool
    private let makeClosedView: ((MarkdownCode) -> AnyView)?
    private let makeStreamingView: ((MarkdownStreamingCode) -> AnyView)?
    private let makeView: ((String?) -> UIView)?
    private let appendCode: ((String, UIView) -> Void)?

    package init<Renderer: MarkdownCodeBlockRenderer>(_ renderer: Renderer) {
        kind = .closed
        self.renderer = renderer
        draws = { renderer.drawsBlocks(in: $0) }
        isSame = { ($0 as? Renderer) == renderer }
        makeClosedView = { AnyView(renderer.makeBody(code: $0)) }
        makeStreamingView = nil
        makeView = nil
        appendCode = nil
    }

    package init<Renderer: MarkdownStreamingCodeBlockRenderer>(_ renderer: Renderer) {
        kind = .streaming
        self.renderer = renderer
        draws = { renderer.drawsBlocks(in: $0) }
        isSame = { ($0 as? Renderer) == renderer }
        makeClosedView = nil
        makeStreamingView = { AnyView(StreamingCodeBlock(renderer: renderer, code: $0)) }
        makeView = nil
        appendCode = nil
    }

    package init<Renderer: MarkdownCodeBlockUIViewRepresentable>(_ renderer: Renderer) {
        kind = .uiKit
        self.renderer = renderer
        draws = { renderer.drawsBlocks(in: $0) }
        isSame = { ($0 as? Renderer) == renderer }
        makeClosedView = nil
        makeStreamingView = nil
        makeView = { renderer.makeUIView(language: $0) }
        appendCode = { code, view in
            if let view = view as? Renderer.UIViewType {
                renderer.append(code, to: view)
            }
        }
    }

    /// Returns whether the renderer draws the blocks whose fence names a language.
    package func drawsBlocks(in language: String?) -> Bool {
        draws(language)
    }

    /// Returns whether another box holds a renderer of the same type that is equal to this one.
    package func isSame(as other: CodeBlockRenderer) -> Bool {
        self === other || isSame(other.renderer)
    }

    /// Returns the view of a closed block, or an empty view for a renderer of another kind.
    package func makeView(code: MarkdownCode) -> AnyView {
        makeClosedView?(code) ?? AnyView(EmptyView())
    }

    /// Returns the view of a streaming block, or an empty view for a renderer of another kind.
    package func makeView(code: MarkdownStreamingCode) -> AnyView {
        makeStreamingView?(code) ?? AnyView(EmptyView())
    }

    /// Returns a new UIKit view for a block, or an empty view for a renderer of another kind.
    package func makeUIView(language: String?) -> UIView {
        makeView?(language) ?? UIView()
    }

    /// Adds code that arrived at the end of a block to the block's UIKit view.
    package func append(_ code: String, to view: UIView) {
        appendCode?(code, view)
    }
}

/// The view of a streaming block, whose body is the renderer's body.
///
/// SwiftUI observes what a body reads, so the renderer's view updates when the lines it reads
/// change. A view that the renderer made outside a body would keep the lines it was made with.
private struct StreamingCodeBlock<Renderer: MarkdownStreamingCodeBlockRenderer>: View {
    let renderer: Renderer
    let code: MarkdownStreamingCode

    var body: some View {
        renderer.makeBody(code: code)
    }
}

extension EnvironmentValues {
    @Entry var markdownCodeBlockRenderers: [CodeBlockRenderer] = []
}
