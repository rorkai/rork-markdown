package import QuartzCore
import Synchronization
import UIKit

/// A layer that shows one strip of text that ``StripRenderer`` drew.
///
/// The layer shows the strip's surface as its contents, so Core Animation moves it with the views
/// beside it and nothing draws while it moves. It keeps the strip's runs only for
/// ``render(in:)``.
package final class StripLayer: CALayer {
    /// The strip that the layer shows, or `nil` before it shows one.
    private(set) var key: StripKey?

    /// The units and height of the strip that the layer shows, or `nil` before it shows one.
    private(set) var signature: StripSignature?

    /// The distance from the view's top to the strip's top, in points.
    private(set) var top: CGFloat = 0

    /// The IDs of the units that the shown strip draws, which name them across their layouts.
    private(set) var unitIDs: Set<ReplyUnitID> = []

    /// What ``render(in:)`` draws.
    ///
    /// The lock lets ``render(in:)`` read it on the thread that renders the layer tree while the
    /// main actor shows another strip.
    private let drawing: Mutex<Drawing>

    /// The strip's frame in the view, which is the layer's frame unless ``clipHeights`` cuts it.
    private var stripFrame: CGRect = .zero

    /// The heights of the view, in points from its top, outside which the layer shows nothing, or
    /// `nil` to show the whole strip.
    ///
    /// The layer cuts its frame to these heights and shows the matching part of the strip, so no
    /// pixel of the strip moves.
    var clipHeights: Range<CGFloat>? {
        didSet {
            if clipHeights != oldValue {
                updateFrame()
            }
        }
    }

    /// The strip that the layer shows and ``StripCache`` counts as shown, or `nil` for a copy
    /// that Core Animation makes.
    private var image: StripImage?

    package override init() {
        drawing = Mutex(Drawing())
        super.init()
        actions = [
            "bounds": NSNull(), "position": NSNull(), "contents": NSNull(),
            "contentsRect": NSNull(),
            "hidden": NSNull(),
        ]
    }

    package override init(layer: Any) {
        drawing = Mutex((layer as? StripLayer)?.drawing.withLock { $0 } ?? Drawing())
        super.init(layer: layer)
    }

    package required init?(coder: NSCoder) {
        nil
    }

    deinit {
        guard let image else {
            return
        }
        Task { @MainActor in
            StripCache.shared.noteStoppedShowing(image)
        }
    }

    /// Shows a strip.
    ///
    /// - Parameters:
    ///   - image: The strip.
    ///   - key: The strip's name in the cache.
    ///   - signature: The units and height that `image` draws.
    ///   - unitIDs: The IDs of the units that `image` draws.
    ///   - top: The distance from the view's top to the strip's top, in points.
    @MainActor
    func show(
        _ image: StripImage,
        key: StripKey,
        signature: StripSignature,
        unitIDs: Set<ReplyUnitID>,
        top: CGFloat
    ) {
        if self.image?.serial != image.serial {
            StripCache.shared.noteShowing(image)
            if let shown = self.image {
                StripCache.shared.noteStoppedShowing(shown)
            }
            self.image = image
        }
        contents = image.surface
        contentsScale = image.content.scale
        stripFrame = image.frame.offsetBy(dx: 0, dy: top)
        self.top = top
        updateFrame()
        self.key = key
        self.signature = signature
        self.unitIDs = unitIDs
        drawing.withLock { $0.content = image.content }
    }

    /// Moves the strip to another distance from the view's top, in points, without drawing it
    /// again.
    func move(toTop top: CGFloat) {
        guard top != self.top else {
            return
        }
        stripFrame.origin.y += top - self.top
        self.top = top
        updateFrame()
    }

    /// Sets the frame, the part of the strip that the layer shows, and the content's origin from
    /// the strip's frame and ``clipHeights``.
    private func updateFrame() {
        var shown = stripFrame
        if let clipHeights {
            let top = min(max(stripFrame.minY, clipHeights.lowerBound), stripFrame.maxY)
            shown.origin.y = top
            shown.size.height = max(min(stripFrame.maxY, clipHeights.upperBound), top) - top
        }
        frame = shown
        let offset = shown.minY - stripFrame.minY
        let origin = CGPoint(x: stripFrame.minX, y: offset)
        drawing.withLock { $0.contentOrigin = origin }
        guard stripFrame.height > 0 else {
            contentsRect = CGRect(x: 0, y: 0, width: 1, height: 1)
            return
        }
        contentsRect = CGRect(
            x: 0,
            y: offset / stripFrame.height,
            width: 1,
            height: shown.height / stripFrame.height
        )
    }

    /// Stops showing the strip and removes the layer from its superlayer.
    @MainActor
    func remove() {
        if let image {
            StripCache.shared.noteStoppedShowing(image)
        }
        image = nil
        drawing.withLock { $0.content = nil }
        key = nil
        signature = nil
        unitIDs = []
        contents = nil
        removeFromSuperlayer()
    }

    /// Draws the strip's text with Core Graphics into the context that a layer tree renders
    /// into.
    ///
    /// A snapshot through `render(in:)` then holds the same text as the strip, drawn by Core
    /// Graphics instead of copied from the strip's surface. A hidden layer draws nothing, as on
    /// screen.
    package override func render(in ctx: CGContext) {
        let current = drawing.withLock { $0 }
        guard !isHidden, let content = current.content else {
            return
        }
        ctx.saveGState()
        defer { ctx.restoreGState() }
        ctx.clip(to: bounds)
        ctx.translateBy(
            x: bounds.minX - current.contentOrigin.x,
            y: bounds.minY - current.contentOrigin.y
        )
        content.traits.performAsCurrent {
            GlyphRenderer.draw(content.runs, rectangles: content.rectangles, in: ctx)
        }
    }

    /// The strip content that the layer draws in ``render(in:)``.
    private struct Drawing: Sendable {
        /// The strip's runs and rectangles, or `nil` while the layer shows no strip.
        var content: StripContent?

        /// The point of the strip's content at the layer's top-left corner, from the view's left
        /// edge and the strip's top.
        var contentOrigin: CGPoint = .zero
    }
}
