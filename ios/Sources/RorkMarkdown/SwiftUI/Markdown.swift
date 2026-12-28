public import SwiftUI
import UIKit

/// A view that shows Markdown text, whether it is finished or still being written.
///
/// Pass the whole text each time it grows, with `isComplete` set to `false` until it stops. If the
/// new text starts with the text before it and that text was not complete, the view parses and lays
/// out only what it adds. Any other text replaces the old one and is parsed from the start. To tell
/// the two apart, the view compares the bytes of the previous text, which takes about 6 µs for a
/// document of 300 KB on a Mac with an M5 Max.
///
/// New text that only checks or unchecks tasks, such as `- [ ] Milk` that becomes `- [x] Milk`, is
/// parsed again too, but it does not replace the document. The blocks that it does not change stay
/// where they are, with the reader's selection in them. The view shows the old text until the new
/// one is ready, also if the text is long. To let the reader check tasks, use
/// ``SwiftUICore/View/markdownTaskAction(_:)``.
///
/// ```swift
/// Markdown(note.text, isComplete: note.isComplete)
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
/// [Showing Math](doc:ShowingMath) lists the commands that it reads and the formulas that show
/// their source.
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
/// The view takes the width it is offered and the height its text needs. A document that lays out
/// within a few milliseconds has its exact height in its first frame. A longer one lays out what is
/// on screen first and estimates the rest, then swaps in the exact heights at once.
///
/// If text of 40 KB or more replaces the text before it, as when an app opens a saved note, the
/// view parses it away from the main thread. Until the parse ends, the view is as tall as an
/// estimate from the width and the lines of the text. The blocks keep that height when they arrive,
/// unless the spacing between them alone is taller, until their exact heights replace it. If the
/// view was on screen during the parse, the blocks that start around its visible area then lay out
/// away from the main thread as well, and the view draws the text once they have. A block that
/// starts further up lays out its visible part on the main thread.
///
/// If your app has the whole text before the view appears, lay it out ahead with
/// ``prepareForDisplay(_:width:environment:)``. The view then has its exact height from its first
/// frame.
///
/// If a scroll view encloses the view and shows the end of its content, it keeps showing the end
/// as the text grows, until the reader scrolls. Otherwise the view scrolls it by the distance
/// that a change moves the text at the top of the visible area, so the text the reader sees stays
/// where it is. A `UITableView` sets its content offset itself, so there the view only keeps
/// showing the end, and only once the reader or the app has scrolled to it. If your app sets the
/// content offset itself, choose what it leaves to the view with
/// ``SwiftUICore/View/markdownScrollAdjustment(_:)``.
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

    /// Lays out a finished document away from the main thread, so that a view that shows it next
    /// has its exact height in its first frame.
    ///
    /// Call it before the document comes on screen, such as before you push the page that shows it.
    /// The function returns once every height is exact and code blocks have their colors. A code
    /// block of more than 16,384 UTF-16 code units has its exact height too, but gets its colors
    /// only after a view shows it. The next `Markdown` view with the same text takes the finished
    /// layout.
    ///
    /// ```swift
    /// struct ArticleRow: View {
    ///     let article: Article
    ///     let width: CGFloat
    ///     @Binding var path: [Article]
    ///     @Environment(\.self) private var environment
    ///
    ///     var body: some View {
    ///         Button(article.title) {
    ///             Task {
    ///                 await Markdown.prepareForDisplay(
    ///                     article.text,
    ///                     width: width,
    ///                     environment: environment
    ///                 )
    ///                 path.append(article)
    ///             }
    ///         }
    ///     }
    /// }
    /// ```
    ///
    /// The view takes the layout only if it is exactly as wide as `width` and has the same font,
    /// styles, math delimiters, highlighter and image renderer. Read `environment` in a view under
    /// the modifiers that you put on your Markdown, because it carries all of these. A view that
    /// differs in any of them lays out the text itself, as it does without this call.
    ///
    /// The layout waits at most 5 seconds until a view on the screen shows it. All waiting
    /// documents together take at most 32 MB, which is enough for about 350 KB of text, and the
    /// oldest ones go first. A single document that needs more than that is not kept. A memory
    /// warning drops them all. If the task is canceled, the work stops and no layout is kept.
    ///
    /// The call does not help with a document that still grows, because a view whose `isComplete`
    /// is `false` does not take the layout. It also leaves out what a ``MarkdownCodeBlockRenderer``
    /// draws, because SwiftUI can measure that only on the main thread.
    ///
    /// - Parameters:
    ///   - text: The whole text.
    ///   - width: The width in points that the view will have.
    ///   - environment: The environment that the view will have.
    public static func prepareForDisplay(
        _ text: String,
        width: CGFloat,
        environment: EnvironmentValues
    ) async {
        if let prepared = await preparedText(text, width: width, environment: environment) {
            RecentBlockLayouts.shared.keep(prepared)
        }
    }

    /// Lays a text out as ``prepareForDisplay(_:width:environment:)`` does, but does not keep it for a
    /// view.
    ///
    /// - Returns: The document, or `nil` if the task was canceled.
    static func preparedText(
        _ text: String,
        width: CGFloat,
        environment: EnvironmentValues
    ) async -> RecentBlockLayouts.PreparedText? {
        let style = SharedLayoutStyle.of(MarkdownTheme(MarkdownStyleInputs(environment)))
        let layout = DocumentLayout(width: width, style: style.style, pause: { _ in })
        layout.recentCodeColors = .shared
        layout.highlightsLongCode = false
        layout.codeHighlighter = environment.markdownCodeHighlighter
        layout.setImageRenderer(environment.imageRenderer)
        return await DocumentStorage.prepare(
            text,
            mathDelimiters: environment.markdownMathDelimiters,
            in: layout,
            style: style
        )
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
        let scrollAdjustment = context.environment.markdownScrollAdjustment
        view.leavesEndToHost = scrollAdjustment.leavesEndToHost
        view.keepsVisibleContentInPlace = scrollAdjustment.keepsScrollPosition
        let document = context.coordinator.update(content, environment: context.environment)
        view.setsDocumentWidth = !context.coordinator.showsHostDocument
        if view.layout !== document.layout {
            view.layout = document.layout
        }
        view.setRendererEnvironment(Self.rendererEnvironment(from: context.environment))
        view.allowsTextSelection = context.environment.markdownAllowsTextSelection
        view.editMenu = context.environment.markdownEditMenu
        view.taskResponder = context.environment.markdownTaskAction.map {
            TaskResponder(document: document, taskAction: $0)
        }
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
        uiView.keepHeightsOffScreenDuringWidthAnimation()
        guard let width = proposal.width, width.isFinite, width > 0,
            let height = context.coordinator.height(forProposedWidth: width)
        else {
            return nil
        }
        let scale = max(1, context.environment.displayScale)
        return CGSize(width: width, height: (height * scale).rounded(.up) / scale)
    }
}

