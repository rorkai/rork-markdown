public import SwiftUI
import UIKit

/// A view that shows Markdown text, such as a reply that a language model streams.
///
/// Pass the whole text each time it grows, with `isComplete` set to `false` until it stops. If
/// the new text starts with the text before it and that text was not complete, the view parses
/// and lays out only what it adds. Any other text replaces the reply and is parsed again from the
/// start. To tell the two apart, the view compares the bytes of the previous text, which takes
/// about 6 µs for a 300 KB reply on a Mac with an M5 Max.
///
/// ```swift
/// Markdown(message.text, isComplete: !message.isWriting)
///     .font(.body)
///     .lineHeight(.exact(points: 24))
///     .markdownBlockSpacing(12)
/// ```
///
/// The view reads the environment's font, line height, Dynamic Type size, Bold Text setting and
/// `openURL` action. A tap on a link opens its destination with that action. SwiftUI does not
/// let a view read `foregroundStyle` or `tint`, so text colors come from
/// ``SwiftUICore/View/markdownTextAttributes(_:for:)`` and the block styles instead.
///
/// The reader can select and copy the text unless
/// ``SwiftUICore/View/markdownTextSelection(_:)`` turns selection off.
///
/// A long press or a right click on a link opens a menu that shows the address and can open, copy
/// and share it. A web page can also go to the Reading List, and
/// ``SwiftUICore/View/markdownLinkPreviews(_:)`` adds a preview of it. Opening the link uses your
/// `openURL` action. The preview and the other entries take the address from the text, even if that
/// action opens another one for it.
///
/// The menu is in the language of your app, and so is what VoiceOver reads for the copy button of a
/// code block. If the library does not have that language, iOS picks another one the way it does for
/// its own menus. It takes the next language of the reader that the library has, or English.
///
/// ``RorkMarkdown`` lists what the view shows and what it leaves out. The view loads no images. An
/// image shows its alternative text, or a view of your own if you pass a renderer to
/// ``SwiftUICore/View/markdownImageRenderer(_:)``.
///
/// The view typesets TeX math between the delimiters that
/// ``SwiftUICore/View/markdownMathDelimiters(_:)`` sets, which are all of them by default.
/// <doc:ShowingMath> lists the commands that it reads and the formulas that show their source.
///
/// While the text is not complete, some marks stay hidden, and the text after them shows in its
/// style before the mark that closes it arrives. They are a `*`, `**`, `***` or `~~` that starts a
/// word, and a single backtick right before the text of a code span. If the paragraph ends without a
/// closing mark, the opening one shows as text, as it does in the complete text, and the text after
/// it moves. Inside a style of its own kind, or after a `[` that can still start a link, a `*` or
/// `~~` shows as text until it closes. So does any other mark, such as `_`. A mark at the very end
/// of the text stays hidden until the next character arrives, which tells what it does.
///
/// Text in brackets waits for the character after them, but for no more than 64 characters. At the
/// start of a paragraph, a `:` after the brackets hides the text again for as long as it may define
/// a link, as `[a]: b` does. A link shows its text while its address arrives, and the address stays
/// hidden. Until the whole address is there, a tap on the link does nothing and VoiceOver reads it
/// as plain text.
///
/// The text that an update adds appears at once. To fade it in instead, pass `.opacity` to
/// ``SwiftUICore/View/markdownContentTransition(_:)``.
///
/// Unlike `Text`, a line is never shorter than the natural height of its fonts, whatever line
/// height the environment asks for. A smaller line height leaves the natural height, so the
/// glyphs of one line never reach into the next.
///
/// The view takes the width it is offered and the height its text needs. A reply that lays out
/// within a few milliseconds has its exact height in its first frame. A longer one lays out
/// what is on screen first and estimates the rest, then swaps in the exact heights at once.
///
/// A text of 40 KB or more that does not continue the text before it, such as a finished reply
/// that a conversation opens, is parsed away from the main thread. Until the parse ends, the
/// view is as tall as an estimate from the width and the lines of the text. The
/// blocks keep that height when they arrive, unless the spacing between them alone is taller,
/// until their exact heights replace it. If the view was on screen during the parse, the blocks
/// that start around its visible area then lay out away from the main thread as well, and the
/// view draws the reply once they have. A block that starts further up lays out its visible part
/// on the main thread.
///
/// If a scroll view encloses the view and shows the end of its content, it keeps showing the end
/// as the reply grows, until the reader scrolls. Otherwise the view scrolls it by the distance
/// that a change moves the text at the top of the visible area, so the text the reader sees stays
/// where it is. A `UITableView` sets its content offset itself, so there the view only keeps
/// showing the end, and only once the reader or the app has scrolled to it. If the host sets the
/// content offset itself, turn this off with
/// ``SwiftUICore/View/markdownScrollAdjustmentDisabled(_:)``.
public struct Markdown: View {
    private let content: MarkdownContent

