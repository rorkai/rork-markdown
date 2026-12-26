import RorkMarkdown
import UIKit

/// A surface in a scroll view as tall as a window, with all of its text laid out, so that no
/// layout job changes the surface while a test runs.
@MainActor
struct HostedSurface {
    let window: UIWindow
    let scrollView: UIScrollView
    let document: ReplyDocument
    let surface: MarkdownSurfaceView

    /// Shows a reply in a surface.
    ///
    /// - Parameters:
    ///   - text: The reply's Markdown.
    ///   - style: The fonts, colors and spacing of the reply.
    ///   - isComplete: Whether the reply has all of its text, or more streams in later.
    ///   - mathDelimiters: The TeX delimiters that the parser reads as math.
    ///   - viewportHeight: The height of the scroll view that shows the surface, or `nil` for the
    ///     window's height.
    ///   - userInterfaceStyle: The window's appearance.
    ///   - jobs: Starts the reply's layout jobs, or `nil` to start each one at once.
    /// - Throws: The error from `makeWindow()` if UIKit does not create a window.
    init(
        text: String,
        style: LayoutStyle = TextSize.standard.style,
        isComplete: Bool = true,
        mathDelimiters: MarkdownMathDelimiters = [],
        viewportHeight: CGFloat? = nil,
        userInterfaceStyle: UIUserInterfaceStyle = .light,
        jobs: HeldJobs? = nil
    ) async throws {
        window = try makeWindow()
        window.overrideUserInterfaceStyle = userInterfaceStyle
        var viewport = window.bounds
        viewport.size.height = viewportHeight ?? viewport.height
        scrollView = UIScrollView(frame: viewport)
        window.addSubview(scrollView)
        window.isHidden = false
        document =
            if let jobs {
                ReplyDocument(
                    width: LayoutSample.width,
                    style: style,
                    mathDelimiters: mathDelimiters,
                    schedule: jobs.schedule
                )
            } else {
                ReplyDocument(
                    width: LayoutSample.width,
                    style: style,
                    mathDelimiters: mathDelimiters
                )
            }
        document.update(text: text, isComplete: isComplete)
        await document.layout.laidOut()
        surface = MarkdownSurfaceView(frame: scrollView.bounds)
        surface.reply = document.layout
        scrollView.addSubview(surface)
        surface.layoutIfNeeded()
        fitContent()
        layOut()
    }

    /// Lays the surface out and commits the frame that shows it.
    func layOut() {
        surface.layoutIfNeeded()
        CATransaction.flush()
    }

    /// Gives the surface the height of the reply, and the scroll view the size of the surface.
    func fitContent() {
        surface.frame.size.height = document.layout.height
        scrollView.contentSize = surface.frame.size
    }

    /// Replaces the text of the reply, waits until it is laid out and shows it.
    func update(text: String, isComplete: Bool) async {
        document.update(text: text, isComplete: isComplete)
        await document.layout.laidOut()
        layOut()
        fitContent()
        layOut()
    }

    /// The tiles that draw the text outside the cards.
    ///
    /// They are the sublayers of the surface's layer apart from the first, which holds the block
    /// backgrounds, and the layers of subviews.
    var tiles: [CALayer] {
        (surface.layer.sublayers ?? []).dropFirst().filter { !($0.delegate is UIView) }
    }

    /// Returns the RGBA pixels, premultiplied and from the top row down, that `render(in:)` of
    /// the surface's layer draws at the display scale.
    func renderedPixels() -> [UInt8] {
        layerPixels(of: surface)
    }

    /// Returns the RGBA components, premultiplied, of the pixel that `render(in:)` of the
    /// surface's layer draws at a point.
    func pixel(at point: CGPoint) -> [UInt8] {
        let scale = surface.traitCollection.displayScale
        let width = Int(surface.bounds.width * scale)
        let start = (Int(point.y * scale) * width + Int(point.x * scale)) * 4
        return Array(renderedPixels()[start..<start + 4])
    }
}

/// Returns the number of pixels that differ by more than two levels in some channel.
func differentPixels(_ drawn: [UInt8], _ expected: [UInt8]) -> Int {
    stride(from: 0, to: min(drawn.count, expected.count), by: 4).count { start in
        (start..<start + 4).contains { abs(Int(drawn[$0]) - Int(expected[$0])) > 2 }
    }
}

/// Returns the RGBA pixels, premultiplied and from the top row down, that `render(in:)` of a
/// surface's layer draws at the display scale.
@MainActor
func layerPixels(of surface: MarkdownSurfaceView) -> [UInt8] {
    let scale = surface.traitCollection.displayScale
    let width = Int(surface.bounds.width * scale)
    let height = Int(surface.bounds.height * scale)
    var pixels = [UInt8](repeating: 0, count: width * height * 4)
    pixels.withUnsafeMutableBytes { buffer in
        guard
            let context = CGContext(
                data: buffer.baseAddress,
                width: width,
                height: height,
                bitsPerComponent: 8,
                bytesPerRow: width * 4,
                space: CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB(),
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
            )
        else {
            return
        }
        context.translateBy(x: 0, y: CGFloat(height))
        context.scaleBy(x: scale, y: -scale)
        surface.layer.render(in: context)
    }
    return pixels
}

/// Returns the cards that a surface shows, which are the shown subviews of
/// its subviews in a reply without views of renderers.
@MainActor
func cards(of surface: MarkdownSurfaceView) -> [UIView] {
    surface.subviews.flatMap(\.subviews).filter { !$0.isHidden }
}
