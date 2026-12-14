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
/// The parser reads block structure, such as headings, lists and code blocks, and the inline
/// syntax of CommonMark, such as emphasis, links and code spans. The view does not load images
/// yet, so an image shows its alternative text.
///
/// Unlike `Text`, a line is never shorter than the natural height of its fonts, whatever line
/// height the environment asks for. A smaller line height leaves the natural height, so the
/// glyphs of one line never reach into the next.
///
/// The view takes the width it is offered and the height its text needs. A reply that lays out
/// within a few milliseconds has its exact height in its first frame. A longer one lays out
/// what is on screen first and estimates the rest, then swaps in the exact heights at once.
///
/// If a scroll view encloses the view and shows the end of its content, it keeps showing the end
/// as the reply grows, until the reader scrolls. Otherwise the view scrolls it by the distance
/// that a change moves the text at the top of the visible area, so the text the reader sees stays
/// where it is.
public struct Markdown: View {
    private let text: String
    private let isComplete: Bool

    /// Creates a view that shows Markdown text.
    ///
    /// - Parameters:
    ///   - text: The whole text so far.
    ///   - isComplete: Whether the text is final. While it is `false`, the parser can hold back
    ///     the end of the text, where later text may change what the syntax means. Pass `true`
    ///     once the text stops growing, and the view shows what a parse of the whole text gives.
    public init(_ text: String, isComplete: Bool = true) {
        self.text = text
        self.isComplete = isComplete
    }

    /// The view that draws the text.
    public var body: some View {
        MarkdownSurface(text: text, isComplete: isComplete)
    }
}

/// The UIKit view that draws a ``Markdown`` view's text.
private struct MarkdownSurface: UIViewRepresentable {
    let text: String
    let isComplete: Bool

    func makeCoordinator() -> MarkdownSurfaceCoordinator {
        MarkdownSurfaceCoordinator()
    }

    func makeUIView(context: Context) -> MarkdownSurfaceView {
        let view = MarkdownSurfaceView(frame: .zero)
        view.keepsVisibleContentInPlace = true
        view.onOpenLink = { [weak coordinator = context.coordinator] destination in
            coordinator?.open(destination)
        }
        return view
    }

    func updateUIView(_ view: MarkdownSurfaceView, context: Context) {
        let (document, updatesRendererViews) = context.coordinator.update(
            text: text,
            isComplete: isComplete,
            environment: context.environment
        )
        if view.reply !== document.layout {
            view.reply = document.layout
        }
        view.setRendererEnvironment(context.environment, updatesShownViews: updatesRendererViews)
        view.allowsTextSelection = context.environment.markdownAllowsTextSelection
    }

    func sizeThatFits(
        _ proposal: ProposedViewSize,
        uiView: MarkdownSurfaceView,
        context: Context
    ) -> CGSize? {
        guard let width = proposal.width, width.isFinite, width > 0,
            let layout = context.coordinator.document?.layout
        else {
            return nil
        }
        let height = layout.height(forProposedWidth: width)
        let scale = max(1, context.environment.displayScale)
        return CGSize(width: width, height: (height * scale).rounded(.up) / scale)
    }
}

/// The reply of a ``Markdown`` view and the style it was laid out with.
@MainActor
private final class MarkdownSurfaceCoordinator {
    private(set) var document: ReplyDocument?
    private var inputs: MarkdownStyleInputs?
    private var colorScheme: ColorScheme?
    private var colorSchemeContrast: ColorSchemeContrast?
    private var theme: MarkdownTheme?
    private var openURL: OpenURLAction?

    /// Shows new text, after it lays the reply out again if the environment changed its style.
    ///
    /// - Returns: The reply, and whether the views of renderers on screen should read the new
    ///   environment. They should if the text and its completion stayed the same, or if the
    ///   style or the color scheme changed.
    func update(
        text: String,
        isComplete: Bool,
        environment: EnvironmentValues
    ) -> (document: ReplyDocument, updatesRendererViews: Bool) {
        openURL = environment.openURL
        let inputs = MarkdownStyleInputs(environment)
        let looksChanged =
            inputs != self.inputs || environment.colorScheme != colorScheme
            || environment.colorSchemeContrast != colorSchemeContrast
        colorScheme = environment.colorScheme
        colorSchemeContrast = environment.colorSchemeContrast
        let document: ReplyDocument
        if let current = self.document, inputs == self.inputs {
            document = current
        } else {
            self.inputs = inputs
            let theme = MarkdownTheme(inputs)
            if let current = self.document {
                if theme != self.theme {
                    current.layout.setStyle(theme.layoutStyle())
                }
                document = current
            } else {
                document = ReplyDocument(width: 0, style: theme.layoutStyle())
                self.document = document
            }
            self.theme = theme
        }
        document.layout.codeHighlighter = environment.markdownCodeHighlighter
        document.layout.codeBlockRenderers = environment.markdownCodeBlockRenderers
        let changed = document.update(text: text, isComplete: isComplete)
        return (document, !changed || looksChanged)
    }

    func open(_ destination: String) {
        guard let url = URL(string: destination) else {
            return
        }
        openURL?(url)
    }
}