    /// Creates a view that shows Markdown text.
    ///
    /// - Parameters:
    ///   - text: The whole text so far.
    ///   - isComplete: Whether the text is final. While it is `false`, the parser can hold back
    ///     the end of the text, where later text may change what the syntax means. Pass `true`
    ///     once the text stops growing, and the view shows what a parse of the whole text gives.
    public init(_ text: String, isComplete: Bool = true) {
        content = .text(text, isComplete: isComplete)
    }

    /// Creates a view that shows a document that a host keeps.
    ///
    /// The document's text, theme, width and image renderer decide its layout, so the view ignores
    /// the font, the styles and the image renderer of its environment and shows the text as the
    /// document laid it out. Give the view the width that the document has. The environment's code
    /// highlighter, code block renderers and selection setting apply as they do for a view that
    /// takes text, and so do its link previews and `openURL` action. The views that show one
    /// document share its highlighter and renderers, so give them the same ones.
    ///
    /// - Parameter document: The document to show.
    @_spi(TextEngine) public init(_ document: MarkdownDocument) {
        content = .document(document)
    }

    /// The view that draws the text.
    public var body: some View {
        MarkdownSurface(content: content)
    }

    /// Whether the library's core, instead of TextKit, lays out the text of the Markdown views and
    /// documents created from now on.
    ///
    /// The core lays out paragraphs, headings, quotes, list items, table cells and thematic breaks.
    /// A view's lines, selection, links and VoiceOver elements then come from it. Views and
    /// documents that exist keep the engine they started with, and a view that shows a
    /// ``MarkdownDocument`` uses the document's. The default is `true`, and with `false` TextKit
    /// lays out everything and math is off.
    ///
    /// TextKit still lays out each of them that holds any of the following:
    ///
    /// - A code block or HTML other than a `<br>` in a table cell.
    /// - An image in a table cell.
    /// - A vertical tab, or more than 256 tabs in one paragraph.
    /// - A change of color, background, strikethrough, underline or link inside a ligature that
    ///   the font does not require, such as a link that ends inside the ligature of
    ///   `f[i](https://example.com)` in some fonts. A required ligature, such as that of an
    ///   Arabic lam and alef, takes the color of its first letter instead, unless a background
    ///   changes inside it or a vowel mark follows the change. A change inside a character, such
    ///   as `~~a~~` followed by a combining accent, gives the whole character the style of its
    ///   first part.
    /// - Struck text in a font whose x-height is not positive.
    /// - A mark that no font holds together with the letter before it, such as U+0332 after the
    ///   Devanagari letter ka, which TextKit draws from a second font.
    ///
    /// An image in text that TextKit lays out shows its alternative text, also with a renderer for
    /// images.
    ///
    /// The switch lets you compare the two engines. Set it before you create the first Markdown view
    /// or document, for example in your app's initializer.
    @_spi(TextEngine) @MainActor public static var laysOutTextWithCore: Bool {
        get { ReplyLayout.laysOutTextWithCoreByDefault }
        set { ReplyLayout.laysOutTextWithCoreByDefault = newValue }
    }

