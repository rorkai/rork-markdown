import Testing
import UIKit

@testable import RorkMarkdown

/// A surface in a window that shows a growing document with a clock of its own.
@MainActor
private final class FadingDocument {
    let jobs = HeldJobs()
    let document: DocumentStorage
    let surface: MarkdownSurfaceView
    let window: UIWindow
    private var now: CFTimeInterval = 1_000_000_000

    init() throws {
        jobs.isHolding = false
        document = DocumentStorage(
            width: LayoutSample.width,
            style: TextSize.standard.style,
            schedule: jobs.schedule
        )
        window = try makeWindow()
        surface = MarkdownSurfaceView(frame: window.bounds)
        surface.currentTime = { [unowned self] in now }
        surface.fadesNewContent = true
        surface.layout = document.layout
        window.addSubview(surface)
    }

    func show(_ text: String, isComplete: Bool = false) async {
        document.update(text: text, isComplete: isComplete)
        await waitForLayout()
    }

    func waitForLayout() async {
        await document.layout.waitForLayout()
        layoutSurface()
    }

    func layoutSurface() {
        surface.setNeedsLayout()
        surface.layoutIfNeeded()
    }

    /// Lets every fade end.
    func wait() {
        now += 1
    }

    /// The number of layers that still fade in.
    func fades(in view: MarkdownSurfaceView? = nil) -> Int {
        func count(_ layer: CALayer) -> Int {
            let layers = (layer.sublayers ?? []) + [layer.mask].compactMap(\.self)
            return layers.reduce(fades(layer) ? 1 : 0) { $0 + count($1) }
        }
        return count((view ?? surface).layer)
    }

    /// The number of views in the surface that still fade in as a whole.
    func fadingViews() -> Int {
        func count(_ view: UIView) -> Int {
            view.subviews.reduce(fades(view.layer) ? 1 : 0) { $0 + count($1) }
        }
        return count(surface)
    }

    private func fades(_ layer: CALayer) -> Bool {
        (layer.animationKeys() ?? []).compactMap(layer.animation(forKey:)).contains { fade in
            (fade as? CABasicAnimation)?.keyPath == "opacity"
                && fade.beginTime + fade.duration > now
        }
    }
}

@MainActor
@Test("Only what a document gains on screen while it streams fades in")
func onlyGainedContentFadesIn() async throws {
    let document = try FadingDocument()
    await document.show("The period of [one")
    #expect(document.fades() == 0, "The first text of a document faded in.")
    await document.show("The period of [one swing](https://example.com)")
    #expect(document.fades() > 0)

    let other = MarkdownSurfaceView(frame: document.window.bounds)
    other.fadesNewContent = true
    other.setsDocumentWidth = false
    other.layout = document.document.layout
    document.window.addSubview(other)
    other.layoutIfNeeded()
    #expect(document.fades(in: other) == 0, "Text faded in for a second view of the document.")
    other.removeFromSuperview()

    document.wait()
    document.surface.frame.size.width = 200
    await document.waitForLayout()
    #expect(document.fades() == 0, "Text faded in again at a new width.")
    document.surface.removeFromSuperview()
    document.document.update(
        text: "The period of [one swing](https://example.com) grows",
        isComplete: false
    )
    document.window.addSubview(document.surface)
    await document.waitForLayout()
    #expect(document.fades() == 0, "Text that arrived off screen faded in.")
    await document.show("The period of [one swing](https://example.com) grows with its length")
    #expect(document.fades() > 0)
    await document.show("Another document", isComplete: true)
    #expect(document.fades() == 0, "Another document in the same view faded in.")
}

/// Draws code blocks in views that show each line as it arrives.
private struct LineCountRenderer: MarkdownCodeBlockUIViewRepresentable {
    func drawsBlocks(in language: String?) -> Bool {
        true
    }

    func makeUIView(language: String?) -> UIView {
        UIView(frame: CGRect(x: 0, y: 0, width: 100, height: 10))
    }

    func append(_ code: String, to view: UIView) {
        view.frame.size.height += 40
    }
}

@MainActor
@Test("Text above a view that shows first and an image that waits for its address still fade in")
func waitingContentFadesIn() async throws {
    let document = try FadingDocument()
    document.document.layout.codeBlockRenderers = [CodeBlockRenderer(LineCountRenderer())]
    document.document.layout.setImageRenderer(ImageRenderer(BoxRenderer()))
    await document.show("The period")
    document.wait()

    document.jobs.isHolding = true
    document.document.update(
        text: "The period of a swing\n\n```\nlet width = 1\n",
        isComplete: false
    )
    document.layoutSurface()
    #expect(document.fadingViews() > 0, "The view of the code block appeared at once.")
    document.wait()
    document.jobs.isHolding = false
    document.jobs.startNext()
    await document.waitForLayout()
    #expect(document.fades() > 0, "The text above the code block appeared at once.")
    document.wait()

    let code = "The period of a swing\n\n```\nlet width = 1\n```\n\n"
    await document.show(code + "!")
    await document.show(code + "![Swing](https://exam")
    document.wait()
    await document.show(code + "![Swing](https://example.com/swing.png)")
    #expect(document.fadingViews() > 0, "The image appeared at once.")
}
