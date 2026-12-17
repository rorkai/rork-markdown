package import Metal
package import QuartzCore
import Synchronization
package import UIKit

/// The glyph renderer that every ``MetalTextLayer`` shares, and the queue its frames go to.
///
/// Creating the renderer compiles its shaders, so it starts when a view first needs it and is
/// ready later. A device without Metal never gets a renderer, and its views keep drawing tiles.
@MainActor
package enum SharedGlyphRenderer {
    /// The renderer and its command queue, or `nil` until the shaders compile.
    package private(set) static var renderer:
        (glyphRenderer: GlyphRenderer, commandQueue: any MTLCommandQueue)?

    private static var waitingCalls: [@MainActor () -> Void] = []
    private static var isLoading = false
    private static var isUnavailable = false

    /// The most bytes of glyph bitmaps that wait for the atlas outside it.
    private static let bitmapCostLimit = 4 << 20

    /// Calls a closure once the renderer is ready, and starts creating it if nothing has.
    ///
    /// If the renderer is ready, the closure runs before this method returns. If the device has
    /// no Metal or the shaders do not compile, the closure never runs.
    ///
    /// - Parameter body: The closure to call on the main actor.
    package static func load(then body: @escaping @MainActor () -> Void) {
        guard renderer == nil else {
            body()
            return
        }
        guard !isUnavailable else {
            return
        }
        waitingCalls.append(body)
        guard !isLoading else {
            return
        }
        isLoading = true
        Task {
            renderer = await makeRenderer()
            isLoading = false
            isUnavailable = renderer == nil
            let calls = waitingCalls
            waitingCalls = []
            if renderer != nil {
                for call in calls {
                    call()
                }
            }
        }
    }

    private static func makeRenderer() async -> (GlyphRenderer, any MTLCommandQueue)? {
        guard let device = MTLCreateSystemDefaultDevice(),
            let commandQueue = device.makeCommandQueue()
        else {
            return nil
        }
        let fontInstances = FontInstances()
        let atlas = GlyphAtlas(
            device: device,
            cache: GlyphBitmapCache(fontInstances: fontInstances, totalCostLimit: bitmapCostLimit)
        )
        guard
            let glyphRenderer = try? await GlyphRenderer(
                device: device,
                colorPixelFormat: .bgra8Unorm,
                sampleCount: 1,
                atlas: atlas,
                fontInstances: fontInstances
            )
        else {
            return nil
        }
        return (glyphRenderer, commandQueue)
    }
}