    /// Whether Markdown views created from now on draw their text with Metal.
    ///
    /// With Metal, a view draws its text from a glyph atlas once the shaders compile, a moment
    /// after the first view needs them. Views that exist keep the renderer they started with. The
    /// default is `false`.
    ///
    /// The view makes the choice for each paragraph, heading, quote, list item and table row. One
    /// that the core lays out draws in tiles when it draws an outline glyph of an emoji font, such
    /// as half of a flag. One that TextKit lays out still draws in tiles if any of the following
    /// is true:
    ///
    /// - Core Text draws an outline glyph of an emoji font in it, such as half of a flag.
    /// - It holds struck text in a font whose x-height is not positive.
    /// - It holds a directional embedding, override or isolate.
    /// - It holds a code span and a default-ignorable character, such as a zero-width space.
    /// - Core Text orders its right-to-left text differently from TextKit.
    /// - TextKit adds a hyphen at one of its line breaks.
    /// - It is longer than 2,048 UTF-16 code units and lays out on the main thread.
    ///
    /// Either one also draws in tiles when its ink reaches more than 64 points past a side of the
    /// view, as the swash of a script font can. Text on a card does not, because the card cuts
    /// its ink off.
    ///
    /// The built-in card of a code block or of a table at the top level of the reply draws with
    /// Metal, with its code or its cells, and draws in tiles while the reader scrolls it sideways.
    /// The whole card always draws in tiles if any of the following is true:
    ///
    /// - A part of its text near the screen draws in tiles by the list above.
    /// - Its content is wider than the card, and the card's background is not opaque. A table has
    ///   no background by default.
    /// - Its corners need an image of more than 262,144 pixels, as a tall card with a corner
    ///   radius of 60 points at 3x does.
    ///
    /// A whole view keeps its tiles at a display scale that is not a whole number, and when its
    /// width with 64 points on each side is more than 8,192 pixels.
    ///
    /// With ``MarkdownContentTransition/opacity``, a card that draws with Metal fades in as a whole
    /// when it is new. The rows and the lines of code that join it later appear at once.
    ///
    /// The switch lets you compare the two renderers. Set it before the first Markdown view
    /// appears, for example in your app's initializer.
    @_spi(TextEngine) @MainActor public static var drawsTextWithMetal: Bool {
        get { MarkdownSurfaceView.drawsTextWithMetalByDefault }
        set { MarkdownSurfaceView.drawsTextWithMetalByDefault = newValue }
    }
}

/// What a ``Markdown`` view shows.
private enum MarkdownContent {
    /// Text that the view parses and lays out with the style of its environment.
    case text(String, isComplete: Bool)

    /// A document that a host keeps, laid out with the document's theme.
    case document(MarkdownDocument)
}

/// The UIKit view that draws a ``Markdown`` view's text.
private struct MarkdownSurface: UIViewRepresentable {
    let content: MarkdownContent

    func makeCoordinator() -> MarkdownSurfaceCoordinator {
        MarkdownSurfaceCoordinator()
    }

    func makeUIView(context: Context) -> MarkdownSurfaceView {
        let view = MarkdownSurfaceView(frame: .zero)
        view.onOpenLink = { [weak coordinator = context.coordinator] destination in
            coordinator?.open(destination)
        }
        return view
    }

    func updateUIView(_ view: MarkdownSurfaceView, context: Context) {
        view.keepsVisibleContentInPlace = !context.environment.markdownDisablesScrollAdjustment
        let document = context.coordinator.update(content, environment: context.environment)
        view.setsReplyWidth = !context.coordinator.showsHostDocument
        if view.reply !== document.layout {
            view.reply = document.layout
        }
        view.setRendererEnvironment(Self.rendererEnvironment(from: context.environment))
        view.allowsTextSelection = context.environment.markdownAllowsTextSelection
        view.showsLinkPreviews = context.environment.markdownLinkPreviewBehavior == .enabled
        view.fadesNewContent = context.environment.markdownContentTransition.fadesNewContent
    }

    /// Returns the environment that the views of renderers read.
    ///
    /// Those views build the elements that VoiceOver finds in them once their environment says that
    /// an assistive technology is on. SwiftUI updates this view when one turns on only if the view
    /// reads that value.
    private static func rendererEnvironment(from values: EnvironmentValues) -> EnvironmentValues {
        var environment = values
        environment.accessibilityEnabled = values.accessibilityEnabled
        return environment
    }

