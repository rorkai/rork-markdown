package import QuartzCore
import UIKit

/// A layer that shows one strip of text that ``StripRenderer`` drew.
///
/// The layer shows the strip's surface as its contents, so Core Animation moves it with the views
/// beside it and nothing draws while it moves. It keeps the strip's runs only for
/// ``render(in:)``.
package final class StripLayer: CALayer {
    /// The units and height of the strip that the layer shows, or `nil` before it shows one.
    private(set) var signature: StripSignature?

    private var content: StripContent?
    private var contentOriginX: CGFloat = 0

    /// The strip that the layer shows and ``StripCache`` counts as shown, or `nil` for a copy
    /// that Core Animation makes.
    private var image: StripImage?

    package override init() {
        super.init()
        actions = [
            "bounds": NSNull(), "position": NSNull(), "contents": NSNull(), "hidden": NSNull(),
        ]
    }

    package override init(layer: Any) {
        super.init(layer: layer)
        if let layer = layer as? StripLayer {
            signature = layer.signature
            content = layer.content
            contentOriginX = layer.contentOriginX
        }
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
    ///   - signature: The units and height that `image` draws.
    ///   - top: The distance from the view's top to the strip's top, in points.
    @MainActor
    func show(_ image: StripImage, signature: StripSignature, top: CGFloat) {
        if self.image?.serial != image.serial {
            StripCache.shared.noteShowing(image)
            if let shown = self.image {
                StripCache.shared.noteStoppedShowing(shown)
            }
            self.image = image
        }
        contents = image.surface
        contentsScale = image.content.scale
        frame = image.frame.offsetBy(dx: 0, dy: top)
        self.signature = signature
        content = image.content
        contentOriginX = image.frame.minX
    }

    /// Stops showing the strip and removes the layer from its superlayer.
    @MainActor
    func remove() {
        if let image {
            StripCache.shared.noteStoppedShowing(image)
        }
        image = nil
        content = nil
        signature = nil
        contents = nil
        removeFromSuperlayer()
    }

    /// Draws the strip's text with Core Graphics into the context that a layer tree renders
    /// into.
    ///
    /// A snapshot through `render(in:)` then holds the same text as the strip, drawn by Core
    /// Graphics instead of copied from the strip's surface.
    package override func render(in ctx: CGContext) {
        guard let content else {
            return
        }
        ctx.saveGState()
        defer { ctx.restoreGState() }
        ctx.clip(to: bounds)
        ctx.translateBy(x: bounds.minX - contentOriginX, y: bounds.minY)
        content.traits.performAsCurrent {
            GlyphRenderer.draw(content.runs, rectangles: content.rectangles, in: ctx)
        }
    }
}