/// A layer that draws glyph runs and rectangles with Metal.
///
/// The layer draws in ``display()``, which Core Animation calls at most once in each transaction
/// and only after ``setContent(_:rectangles:traits:)`` or a new size marks the layer as needing
/// display. An idle layer draws nothing. Each frame draws all of its content into a new
/// drawable, because a drawable does not keep the pixels of an earlier frame.
///
/// The layer presents each drawable with the Core Animation transaction, so its text reaches the
/// screen in the same frame as the views beside it. It keeps three drawables, because with two,
/// waiting for the next drawable blocked the main thread in the drawing prototype.
///
/// A layer that leaves the screen goes back to a small pool with ``addReusableLayer(_:)``, and
/// ``dequeueReusableLayer(height:)`` takes it out again with its drawables, so a view that
/// comes on screen rarely creates a layer.
package final class MetalTextLayer: CAMetalLayer {
    /// The step in points that ``height(covering:)`` rounds a height up to.
    ///
    /// A layer whose height is rounded keeps the size of its drawables while the area that it
    /// covers grows a little, such as a short document that streams in.
    package static let heightStep: CGFloat = 256

    /// The longest side in pixels of a drawable, which is the largest texture that Metal creates
    /// on an iPhone.
    package static let maximumPixelSide: CGFloat = 16_384

    /// The number of layers created since the app started.
    @MainActor package private(set) static var creationCount = 0

    /// The number of times the drawables of an existing layer changed size since the app started.
    @MainActor package private(set) static var drawableResizeCount = 0

    @MainActor private static var reusableLayers: [MetalTextLayer] = []
    private static let reusableLayerLimit = 2

    /// The renderer, which only the main actor touches, or `nil` in a copy that Core Animation
    /// makes to animate the layer.
    private let state: MainActorState?

    /// The runs, rectangles and traits that the layer draws.
    ///
    /// The lock lets ``render(in:)`` read them on the thread that renders the layer tree.
    private let content: Mutex<Content>

    /// Creates a layer that draws with a renderer and sends its frames to a command queue.
    ///
    /// - Parameters:
    ///   - glyphRenderer: The renderer, which must draw into `bgra8Unorm` with one sample.
    ///   - commandQueue: The queue of the renderer's device.
    @MainActor
    package init(glyphRenderer: GlyphRenderer, commandQueue: any MTLCommandQueue) {
        let state = MainActorState(glyphRenderer: glyphRenderer, commandQueue: commandQueue)
        self.state = state
        content = Mutex(Content())
        super.init()
        state.layer = self
        device = commandQueue.device
        pixelFormat = .bgra8Unorm
        framebufferOnly = true
        isOpaque = false
        maximumDrawableCount = 3
        presentsWithTransaction = true
        needsDisplayOnBoundsChange = false
        Self.creationCount += 1
    }

    /// Creates a copy that Core Animation shows while it animates the layer.
    ///
    /// The copy never draws with Metal. It keeps the content that the layer had, so
    /// ``render(in:)`` of the copy draws the same text.
    package override init(layer: Any) {
        state = nil
        content = Mutex((layer as? MetalTextLayer)?.content.withLock { $0 } ?? Content())
        super.init(layer: layer)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        fatalError("MetalTextLayer is created in code only.")
    }

    /// The number of frames that the layer drew.
    @MainActor package var drawCount: Int {
        state?.drawCount ?? 0
    }

    /// Returns a layer from the pool, preferring one whose height is `height`, or a new layer.
    ///
    /// A layer of the same height keeps the size of its drawables if its width and scale stay
    /// the same too.
    ///
    /// - Parameter height: The height in points that the layer will have.
    /// - Returns: A layer without content, or `nil` until ``SharedGlyphRenderer`` is ready.
    @MainActor
    package static func dequeueReusableLayer(height: CGFloat) -> MetalTextLayer? {
        guard let renderer = SharedGlyphRenderer.renderer else {
            return nil
        }
        let index =
            reusableLayers.firstIndex { $0.bounds.height == height }
            ?? reusableLayers.indices.last
        if let index {
            return reusableLayers.remove(at: index)
        }
        return MetalTextLayer(
            glyphRenderer: renderer.glyphRenderer,
            commandQueue: renderer.commandQueue
        )
    }

    /// Removes a layer from its superlayer, drops its content and keeps it for
    /// ``dequeueReusableLayer(height:)`` if the pool has room.
    ///
    /// The shared atlas stops counting the layer's drawables in its color budget.
    @MainActor
    package static func addReusableLayer(_ layer: MetalTextLayer) {
        layer.state?.noteDrawablesRemoved()
        layer.removeFromSuperlayer()
        layer.content.withLock { $0 = Content() }
        if reusableLayers.count < reusableLayerLimit {
            reusableLayers.append(layer)
        }
    }

    /// Returns the height of a layer that covers an area of the given height.
    ///
    /// Compare the result with ``maximumSide(scale:)`` before you give a layer that height.
    ///
    /// - Parameter height: The height in points of the area.
    /// - Returns: `height` rounded up to a multiple of ``heightStep``.
    package static func height(covering height: CGFloat) -> CGFloat {
        (height / heightStep).rounded(.up) * heightStep
    }

    /// Returns the largest width or height that a layer can draw at a scale.
    ///
    /// - Parameter scale: The number of pixels in a point.
    /// - Returns: A whole number of points that is at most ``maximumPixelSide`` pixels.
    package static func maximumSide(scale: CGFloat) -> CGFloat {
        (maximumPixelSide / scale).rounded(.down)
    }

    /// Sets the layer's frame and scale, and resizes its drawables if their size in pixels
    /// changes.
    ///
    /// The shared atlas counts the size of the layer's drawables in its color budget.
    ///
    /// - Parameters:
    ///   - frame: The frame in the superlayer's coordinates.
    ///   - scale: The number of pixels in a point, which must be a whole number.
    @MainActor
    package func setFrame(_ frame: CGRect, scale: CGFloat) {
        guard let state else {
            return
        }
        if self.frame != frame {
            self.frame = frame
        }
        if contentsScale != scale {
            contentsScale = scale
        }
        let size = CGSize(
            width: min((frame.width * scale).rounded(), Self.maximumPixelSide),
            height: min((frame.height * scale).rounded(), Self.maximumPixelSide)
        )
        state.noteDrawableSize(size)
        guard size != state.pixelSize else {
            return
        }
        if state.pixelSize != .zero {
            Self.drawableResizeCount += 1
        }
        state.pixelSize = size
        drawableSize = size
        setNeedsDisplay()
    }

    /// Sets what the layer draws and marks it as needing display.
    ///
    /// - Parameters:
    ///   - runs: The glyph runs, in points from the layer's top left.
    ///   - rectangles: The backgrounds and rules, in the same coordinates.
    ///   - traits: The traits that dynamic colors resolve with.
    @MainActor
    package func setContent(
        _ runs: [GlyphRun],
        rectangles: [TextRectangle],
        traits: UITraitCollection
    ) {
        content.withLock { $0 = Content(runs: runs, rectangles: rectangles, traits: traits) }
        setNeedsDisplay()
    }

    /// Draws the content with Core Graphics into the context that a layer tree renders into.
    ///
    /// Core Animation cannot read a Metal layer's drawables when it renders a layer tree into a
    /// context, so without this method a snapshot through `render(in:)` would hold none of the
    /// text. The drawing clips to the layer's bounds, as the drawable does.
    package override func render(in ctx: CGContext) {
        let content = content.withLock { $0 }
        ctx.saveGState()
        defer { ctx.restoreGState() }
        ctx.clip(to: bounds)
        content.traits.performAsCurrent {
            GlyphRenderer.draw(content.runs, rectangles: content.rectangles, in: ctx)
        }
    }

    /// Draws the content into the next drawable and presents it with the transaction.
    ///
    /// The command buffer is scheduled before the drawable presents, as presenting with the
    /// transaction requires.
    ///
    /// Core Animation calls this method while it commits the transaction that marked the layer
    /// as needing display. Only main-actor methods mark it, and the layer lives in a view's layer
    /// tree, which UIKit commits on the main thread, so the call runs on the main actor.
    package override func display() {
        let state = state
        MainActor.assumeIsolated {
            state?.draw()
        }
    }

    /// Returns no action for any change, so the layer never animates its frame or contents.
    package override func action(forKey event: String) -> (any CAAction)? {
        nil
    }

    private struct Content: Sendable {
        var runs: [GlyphRun] = []
        var rectangles: [TextRectangle] = []
        var traits = UITraitCollection()
    }

    /// The renderer that draws a layer and the size of its drawables.
    @MainActor
    private final class MainActorState {
        weak var layer: MetalTextLayer?
        let glyphRenderer: GlyphRenderer
        let commandQueue: any MTLCommandQueue
        var pixelSize = CGSize.zero
        var drawCount = 0

        init(glyphRenderer: GlyphRenderer, commandQueue: any MTLCommandQueue) {
            self.glyphRenderer = glyphRenderer
            self.commandQueue = commandQueue
        }

        isolated deinit {
            noteDrawablesRemoved()
        }

        /// Tells the shared atlas the size of the layer's drawables, so its color budget covers
        /// the glyphs of every layer on screen.
        func noteDrawableSize(_ size: CGSize) {
            guard let width = Int(exactly: size.width), let height = Int(exactly: size.height)
            else {
                noteDrawablesRemoved()
                return
            }
            glyphRenderer.atlas.noteDrawableSize(
                width: width,
                height: height,
                of: ObjectIdentifier(self)
            )
        }

        /// Tells the shared atlas that the layer no longer draws.
        func noteDrawablesRemoved() {
            glyphRenderer.atlas.noteDrawablesRemoved(of: ObjectIdentifier(self))
        }

        func draw() {
            guard let layer, pixelSize.width > 0, pixelSize.height > 0,
                let drawable = layer.nextDrawable(),
                let commandBuffer = commandQueue.makeCommandBuffer()
            else {
                return
            }
            let pass = MTLRenderPassDescriptor()
            pass.colorAttachments[0].texture = drawable.texture
            pass.colorAttachments[0].loadAction = .clear
            pass.colorAttachments[0].clearColor = MTLClearColor(red: 0, green: 0, blue: 0, alpha: 0)
            pass.colorAttachments[0].storeAction = .store
            guard let encoder = commandBuffer.makeRenderCommandEncoder(descriptor: pass) else {
                return
            }
            let scale = layer.contentsScale
            let content = layer.content.withLock { $0 }
            content.traits.performAsCurrent {
                glyphRenderer.render(
                    content.runs,
                    rectangles: content.rectangles,
                    viewportSize: CGSize(
                        width: pixelSize.width / scale,
                        height: pixelSize.height / scale
                    ),
                    scale: scale,
                    commandBuffer: commandBuffer,
                    renderCommandEncoder: encoder
                )
            }
            encoder.endEncoding()
            commandBuffer.commit()
            commandBuffer.waitUntilScheduled()
            drawable.present()
            drawCount += 1
        }
    }
}