    func sizeThatFits(
        _ proposal: ProposedViewSize,
        uiView: MarkdownSurfaceView,
        context: Context
    ) -> CGSize? {
        guard let width = proposal.width, width.isFinite, width > 0,
            let height = context.coordinator.height(forProposedWidth: width)
        else {
            return nil
        }
        let scale = max(1, context.environment.displayScale)
        return CGSize(width: width, height: (height * scale).rounded(.up) / scale)
    }
}

/// The reply of a ``Markdown`` view and the style it was laid out with.
@MainActor
private final class MarkdownSurfaceCoordinator {
    private(set) var document: ReplyDocument?
    private var inputs: MarkdownStyleInputs?
    private var style: SharedLayoutStyle?
    private var mathDelimiters = MarkdownMathDelimiters()
    private var openURL: OpenURLAction?

    /// The document that a host keeps and the view shows, or `nil` when the view owns its reply.
    private var hostDocument: MarkdownDocument?

    /// Whether the view shows a document that a host keeps, whose width the host sets.
    var showsHostDocument: Bool {
        hostDocument != nil
    }

    /// Returns the height of the reply at a width that SwiftUI proposes, or `nil` before the view
    /// shows content.
    ///
    /// A host's document keeps the width that the host gave it, so the view reports the
    /// document's height for every proposal and never lays the document out at another width.
    ///
    /// - Parameter width: The proposed width in points.
    /// - Returns: The height in points.
    func height(forProposedWidth width: CGFloat) -> CGFloat? {
        if let hostDocument {
            return hostDocument.height
        }
        return document?.layout.height(forProposedWidth: width)
    }

    /// Shows new content and returns the reply that holds it.
    func update(_ content: MarkdownContent, environment: EnvironmentValues) -> ReplyDocument {
        openURL = environment.openURL
        let document: ReplyDocument
        switch content {
        case .document(let hostDocument):
            self.hostDocument = hostDocument
            document = hostDocument.reply
            self.document = document
            inputs = nil
            style = nil
            document.layout.recentCodeColors = .shared
            document.layout.codeHighlighter = environment.markdownCodeHighlighter
            document.layout.codeBlockRenderers = environment.markdownCodeBlockRenderers
        case .text(let text, let isComplete):
            if hostDocument != nil {
                hostDocument = nil
                self.document = nil
            }
            document = update(text: text, isComplete: isComplete, environment: environment)
        }
        return document
    }

    /// Shows new text, after it lays the reply out again if the environment changed its style.
    ///
    /// A parser keeps its math delimiters for its whole life, so a new set starts a new reply.
    private func update(
        text: String,
        isComplete: Bool,
        environment: EnvironmentValues
    ) -> ReplyDocument {
        let inputs = MarkdownStyleInputs(environment)
        if environment.markdownMathDelimiters != mathDelimiters {
            mathDelimiters = environment.markdownMathDelimiters
            self.document = nil
        }
        let document: ReplyDocument
        if let current = self.document, inputs == self.inputs {
            document = current
        } else {
            self.inputs = inputs
            let theme = MarkdownTheme(inputs)
            if let current = self.document {
                if theme != style?.theme {
                    let style = SharedLayoutStyle.of(theme)
                    current.layout.setStyle(style.style)
                    self.style = style
                }
                document = current
            } else {
                let style = SharedLayoutStyle.of(theme)
                document = ReplyDocument(
                    width: 0,
                    style: style.style,
                    mathDelimiters: mathDelimiters
                )
                self.document = document
                self.style = style
            }
        }
        document.layout.recentCodeColors = .shared
        document.layout.recentBlockLayouts = .shared
        document.layout.codeHighlighter = environment.markdownCodeHighlighter
        document.layout.codeBlockRenderers = environment.markdownCodeBlockRenderers
        document.layout.setImageRenderer(environment.markdownImageRenderer)
        document.update(text: text, isComplete: isComplete)
        return document
    }

    func open(_ destination: String) {
        guard let url = URL(string: destination) else {
            return
        }
        openURL?(url)
    }
}