/// The document of a ``Markdown`` view and the style it was laid out with.
@MainActor
private final class MarkdownSurfaceCoordinator {
    private(set) var document: DocumentStorage?
    private var inputs: MarkdownStyleInputs?
    private var style: SharedLayoutStyle?
    private var mathDelimiters = MarkdownMathDelimiters()
    private var openURL: OpenURLAction?

    /// The document that a host keeps and the view shows, or `nil` when the view owns its document.
    private var hostDocument: MarkdownDocument?

    /// Whether the view shows a document that a host keeps, whose width the host sets.
    var showsHostDocument: Bool {
        hostDocument != nil
    }

    /// Returns the height of the document at a width that SwiftUI proposes, or `nil` before the
    /// view shows content.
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

    /// Shows new content and returns the document that holds it.
    func update(_ content: MarkdownContent, environment: EnvironmentValues) -> DocumentStorage {
        openURL = environment.openURL
        let document: DocumentStorage
        switch content {
        case .document(let hostDocument):
            self.hostDocument = hostDocument
            document = hostDocument.storage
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

    /// Shows new text, after it lays the document out again if the environment changed its style.
    ///
    /// A parser keeps its math delimiters for its whole life, so a new set starts a new document.
    private func update(
        text: String,
        isComplete: Bool,
        environment: EnvironmentValues
    ) -> DocumentStorage {
        let inputs = MarkdownStyleInputs(environment)
        if environment.markdownMathDelimiters != mathDelimiters {
            mathDelimiters = environment.markdownMathDelimiters
            self.document = nil
        }
        let document: DocumentStorage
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
                document = DocumentStorage(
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
        document.layout.setImageRenderer(environment.imageRenderer)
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
