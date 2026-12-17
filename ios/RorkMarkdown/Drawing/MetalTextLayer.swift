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
    private static var applicationObservers: [any NSObjectProtocol] = []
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
        evictAtlasOnLowMemoryAndBackground(atlas)
        return (glyphRenderer, commandQueue)
    }

    /// Evicts the atlas down to its budgets when the system warns that memory is low and when
    /// the app moves to the background.
    ///
    /// Both observers deliver their notifications on the main operation queue, so the callback
    /// runs on the main actor.
    private static func evictAtlasOnLowMemoryAndBackground(_ atlas: GlyphAtlas) {
        for name in [
            UIApplication.didReceiveMemoryWarningNotification,
            UIApplication.didEnterBackgroundNotification,
        ] {
            let observer = NotificationCenter.default.addObserver(
                forName: name,
                object: nil,
                queue: .main
            ) { _ in
                MainActor.assumeIsolated {
                    atlas.evictToBudget()
                }
            }
            applicationObservers.append(observer)
        }
    }
}

/// A layer that draws glyph runs and rectangles with Metal.
///
/// The layer draws in ``display()``, which Core Animation calls while it commits a transaction
/// after ``setContent(_:rectangles:traits:)`` or ``setFrame(_:scale:)`` marks the layer as
/// needing display. An idle layer draws nothing. Each frame draws all of its content into a new
/// drawable, because a drawable does not keep the pixels of an earlier frame.
///
/// The layer presents each drawable with the Core Animation transaction, so its text usually
/// reaches the screen in the same frame as the views beside it. On an iPhone, Core Animation
/// sometimes showed a drawable one refresh after the other changes of its transaction, even when
/// its GPU work had finished (2026-12-17). A new frame, new content and the layer's
/// first appearance take effect in the transaction that presents a drawable for them. If no
/// drawable is available, the layer keeps its frame and its last drawable until it next draws.
/// The layer presents at most one drawable in a transaction, because Core Animation keeps the
/// first and drops the rest. If Core Animation displays the layer again in the same
/// transaction, the layer draws its new frame and content in the next one. The layer marks each
/// present in the transaction, and a value that a nested transaction stores is gone when that
/// transaction commits. A caller can draw the layer inside such a transaction with
/// ``displayIfNeeded()``, and the layer cannot tell when that drawable commits. So the next
/// time Core Animation displays the layer in a commit, the layer draws in the commit after it
/// instead, and until then the layer does not go into the pool.
///
/// When a transaction moves or shows the layer, the layer waits until the GPU finishes the
/// drawable before it presents it. The render server does not wait for that work, and on an
/// iPhone it showed the earlier drawable at the new frame for one refresh (2026-12-17).
/// Otherwise the layer waits only until its command buffer is scheduled. The layers of a
/// transaction wait for completion ``gpuWaitTimeout`` at most in total, and then present their
/// drawables anyway. That deadline covers only the wait for completion. Taking the next drawable
/// can wait up to a second when all of the layer's drawables are in use, and the wait until a
/// command buffer is scheduled has no deadline. The layer renders each drawable in the
/// transaction that presents it. On an iPhone, a drawable rendered in an earlier transaction and
/// presented later reached the screen one refresh after its frame, even when its GPU work had
/// finished long before (2026-12-17).
///
/// If the layer's size changes and its earlier drawable is still on screen, Core Animation shows
/// that drawable unscaled at the layer's top left. Core Animation names that corner bottom left,
/// because its bottom is the edge where y is least.
///
/// The layer keeps three drawables, because with two, waiting for the next drawable blocked the
/// main thread in the drawing prototype.
///
/// A layer that leaves the screen goes back to a small pool with ``addReusableLayer(_:)``, and
/// ``dequeueReusableLayer(height:)`` takes it out again with its drawables, so a view that
/// comes on screen rarely creates a layer. A layer in the pool presents a transparent drawable
/// and leaves the pool only after the GPU finishes it, so a late first drawable in its next view
/// shows a blank instead of the earlier view's text.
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

    /// The longest time that the layers wait for the GPU in one Core Animation transaction, which
    /// is one refresh at 60 Hz.
    ///
    /// The first layer that waits in a transaction starts the time, and every later layer in that
    /// transaction stops waiting at the same deadline.
    package static let gpuWaitTimeout = DispatchTimeInterval.microseconds(16_667)

    /// The number of times since the app started that a layer stopped waiting for its command
    /// buffer to complete, because the transaction's wait reached ``gpuWaitTimeout``.
    @MainActor package private(set) static var gpuWaitTimeoutCount = 0

    private static let gpuWaitDeadlineKey = "MetalTextLayer GPU wait deadline"

    @MainActor private static var reusableLayers: [MetalTextLayer] = []
    private static let reusableLayerLimit = 2

    /// The renderer, which only the main actor touches, or `nil` in a copy that Core Animation
    /// makes to animate the layer.
    private let state: MainActorState?

    /// The content that the layer last drew, and the frame and content that wait for its next
    /// drawable.
    ///
    /// The lock lets ``render(in:)`` read them on the thread that renders the layer tree.
    private let drawing: Mutex<Drawing>

    /// Creates a layer that draws with a renderer and sends its frames to a command queue.
    ///
    /// - Parameters:
    ///   - glyphRenderer: The renderer, which must draw into `bgra8Unorm` with one sample.
    ///   - commandQueue: The queue of the renderer's device.
    @MainActor
    package init(glyphRenderer: GlyphRenderer, commandQueue: any MTLCommandQueue) {
        let state = MainActorState(glyphRenderer: glyphRenderer, commandQueue: commandQueue)
        self.state = state
        drawing = Mutex(Drawing())
        super.init()
        state.layer = self
        isHidden = true
        device = commandQueue.device
        pixelFormat = .bgra8Unorm
        framebufferOnly = true
        isOpaque = false
        contentsGravity = .bottomLeft
        maximumDrawableCount = 3
        presentsWithTransaction = true
        needsDisplayOnBoundsChange = false
        Self.creationCount += 1
    }

    /// Creates a copy that Core Animation shows while it animates the layer.
    ///
    /// The copy never draws with Metal. It keeps the content that the layer last drew, so
    /// ``render(in:)`` of the copy draws that text. If new content waits for the layer's next
    /// drawable, ``render(in:)`` of the layer draws that content instead.
    package override init(layer: Any) {
        state = nil
        let content = (layer as? MetalTextLayer)?.drawing.withLock { $0.content }
        drawing = Mutex(Drawing(content: content ?? Content()))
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

    /// The number of transparent drawables that the layer presented when it went into the pool.
    @MainActor package var clearCount: Int {
        state?.clearCount ?? 0
    }

    /// The frame that the layer takes when it presents its next drawable, which is ``frame`` if
    /// no new frame waits.
    @MainActor package var targetFrame: CGRect {
        drawing.withLock { $0.pendingFrame?.frame } ?? frame
    }

    /// Whether a new frame or new content waits for the layer's next drawable.
    ///
    /// They keep waiting if the layer got no drawable when it last drew, so a view that sees this
    /// sets them again in its next layout pass.
    @MainActor package var waitsForDrawable: Bool {
        drawing.withLock { $0.pendingFrame != nil || $0.pendingContent != nil }
    }

    /// Returns a layer from the pool, preferring one whose height is `height`, or a new layer.
    ///
    /// A layer of the same height keeps the size of its drawables if its width and scale stay
    /// the same too. A layer stays in the pool while it waits for its transparent drawable, and in
    /// the transaction that presents it, because Core Animation would drop the first drawable that
    /// the layer draws for its new view. It also stays until the GPU finishes that drawable.
    /// Otherwise, if the first drawable for the new view missed the transaction's wait for the
    /// GPU, the layer would show the earlier view's text at its new frame. A layer whose clear
    /// failed on the GPU leaves the pool.
    ///
    /// - Parameter height: The height in points that the layer will have.
    /// - Returns: A layer without content, or `nil` until ``SharedGlyphRenderer`` is ready.
    @MainActor
    package static func dequeueReusableLayer(height: CGFloat) -> MetalTextLayer? {
        guard let renderer = SharedGlyphRenderer.renderer else {
            return nil
        }
        reusableLayers.removeAll { $0.state?.clearCommandBuffer?.status == .error }
        let available = reusableLayers.indices.filter {
            reusableLayers[$0].state?.isReusable ?? false
        }
        let index =
            available.first { reusableLayers[$0].bounds.height == height }
            ?? available.last
        if let index {
            let layer = reusableLayers.remove(at: index)
            layer.state?.clearCommandBuffer = nil
            return layer
        }
        return MetalTextLayer(
            glyphRenderer: renderer.glyphRenderer,
            commandQueue: renderer.commandQueue
        )
    }

    /// Removes a layer from its superlayer, drops its content, hides it until it presents a
    /// drawable again and keeps it for ``dequeueReusableLayer(height:)`` if the pool has room.
    ///
    /// A layer that goes into the pool with content presents a transparent drawable in a later
    /// turn of the main actor. A drawable that reaches the screen a refresh after its transaction
    /// then leaves the layer blank for that refresh, rather than showing the text of the view that
    /// used the layer before. On an iPhone, a drawable that a hidden or detached layer presented
    /// became the layer's content although its presented handler reported that it was never
    /// shown (2026-12-17). If the layer gets no drawable for the clear, it leaves the pool. A layer
    /// that drew from ``displayIfNeeded()`` and that Core Animation has not displayed in a commit
    /// since stays out of the pool, because its clear could present in the commit of that draw.
    @MainActor
    package static func addReusableLayer(_ layer: MetalTextLayer) {
        layer.removeFromSuperlayer()
        layer.drawing.withLock { $0 = Drawing() }
        layer.isHidden = true
        guard reusableLayers.count < reusableLayerLimit,
            layer.state?.presentedOutsideCommit == false
        else {
            return
        }
        reusableLayers.append(layer)
        layer.state?.scheduleClear()
    }

    /// Presents now the transparent drawables that layers in the pool wait for, instead of in a
    /// later turn of the main actor, and waits until the GPU finishes them.
    ///
    /// Call this outside any transaction that you began, so that the mark of each present lasts
    /// until Core Animation commits it. If a layer already presented a drawable in the current
    /// transaction, its clear still waits for a later turn, so commit that transaction first.
    @MainActor
    package static func clearReusableLayers() {
        for layer in reusableLayers {
            layer.state?.clear()
            layer.state?.clearCommandBuffer?.waitUntilCompleted()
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

    /// Returns the time when the layers stop waiting for the GPU in the current transaction.
    @MainActor
    private static func gpuWaitDeadline() -> DispatchTime {
        if let nanoseconds = CATransaction.value(forKey: gpuWaitDeadlineKey) as? UInt64 {
            return DispatchTime(uptimeNanoseconds: nanoseconds)
        }
        let deadline = DispatchTime.now() + gpuWaitTimeout
        CATransaction.setValue(deadline.uptimeNanoseconds, forKey: gpuWaitDeadlineKey)
        return deadline
    }

    /// Sets the frame and scale that the layer takes in the transaction that presents its next
    /// drawable, and resizes its drawables if their size in pixels changes.
    ///
    /// Until that transaction, ``frame`` and ``contentsScale`` keep the values of the drawable on
    /// screen.
    ///
    /// - Parameters:
    ///   - frame: The frame in the superlayer's coordinates.
    ///   - scale: The number of pixels in a point, which must be a whole number.
    @MainActor
    package func setFrame(_ frame: CGRect, scale: CGFloat) {
        guard let state else {
            return
        }
        if frame != self.frame || scale != contentsScale {
            drawing.withLock { $0.pendingFrame = (frame, scale) }
            setNeedsDisplay()
        } else {
            drawing.withLock { $0.pendingFrame = nil }
        }
        let size = CGSize(
            width: min((frame.width * scale).rounded(), Self.maximumPixelSide),
            height: min((frame.height * scale).rounded(), Self.maximumPixelSide)
        )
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

    /// Sets what the layer draws from its next drawable on and marks it as needing display.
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
        let content = Content(runs: runs, rectangles: rectangles, traits: traits)
        drawing.withLock { $0.pendingContent = content }
        setNeedsDisplay()
    }

    /// Draws the text of the layer's next drawable with Core Graphics into the context that a
    /// layer tree renders into.
    ///
    /// Core Animation cannot read a Metal layer's drawables when it renders a layer tree into a
    /// context, so without this method a snapshot through `render(in:)` would hold none of the
    /// text. The method draws the newest content, even before the layer draws it, so a snapshot
    /// after a layout pass shows the text of that pass. The drawing clips to the layer's bounds,
    /// as the drawable does. If a new frame waits, the drawing moves to that frame and clips to
    /// it instead. A snapshot of the superlayer then shows the
    /// text where the next drawable puts it, and a context that covers only the layer's bounds
    /// can miss the text.
    package override func render(in ctx: CGContext) {
        let (content, pendingFrame) = drawing.withLock {
            ($0.pendingContent ?? $0.content, $0.pendingFrame?.frame)
        }
        ctx.saveGState()
        defer { ctx.restoreGState() }
        let area = pendingFrame.map(area(at:)) ?? bounds
        ctx.clip(to: area)
        ctx.translateBy(x: area.minX - bounds.minX, y: area.minY - bounds.minY)
        content.traits.performAsCurrent {
            GlyphRenderer.draw(content.runs, rectangles: content.rectangles, in: ctx)
        }
    }

    /// Returns the area in the layer's current coordinates that the layer covers once its frame
    /// becomes `frame`.
    ///
    /// ``frame`` is the box around the transformed bounds. Setting it gives the bounds the size
    /// whose transformed box has the frame's size, and moves the layer so that the box starts at
    /// the frame's origin. The method finds the same size and position. If no size fits, as for
    /// a turn of 45 degrees, it keeps the current size.
    ///
    /// - Parameter frame: The frame in the superlayer's coordinates.
    /// - Returns: The area, which is the bounds if `frame` is the current frame.
    private func area(at frame: CGRect) -> CGRect {
        let transform = affineTransform()
        let size = boundsSize(forFrameSize: frame.size, transform: transform) ?? bounds.size
        let currentFrame = self.frame
        let currentBoxOrigin = boxOrigin(ofBoundsSize: bounds.size, transform: transform)
        let boxOrigin = boxOrigin(ofBoundsSize: size, transform: transform)
        let move = CGSize(
            width: frame.minX - currentFrame.minX - (boxOrigin.x - currentBoxOrigin.x),
            height: frame.minY - currentFrame.minY - (boxOrigin.y - currentBoxOrigin.y)
        ).applying(transform.inverted())
        return CGRect(
            x: bounds.minX + anchorPoint.x * (bounds.width - size.width) + move.width,
            y: bounds.minY + anchorPoint.y * (bounds.height - size.height) + move.height,
            width: size.width,
            height: size.height
        )
    }

    /// Returns the bounds size whose box after the transform has the given size, or `nil` if no
    /// size has.
    private func boundsSize(
        forFrameSize frameSize: CGSize,
        transform: CGAffineTransform
    ) -> CGSize? {
        let (a, b, c, d) = (abs(transform.a), abs(transform.b), abs(transform.c), abs(transform.d))
        let determinant = a * d - b * c
        guard abs(determinant) > 1e-9 else {
            return nil
        }
        return CGSize(
            width: max(0, (d * frameSize.width - c * frameSize.height) / determinant),
            height: max(0, (a * frameSize.height - b * frameSize.width) / determinant)
        )
    }

    /// Returns the origin of the box around bounds of the given size after the transform,
    /// relative to the layer's position.
    private func boxOrigin(ofBoundsSize size: CGSize, transform: CGAffineTransform) -> CGPoint {
        let rect = CGRect(
            x: -anchorPoint.x * size.width,
            y: -anchorPoint.y * size.height,
            width: size.width,
            height: size.height
        )
        var linear = transform
        linear.tx = 0
        linear.ty = 0
        return rect.applying(linear).origin
    }

    /// Draws the content into the next drawable and presents it with the transaction.
    ///
    /// The command buffer is scheduled before the drawable presents, as presenting with the
    /// transaction requires. If the transaction moves or shows the layer, the command buffer has
    /// also completed by then, unless the transaction's wait for the GPU reached
    /// ``gpuWaitTimeout``.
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

    /// Draws now if the layer needs display, unless it presented a drawable that Core Animation
    /// has not committed yet.
    ///
    /// A caller can call this method inside a transaction of its own, such as before it renders
    /// a snapshot. The mark of a drawable presented there is gone when that transaction commits,
    /// and a second drawable could then present in the same commit, which Core Animation drops.
    /// So if this call presents a drawable, the next time Core Animation displays the layer in a
    /// commit, the layer leaves the frame and content that wait for the following commit. Until
    /// that display, the layer stays out of the pool, and a second call presents nothing.
    /// ``render(in:)`` still draws the frame and content that wait. Core Animation calls ``display()`` itself while it commits. In a scroll and a
    /// stream in the benchmark app on the simulator, it displayed the layer 92 times and never
    /// called this method (2026-12-17).
    ///
    /// If the layer needs display, call this method on the main thread, as ``display()``
    /// requires.
    package override func displayIfNeeded() {
        guard let state, needsDisplay() else {
            super.displayIfNeeded()
            return
        }
        MainActor.assumeIsolated {
            state.drawsOutsideCommit = true
        }
        super.displayIfNeeded()
        MainActor.assumeIsolated {
            state.drawsOutsideCommit = false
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

    private struct Drawing: Sendable {
        /// The content that the layer last drew.
        var content = Content()

        /// The frame in the superlayer's coordinates and the scale that the layer takes when it
        /// presents its next drawable, or `nil` if they stay.
        var pendingFrame: (frame: CGRect, scale: CGFloat)?

        /// The content of the next drawable, or `nil` if it stays.
        var pendingContent: Content?
    }

    /// The renderer that draws a layer and the size of its drawables.
    @MainActor
    private final class MainActorState {
        weak var layer: MetalTextLayer?
        let glyphRenderer: GlyphRenderer
        let commandQueue: any MTLCommandQueue
        var pixelSize = CGSize.zero
        lazy var presentedKey = "MetalTextLayer \(ObjectIdentifier(self)) presented"
        var drawCount = 0
        var clearCount = 0

        /// Whether the last drawable that the layer presented has content.
        var presentsContent = false

        /// Whether the layer waits in the pool for the transparent drawable of ``clear()``.
        var needsClear = false

        /// The command buffer of the layer's last clear while the layer is in the pool.
        var clearCommandBuffer: (any MTLCommandBuffer)?

        /// Whether the layer can leave the pool, because its clear ran, the GPU finished that
        /// clear, and the layer presented no drawable in the current transaction.
        var isReusable: Bool {
            !needsClear && !presentedInTransaction
                && (clearCommandBuffer.map { $0.status == .completed } ?? true)
        }

        /// Whether ``draw()`` runs because a caller called ``displayIfNeeded()``.
        var drawsOutsideCommit = false

        /// Whether the layer presented a drawable from ``displayIfNeeded()`` and Core Animation has
        /// not displayed the layer in a commit since.
        var presentedOutsideCommit = false

        /// Whether the layer presented a drawable in the current transaction.
        var presentedInTransaction: Bool {
            CATransaction.value(forKey: presentedKey) != nil
        }

        init(glyphRenderer: GlyphRenderer, commandQueue: any MTLCommandQueue) {
            self.glyphRenderer = glyphRenderer
            self.commandQueue = commandQueue
        }

        func draw() {
            guard let layer, pixelSize.width > 0, pixelSize.height > 0 else {
                return
            }
            if presentedOutsideCommit || presentedInTransaction {
                if presentedOutsideCommit, !drawsOutsideCommit {
                    presentedOutsideCommit = false
                    CATransaction.setValue(true, forKey: presentedKey)
                }
                Task { [weak layer] in
                    guard let layer, layer.waitsForDrawable else {
                        return
                    }
                    layer.setNeedsDisplay()
                }
                return
            }
            guard let drawable = layer.nextDrawable(),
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
            let pendingFrame = layer.drawing.withLock { $0.pendingFrame }
            let movesOrShowsLayer = layer.isHidden || pendingFrame != nil
            if let pendingFrame {
                layer.frame = pendingFrame.frame
                layer.contentsScale = pendingFrame.scale
            }
            let content = layer.drawing.withLock { drawing in
                drawing.content = drawing.pendingContent ?? drawing.content
                drawing.pendingContent = nil
                drawing.pendingFrame = nil
                return drawing.content
            }
            layer.isHidden = false
            let scale = layer.contentsScale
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
                    turn: SpareTimeQueue.main.currentTurn,
                    renderCommandEncoder: encoder
                )
            }
            encoder.endEncoding()
            let completion = DispatchSemaphore(value: 0)
            if movesOrShowsLayer {
                commandBuffer.addCompletedHandler { @Sendable _ in
                    completion.signal()
                }
            }
            commandBuffer.commit()
            if movesOrShowsLayer,
                completion.wait(timeout: MetalTextLayer.gpuWaitDeadline()) == .timedOut
            {
                MetalTextLayer.gpuWaitTimeoutCount += 1
            }
            commandBuffer.waitUntilScheduled()
            drawable.present()
            CATransaction.setValue(true, forKey: presentedKey)
            presentedOutsideCommit = drawsOutsideCommit
            presentsContent = true
            drawCount += 1
        }

        /// Marks a layer that went into the pool with content to clear in a later turn of the main
        /// actor.
        ///
        /// The caller can have a transaction of its own open, and a value that a nested
        /// transaction stores is gone when that transaction commits. In a later turn only the
        /// root transaction is open, so the mark of the clear's present lasts until Core Animation
        /// commits it (2026-12-17).
        func scheduleClear() {
            guard presentsContent else {
                return
            }
            needsClear = true
            Task { [weak self] in
                self?.clear()
            }
        }

        /// Presents a transparent drawable, or removes the layer from the pool if it gets none.
        ///
        /// If the layer already presented in this transaction, the clear waits for the next one,
        /// because Core Animation would drop a second drawable.
        func clear() {
            guard needsClear, let layer else {
                return
            }
            guard !presentedInTransaction else {
                Task { [weak self] in
                    self?.clear()
                }
                return
            }
            needsClear = false
            guard pixelSize.width > 0, pixelSize.height > 0,
                let drawable = layer.nextDrawable(),
                let commandBuffer = commandQueue.makeCommandBuffer()
            else {
                MetalTextLayer.reusableLayers.removeAll { $0 === layer }
                return
            }
            let pass = MTLRenderPassDescriptor()
            pass.colorAttachments[0].texture = drawable.texture
            pass.colorAttachments[0].loadAction = .clear
            pass.colorAttachments[0].clearColor = MTLClearColor(red: 0, green: 0, blue: 0, alpha: 0)
            pass.colorAttachments[0].storeAction = .store
            guard let encoder = commandBuffer.makeRenderCommandEncoder(descriptor: pass) else {
                MetalTextLayer.reusableLayers.removeAll { $0 === layer }
                return
            }
            encoder.endEncoding()
            commandBuffer.commit()
            clearCommandBuffer = commandBuffer
            commandBuffer.waitUntilScheduled()
            drawable.present()
            CATransaction.setValue(true, forKey: presentedKey)
            presentsContent = false
            clearCount += 1
        }
    }
}
