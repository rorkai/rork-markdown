package import CoreText
package import Metal
import Synchronization
package import UIKit

/// Glyphs of one font in one color, placed in the coordinates of the area a renderer draws.
package struct GlyphRun: Sendable {
    /// The font that draws the glyphs.
    package var font: UIFont

    /// The glyphs' indexes in `font`.
    package var glyphs: [CGGlyph]

    /// Each glyph's origin on its baseline, in points from the top left of the drawn area.
    package var positions: [CGPoint]

    /// The origin on the baseline of the line that holds the run, in points from the top left of
    /// the drawn area.
    ///
    /// TextKit draws each line from this point, and Core Graphics moves a color glyph's image to
    /// a whole number of pixels from the point that it draws from, so the image keeps the
    /// fraction of a pixel that lies between this point and the pixel grid. Drawn at a baseline
    /// that lies off the grid, the image covers one more row of pixels than the same image
    /// placed on the grid (iOS 27.2 simulator, 2026-12-19).
    package var lineOrigin: CGPoint

    /// The color of outline glyphs.
    ///
    /// The renderer clamps each component to sRGB, as a Core Graphics context in sRGB does. A
    /// color without RGB components, such as a pattern color, draws outline glyphs in black with
    /// the color's alpha. Color glyphs draw opaque whatever the color's alpha, because Core Text
    /// and TextKit draw an emoji's image opaque in text whose color is translucent, such as
    /// `secondaryLabel` (iOS 27.2 simulator, 2026-12-19).
    package var color: UIColor

    /// Creates a run.
    ///
    /// - Parameters:
    ///   - font: The font that draws the glyphs.
    ///   - glyphs: The glyphs' indexes in `font`.
    ///   - positions: One origin for each glyph, in points from the top left of the drawn area.
    ///   - lineOrigin: The origin of the run's line on its baseline, in the same coordinates. The
    ///     top left of the drawn area, the default, puts color images on whole pixels.
    ///   - color: The color of outline glyphs.
    package init(
        font: UIFont,
        glyphs: [CGGlyph],
        positions: [CGPoint],
        lineOrigin: CGPoint = .zero,
        color: UIColor
    ) {
        self.font = font
        self.glyphs = glyphs
        self.positions = positions
        self.lineOrigin = lineOrigin
        self.color = color
    }

    /// Returns the run moved by a distance in points, with its glyphs and its line's origin.
    package func offsetBy(dx: CGFloat, dy: CGFloat) -> GlyphRun {
        var run = self
        run.positions = positions.map { CGPoint(x: $0.x + dx, y: $0.y + dy) }
        run.lineOrigin = CGPoint(x: lineOrigin.x + dx, y: lineOrigin.y + dy)
        return run
    }

    /// Returns the run without the glyphs that draw nothing within a range of x, or `nil` if no
    /// glyph remains.
    ///
    /// The font's bounding box bounds the ink of each glyph around its origin. A run whose font
    /// gives no bounding box keeps every glyph.
    package func trimmingGlyphs(outside columns: Range<CGFloat>) -> GlyphRun? {
        let box = CTFontGetBoundingBox(font as CTFont)
        guard box.minX.isFinite, box.maxX.isFinite, box.minX <= box.maxX else {
            return self
        }
        let origins = columns.lowerBound - box.maxX..<columns.upperBound - box.minX
        let kept = positions.indices.filter { origins.contains(positions[$0].x) }
        guard !kept.isEmpty else {
            return nil
        }
        guard kept.count < positions.count else {
            return self
        }
        var run = self
        run.glyphs = kept.map { glyphs[$0] }
        run.positions = kept.map { positions[$0] }
        return run
    }
}

/// A rectangle that a renderer fills, or draws a list item's marker in, with glyph runs.
package struct TextRectangle: Equatable, Sendable {
    /// What a rectangle stands for, which decides what it draws and whether it draws below or
    /// above the glyphs.
    package enum Kind: Hashable, Sendable {
        /// The background of some text, such as inline code, which draws below the glyphs.
        ///
        /// Its left and right edges move left to whole pixels, as TextKit draws a background.
        case background

        /// A rule, such as the one beside a quote, which draws above the glyphs.
        case rule

        /// A strikethrough, which draws above the glyphs.
        case strikethrough

        /// A part of an underline, which draws above the glyphs.
        case underline

        /// The box of an unchecked task list item, which draws above the glyphs as an outline one
        /// point wide just inside the rectangle, with rounded corners.
        case uncheckedTaskBox(cornerRadius: CGFloat)

        /// The box of a checked task list item, which draws above the glyphs as the rectangle
        /// filled, with rounded corners.
        case checkedTaskBox(cornerRadius: CGFloat)

        /// The check mark of a checked task list item, which draws above the item's box and
        /// inside the box's rectangle.
        case checkMark

        /// The bullet of a list item, which draws above the glyphs and inside the rectangle.
        case bullet(Bullet)
    }

    /// What the rectangle draws.
    package var kind: Kind

    /// The rectangle in points from the top left of the drawn area.
    package var frame: CGRect

    /// The color that the rectangle draws in, which the renderer clamps to sRGB like a run's
    /// color.
    package var color: UIColor

    /// Creates a rectangle.
    ///
    /// - Parameters:
    ///   - kind: What the rectangle draws.
    ///   - frame: The rectangle in points from the top left of the drawn area.
    ///   - color: The color that the rectangle draws in.
    package init(kind: Kind, frame: CGRect, color: UIColor) {
        self.kind = kind
        self.frame = frame
        self.color = color
    }
}

extension TextRectangle.Kind {
    /// Draws a task box, a check mark or a bullet into a rectangle with Core Graphics, as a block's
    /// tiles draw it, and draws nothing for a rectangle that only fills.
    ///
    /// A corner radius larger than half the rectangle's width draws as half its width. The check
    /// mark is an eighth of the box's width wide, and at least 1.5 points, with round caps and
    /// joins. A bullet fills the rectangle, and the hole of a circle leaves
    /// ``Bullet/circleCoverage`` of the circle's area.
    ///
    /// - Parameters:
    ///   - frame: The rectangle, in the context's user space.
    ///   - color: The color to draw in.
    ///   - context: The context to draw into, with its y axis pointing down. Its graphics state is
    ///     the same after the call.
    package func drawMarker(in frame: CGRect, color: CGColor, context: CGContext) {
        context.saveGState()
        defer { context.restoreGState() }
        switch self {
        case .background, .rule, .strikethrough, .underline:
            return
        case .uncheckedTaskBox(let cornerRadius):
            let radius = min(cornerRadius, frame.width / 2)
            context.addPath(
                CGPath(
                    roundedRect: frame.insetBy(dx: 0.5, dy: 0.5),
                    cornerWidth: radius,
                    cornerHeight: radius,
                    transform: nil
                )
            )
            context.setStrokeColor(color)
            context.setLineWidth(1)
            context.strokePath()
        case .checkedTaskBox(let cornerRadius):
            let radius = min(cornerRadius, frame.width / 2)
            context.addPath(
                CGPath(
                    roundedRect: frame,
                    cornerWidth: radius,
                    cornerHeight: radius,
                    transform: nil
                )
            )
            context.setFillColor(color)
            context.fillPath()
        case .checkMark:
            let check = CGMutablePath()
            check.move(to: CGPoint(x: frame.minX + frame.width * 0.27, y: frame.midY))
            check.addLine(
                to: CGPoint(x: frame.minX + frame.width * 0.44, y: frame.maxY - frame.height * 0.29)
            )
            check.addLine(
                to: CGPoint(x: frame.maxX - frame.width * 0.25, y: frame.minY + frame.height * 0.3)
            )
            context.addPath(check)
            context.setStrokeColor(color)
            context.setLineWidth(max(1.5, frame.width / 8))
            context.setLineCap(.round)
            context.setLineJoin(.round)
            context.strokePath()
        case .bullet(.disc):
            context.setFillColor(color)
            context.fillEllipse(in: frame)
        case .bullet(.circle):
            let line = frame.width * (1 - (1 - Bullet.circleCoverage).squareRoot()) / 2
            context.setStrokeColor(color)
            context.setLineWidth(line)
            context.strokeEllipse(in: frame.insetBy(dx: line / 2, dy: line / 2))
        case .bullet(.square):
            context.setFillColor(color)
            context.fill(frame)
        }
    }
}

/// A mask that limits what a render draws to the coverage in one channel of an image.
///
/// The image stretches over the frame as a resizable image with cap insets does, as
/// ``GlyphShaders/source`` describes.
package struct GlyphMask {
    /// The frame that the mask covers, in points from the top left of the color attachment, with
    /// its edges on whole pixels.
    package var frame: CGRect

    /// The image, whose channels each hold a coverage.
    package var image: any MTLTexture

    /// The channel of ``image`` that holds the coverage, from 0 for red to 3 for alpha.
    package var channel: Int

    /// Creates a mask.
    ///
    /// - Parameters:
    ///   - frame: The frame that the mask covers, in points from the top left of the color
    ///     attachment, with its edges on whole pixels.
    ///   - image: The image, whose channels each hold a coverage.
    ///   - channel: The channel of `image` that holds the coverage, from 0 for red to 3 for alpha.
    package init(frame: CGRect, image: any MTLTexture, channel: Int) {
        self.frame = frame
        self.image = image
        self.channel = channel
    }

    /// The mask as the shaders read it.
    fileprivate struct Bytes {
        var frame: SIMD4<Float>
        var size: SIMD2<UInt32>
        var channel: UInt32

        init(_ mask: GlyphMask, scale: CGFloat) {
            frame = SIMD4(
                Float((mask.frame.minX * scale).rounded()),
                Float((mask.frame.minY * scale).rounded()),
                Float((mask.frame.maxX * scale).rounded()),
                Float((mask.frame.maxY * scale).rounded())
            )
            size = SIMD2(UInt32(mask.image.width), UInt32(mask.image.height))
            channel = UInt32(mask.channel)
        }
    }
}

/// Draws glyph runs and rectangles with Metal from a glyph atlas.
///
/// The renderer draws backgrounds first, then glyphs in the order of their runs, then every other
/// rectangle in the order of the array. It makes one draw call for each stretch of quads that
/// sample up to four atlas pages, and one for each stretch of filled rectangles. Task boxes, check
/// marks and bullets draw as coverage from the atlas, in their rectangle's color. Each call to
/// ``render(_:rectangles:mask:viewportSize:scale:commandBuffer:turn:renderCommandEncoder:)`` is one
/// frame of the atlas.
/// The command buffer keeps the renderer, the pages the frame samples and its vertex buffer alive
/// until the GPU completes it. Create one renderer for each atlas and share it, because creating
/// one compiles the shaders.
@TextRenderActor
package final class GlyphRenderer {
    /// The atlas that the renderer copies glyphs into and samples.
    package let atlas: GlyphAtlas

    /// The fonts that the atlas's glyph keys identify.
    package let fontInstances: FontInstances

    /// The bytes of the vertex buffers that the renderer keeps, for frames in flight and for later
    /// frames.
    package var vertexBufferAllocatedSize: Int {
        vertexBuffersInFlight.values.reduce(freeVertexBuffer?.length ?? 0) { $0 + $1.length }
    }

    private let device: any MTLDevice
    private let pipelines: GlyphShaders.Pipelines
    private let completedFrames = CompletedFrames()
    private var vertexBufferLength = 0
    private var freeVertexBuffer: (any MTLBuffer)?
    private var vertexBuffersInFlight: [Int: any MTLBuffer] = [:]
    private var frameCount = 0
    private var mergingFonts: [FontAtScale: Bool] = [:]

    /// The number of outline glyphs of its run before a glyph that the renderer looks at for ink
    /// that overlaps the glyph's ink.
    nonisolated package static let overlapLookback = 8

    /// The number of earlier glyphs of its run whose coverage an outline glyph takes into
    /// account, which leaves room in a draw call's pages for the glyph's own page.
    nonisolated package static let overlapLimit = GlyphShaders.pagesPerDrawCall - 1

    /// Loads the shaders and creates a renderer that draws into one kind of render pass.
    ///
    /// The shaders load and their pipelines build off the main thread.
    ///
    /// - Parameters:
    ///   - device: The device that draws.
    ///   - colorPixelFormat: The pixel format of the render pass's color attachment. Use a format
    ///     without sRGB conversion, such as `bgra8Unorm`. The shaders write colors as they are
    ///     encoded, so an sRGB format would encode them again and draw them too light.
    ///   - depthAttachmentPixelFormat: The pixel format of the render pass's depth attachment, or
    ///     `invalid` if it has none.
    ///   - stencilAttachmentPixelFormat: The pixel format of the render pass's stencil
    ///     attachment, or `invalid` if it has none. A pass that binds a `depth32Float_stencil8`
    ///     texture as both attachments passes that format for both.
    ///   - sampleCount: The number of samples for each pixel of the render pass's attachments.
    ///   - atlas: The atlas that holds the glyphs. It must belong to `device`.
    ///   - fontInstances: The fonts that `atlas`'s bitmap cache knows.
    /// - Throws: The error from Metal if the shaders do not compile or the pipeline cannot be
    ///   built for the pixel formats and sample count, or
    ///   ``GlyphShaders/DepthStencilStateUnavailable`` if the device returns no depth and stencil
    ///   state.
    package init(
        device: any MTLDevice,
        colorPixelFormat: MTLPixelFormat,
        depthAttachmentPixelFormat: MTLPixelFormat = .invalid,
        stencilAttachmentPixelFormat: MTLPixelFormat = .invalid,
        sampleCount: Int,
        atlas: GlyphAtlas,
        fontInstances: FontInstances
    ) async throws {
        self.device = device
        self.atlas = atlas
        self.fontInstances = fontInstances
        pipelines = try await GlyphShaders.makePipelines(
            device: device,
            colorPixelFormat: colorPixelFormat,
            depthAttachmentPixelFormat: depthAttachmentPixelFormat,
            stencilAttachmentPixelFormat: stencilAttachmentPixelFormat,
            sampleCount: sampleCount
        )
    }

    /// Returns whether the renderer draws at a scale, which must be a whole number of pixels in a
    /// point from 1 to 255, because glyph bitmaps are keyed by that number.
    nonisolated package static func draws(atScale scale: CGFloat) -> Bool {
        UInt8(exactly: scale).map { $0 > 0 } ?? false
    }

    /// Draws the glyphs of `runs` and the rectangles into a Core Graphics context, in the order
    /// that ``render(_:rectangles:mask:viewportSize:scale:commandBuffer:turn:renderCommandEncoder:)``
    /// draws them.
    ///
    /// Use this method where Metal cannot draw, such as in the context that `render(in:)` of a
    /// layer tree draws into. Glyphs draw with `CTFontDrawGlyphs`, as TextKit draws them, so a
    /// glyph of any size draws. Each run draws from its line's origin, as TextKit draws a line,
    /// so a color glyph's image lands where TextKit puts it. The text matrix flips y, so the glyph
    /// positions go to Core Text from that origin with y negated. If the context neither rotates
    /// nor shears user space, the left and right edges of a background move left to whole pixels
    /// of its device space. Otherwise backgrounds draw where the rectangles are. Dynamic colors
    /// resolve with the current trait collection, so call this method inside
    /// `performAsCurrent(_:)` of the traits to draw with.
    ///
    /// - Parameters:
    ///   - runs: The runs to draw, in points from the top left of the drawn area.
    ///   - rectangles: The rectangles to draw, in the same coordinates. Backgrounds draw below
    ///     every glyph and the other rectangles above, each in the order of the array.
    ///   - context: A context whose user space starts at the top left of the drawn area, with y
    ///     growing downward, as in a UIKit drawing context. Its graphics state and text matrix
    ///     are the same after the call.
    nonisolated package static func draw(
        _ runs: [GlyphRun],
        rectangles: [TextRectangle] = [],
        in context: CGContext
    ) {
        let textMatrix = context.textMatrix
        context.saveGState()
        defer {
            context.restoreGState()
            context.textMatrix = textMatrix
        }
        draw(rectangles, belowGlyphs: true, in: context)
        context.textMatrix = CGAffineTransform(scaleX: 1, y: -1)
        context.setTextDrawingMode(.fill)
        for run in runs where !run.glyphs.isEmpty && run.glyphs.count == run.positions.count {
            context.saveGState()
            defer { context.restoreGState() }
            let origin = run.lineOrigin
            context.translateBy(x: origin.x, y: origin.y)
            context.setFillColor(cgColor(of: run.color))
            let textPositions = run.positions.map {
                CGPoint(x: $0.x - origin.x, y: origin.y - $0.y)
            }
            run.glyphs.withUnsafeBufferPointer { glyphs in
                textPositions.withUnsafeBufferPointer { positions in
                    guard let glyphs = glyphs.baseAddress, let positions = positions.baseAddress
                    else {
                        return
                    }
                    CTFontDrawGlyphs(
                        run.font as CTFont,
                        glyphs,
                        positions,
                        run.glyphs.count,
                        context
                    )
                }
            }
        }
        draw(rectangles, belowGlyphs: false, in: context)
    }

    /// Draws the backgrounds, or the other rectangles, with Core Graphics in the order of the
    /// array.
    ///
    /// Backgrounds move to whole pixels only if the context neither rotates nor shears user
    /// space. Otherwise a pixel column does not follow the rectangle's edge, and the bounding box
    /// in device space would make the background larger.
    nonisolated private static func draw(
        _ rectangles: [TextRectangle],
        belowGlyphs: Bool,
        in context: CGContext
    ) {
        let transform = context.userSpaceToDeviceSpaceTransform
        let snapsToPixels = belowGlyphs && transform.b == 0 && transform.c == 0
        for rectangle in rectangles
        where (rectangle.kind == .background) == belowGlyphs && !rectangle.frame.isEmpty {
            let color = cgColor(of: rectangle.color)
            switch rectangle.kind {
            case .background, .rule, .strikethrough, .underline:
                var frame = rectangle.frame
                if snapsToPixels {
                    let pixels = context.convertToDeviceSpace(frame)
                    let left = pixels.minX.rounded(.down)
                    let right = pixels.maxX.rounded(.down)
                    frame = context.convertToUserSpace(
                        CGRect(x: left, y: pixels.minY, width: right - left, height: pixels.height)
                    )
                }
                context.setFillColor(color)
                context.fill(frame)
            case .uncheckedTaskBox, .checkedTaskBox, .checkMark, .bullet:
                rectangle.kind.drawMarker(in: rectangle.frame, color: color, context: context)
            }
        }
    }

    /// Returns a color in sRGB with the components that Metal draws, so both paths clamp wide
    /// colors and draw pattern colors in black.
    nonisolated private static func cgColor(of color: UIColor) -> CGColor {
        let components = components(of: color)
        return CGColor(
            srgbRed: CGFloat(components.x),
            green: CGFloat(components.y),
            blue: CGFloat(components.z),
            alpha: CGFloat(components.w)
        )
    }

    /// Encodes the glyphs of `runs` and the rectangles into a render pass.
    ///
    /// Where glyphs of a run overlap in a font that Core Graphics merges them in, as
    /// ``GlyphRasterizer/mergesOverlappingGlyphs(in:scale:)`` finds once for each font and
    /// scale, a pixel takes the largest coverage among them and the run's color fills it
    /// once. An outline glyph looks for overlaps among the ``overlapLookback`` outline glyphs of
    /// its run before it, and takes the nearest ``overlapLimit`` of them into account. It draws
    /// over any other earlier glyph. Glyphs of other fonts, of different runs, and color glyphs
    /// draw over the glyphs before them, as Core Graphics draws them. A rectangle's edge that
    /// falls inside a pixel covers that pixel in proportion to its area, as Core Graphics fills
    /// it. A glyph, a task box or a bullet that the atlas cannot hold, such as one whose bitmap
    /// would not fit within ``GlyphRasterizer/maximumSide`` and ``GlyphRasterizer/maximumByteCount``, is not
    /// drawn. Dynamic colors resolve with the current trait collection, so call this method
    /// inside `performAsCurrent(_:)` of the traits to draw with.
    ///
    /// Before it draws, the renderer sets this state of the encoder and leaves it set.
    ///
    /// - The viewport, which covers the whole color attachment.
    /// - A cull mode of `none` and a triangle fill mode of `fill`.
    /// - A depth and stencil state that passes every fragment and writes neither value.
    /// - Its pipeline and vertex buffers at indexes 0 and 1.
    /// - If it draws glyphs, task boxes or bullets, atlas pages at fragment texture indexes 0 to 3
    ///   and a fragment buffer at index 0.
    /// - If it draws through a mask, the mask's image at fragment texture index 4 and the mask's
    ///   frame and channel at fragment buffer index 1.
    ///
    /// The renderer keeps the encoder's scissor rectangle and depth test bounds. The scissor
    /// clips the text, and bounds that the host sets can discard it. The simulators' GPU does
    /// not support depth bounds, and Metal has no property that tells which devices do (iOS 27.2
    /// SDK, 2026-12-16), so the renderer leaves them to the host.
    ///
    /// - Parameters:
    ///   - runs: The runs to draw, in points from the top left of the color attachment.
    ///   - rectangles: The rectangles to draw, in the same coordinates. Backgrounds draw below
    ///     every glyph and the other rectangles above, each in the order of the array.
    ///   - mask: The mask that scales the coverage of everything that the call draws, or `nil`
    ///     to draw without one.
    ///   - viewportSize: The size of the color attachment in points. The renderer sets the
    ///     encoder's viewport to cover all of it.
    ///   - scale: The number of pixels of the color attachment in a point. If
    ///     ``draws(atScale:)`` returns false for it, the renderer draws nothing.
    ///   - commandBuffer: The command buffer that `renderCommandEncoder` belongs to. Commit it, or
    ///     the atlas pages that the frame samples and its vertex buffer stay in use for good.
    ///   - turn: The rendered frame that the frame belongs to. The atlas counts frames with the
    ///     same number as one rendered frame when it ages its pages.
    ///   - renderCommandEncoder: The encoder of a render pass whose attachments have the
    ///     renderer's pixel formats and sample count.
    /// - Returns: Whether the renderer encoded everything that it had to draw. It returns false
    ///   if ``draws(atScale:)`` returns false for `scale`, if the atlas could not give a glyph, a
    ///   task box or a bullet a place, or if Metal could not create a vertex buffer, and then
    ///   encodes nothing.
    @discardableResult
    package func render(
        _ runs: [GlyphRun],
        rectangles: [TextRectangle] = [],
        mask: GlyphMask? = nil,
        viewportSize: CGSize,
        scale: CGFloat,
        commandBuffer: any MTLCommandBuffer,
        turn: UInt64,
        renderCommandEncoder: any MTLRenderCommandEncoder
    ) -> Bool {
        guard Self.draws(atScale: scale), let pixelsPerPoint = UInt8(exactly: scale) else {
            return false
        }
        recycleVertexBuffers()
        let frame = atlas.beginFrame(commandBuffer: commandBuffer, turn: turn)
        let failedGlyphs = atlas.failedGlyphs
        var batches: [QuadBatch] = []
        var overlaps: [GlyphOverlap] = []
        appendQuads(
            of: rectangles,
            belowGlyphs: true,
            scale: pixelsPerPoint,
            in: frame,
            to: &batches,
            overlaps: &overlaps
        )
        for run in runs {
            appendQuads(
                of: run,
                scale: pixelsPerPoint,
                in: frame,
                to: &batches,
                overlaps: &overlaps
            )
        }
        appendQuads(
            of: rectangles,
            belowGlyphs: false,
            scale: pixelsPerPoint,
            in: frame,
            to: &batches,
            overlaps: &overlaps
        )
        guard atlas.failedGlyphs == failedGlyphs else {
            return false
        }
        let count = batches.reduce(0) { $0 + $1.quads.count }
        guard count > 0 else {
            vertexBufferLength = 0
            freeVertexBuffer = nil
            return true
        }
        let overlapsOffset = count * MemoryLayout<GlyphQuad>.stride
        let overlapsLength = overlaps.count * MemoryLayout<GlyphOverlap>.stride
        guard let buffer = vertexBuffer(length: overlapsOffset + overlapsLength) else {
            return false
        }
        frameCount += 1
        let serial = frameCount
        vertexBuffersInFlight[serial] = buffer
        let completedFrames = completedFrames
        commandBuffer.addCompletedHandler { [self] _ in
            let schedulesRecycling = completedFrames.state.withLock { state in
                state.serials.append(serial)
                defer { state.isRecyclingScheduled = true }
                return !state.isRecyclingScheduled
            }
            if schedulesRecycling {
                Task { @TextRenderActor in
                    recycleVertexBuffers(endsScheduledRecycling: true)
                }
            }
        }
        var viewportPixels = SIMD2(
            Float(viewportSize.width * scale),
            Float(viewportSize.height * scale)
        )
        renderCommandEncoder.setViewport(
            MTLViewport(
                originX: 0,
                originY: 0,
                width: Double(viewportPixels.x),
                height: Double(viewportPixels.y),
                znear: 0,
                zfar: 1
            )
        )
        renderCommandEncoder.setCullMode(.none)
        renderCommandEncoder.setTriangleFillMode(.fill)
        renderCommandEncoder.setDepthStencilState(pipelines.depthStencilState)
        renderCommandEncoder.setVertexBytes(
            &viewportPixels,
            length: MemoryLayout<SIMD2<Float>>.size,
            index: 1
        )
        overlaps.withUnsafeBytes { bytes in
            if let base = bytes.baseAddress {
                buffer.contents().advanced(by: overlapsOffset)
                    .copyMemory(from: base, byteCount: overlapsLength)
            }
        }
        if let mask {
            var bytes = GlyphMask.Bytes(mask, scale: scale)
            renderCommandEncoder.setFragmentBytes(
                &bytes,
                length: MemoryLayout<GlyphMask.Bytes>.stride,
                index: 1
            )
            renderCommandEncoder.setFragmentTexture(
                mask.image,
                index: GlyphShaders.pagesPerDrawCall
            )
        }
        let glyphPipeline = mask == nil ? pipelines.glyphs : pipelines.maskedGlyphs
        let rectanglePipeline = mask == nil ? pipelines.rectangles : pipelines.maskedRectangles
        var offset = 0
        var drawsGlyphs: Bool?
        for batch in batches {
            if batch.samplesPages {
                let pages = batch.pages
                let textures = pages.compactMap { atlas.texture(forPage: $0, in: frame) }
                guard textures.count == pages.count, let first = textures.first else {
                    continue
                }
                if drawsGlyphs != true {
                    renderCommandEncoder.setRenderPipelineState(glyphPipeline)
                    renderCommandEncoder.setFragmentBuffer(
                        buffer,
                        offset: overlaps.isEmpty ? 0 : overlapsOffset,
                        index: 0
                    )
                    drawsGlyphs = true
                }
                let slots = GlyphShaders.pagesPerDrawCall
                renderCommandEncoder.setFragmentTextures(
                    (0..<slots).map { $0 < textures.count ? textures[$0] : first },
                    range: 0..<slots
                )
            } else if drawsGlyphs != false {
                renderCommandEncoder.setRenderPipelineState(rectanglePipeline)
                drawsGlyphs = false
            }
            let length = batch.quads.count * MemoryLayout<GlyphQuad>.stride
            batch.quads.withUnsafeBytes { bytes in
                if let base = bytes.baseAddress {
                    buffer.contents().advanced(by: offset).copyMemory(from: base, byteCount: length)
                }
            }
            renderCommandEncoder.setVertexBuffer(buffer, offset: offset, index: 0)
            renderCommandEncoder.drawPrimitives(
                type: .triangleStrip,
                vertexStart: 0,
                vertexCount: 4,
                instanceCount: batch.quads.count
            )
            offset += length
        }
        return true
    }

    /// Returns the horizontal extent in points of the pixels that drawing runs and rectangles
    /// covers, or `nil` if they cover none.
    ///
    /// The extent holds the ink of each glyph's bitmap, without its clear padding, and every pixel
    /// that a rectangle covers, where
    /// ``render(_:rectangles:mask:viewportSize:scale:commandBuffer:turn:renderCommandEncoder:)`` puts
    /// them at the same scale. It ignores color, so a transparent run or rectangle still counts. It
    /// leaves out the glyphs that the atlas cannot hold, which the render does not draw. Glyphs
    /// that the atlas lacks are copied into it, so the next render usually finds them there. If
    /// the atlas evicts them first, the render rasterizes them again. Because the extent comes
    /// from the bitmaps, it also holds ink that Core Text draws outside a glyph's bounds.
    ///
    /// - Parameters:
    ///   - runs: The runs, in points from the top left of the drawn area.
    ///   - rectangles: The rectangles, in the same coordinates.
    ///   - scale: The number of pixels in a point. If ``draws(atScale:)`` returns false for it,
    ///     the method returns `nil`.
    /// - Returns: The extent, from the left edge of its leftmost pixel to the right edge of its
    ///   rightmost one.
    package func horizontalInkExtent(
        of runs: [GlyphRun],
        rectangles: [TextRectangle],
        scale: CGFloat
    ) -> ClosedRange<CGFloat>? {
        guard Self.draws(atScale: scale), let pixelsPerPoint = UInt8(exactly: scale) else {
            return nil
        }
        var minX = CGFloat.infinity
        var maxX = -CGFloat.infinity
        for rectangle in rectangles {
            guard let edges = Self.pixelEdges(of: rectangle, scale: scale) else {
                continue
            }
            let left = edges.minX.rounded(.down)
            let right = edges.maxX.rounded(.up)
            if left < right {
                minX = min(minX, left)
                maxX = max(maxX, right)
            }
        }
        let frame = atlas.beginFrame()
        defer { frame.noteCompleted() }
        let padding = GlyphRasterizer.padding
        for run in runs {
            let fontInstance = fontInstances.identifier(for: run.font)
            forEachGlyph(of: run, fontInstance: fontInstance, scale: pixelsPerPoint, in: frame) {
                entry,
                _,
                origin in
                let metrics = entry.metrics
                let left = origin.x + metrics.left + padding
                let right = origin.x + metrics.left + metrics.width - padding
                if left < right {
                    minX = min(minX, CGFloat(left))
                    maxX = max(maxX, CGFloat(right))
                }
            }
        }
        guard minX < maxX else {
            return nil
        }
        return (minX / scale)...(maxX / scale)
    }

    /// Appends a quad for each background, or for each of the other rectangles, in the order of
    /// the array.
    ///
    /// The quad of a background or a rule covers every pixel that the rectangle touches, with the
    /// rectangle's edges in pixels as its texture frame. The quad of a task box, a check mark or a
    /// bullet samples its coverage from the atlas.
    private func appendQuads(
        of rectangles: [TextRectangle],
        belowGlyphs: Bool,
        scale pixelsPerPoint: UInt8,
        in frame: GlyphAtlasFrame,
        to batches: inout [QuadBatch],
        overlaps: inout [GlyphOverlap]
    ) {
        let scale = CGFloat(pixelsPerPoint)
        for rectangle in rectangles where (rectangle.kind == .background) == belowGlyphs {
            let color = Self.components(of: rectangle.color)
            switch rectangle.kind {
            case .background, .rule, .strikethrough, .underline:
                guard let edges = Self.pixelEdges(of: rectangle, scale: scale) else {
                    continue
                }
                let left = edges.minX.rounded(.down)
                let top = edges.minY.rounded(.down)
                let quad = GlyphQuad(
                    frame: SIMD4(
                        Float(left),
                        Float(top),
                        Float(edges.maxX.rounded(.up) - left),
                        Float(edges.maxY.rounded(.up) - top)
                    ),
                    textureFrame: SIMD4(
                        Float(edges.minX),
                        Float(edges.minY),
                        Float(edges.maxX),
                        Float(edges.maxY)
                    ),
                    color: color,
                    isColor: 0
                )
                Self.append(
                    quad,
                    samplingPage: nil,
                    overlapsFrom: overlaps.count,
                    to: &batches,
                    overlaps: &overlaps
                )
            case .uncheckedTaskBox, .checkedTaskBox, .checkMark, .bullet:
                guard
                    let (key, pixel) = Self.markerKey(of: rectangle, scale: pixelsPerPoint),
                    let entry = atlas.entry(for: key, in: frame),
                    let page = entry.page
                else {
                    continue
                }
                let metrics = entry.metrics
                let quad = GlyphQuad(
                    frame: SIMD4(
                        Float(pixel.x + metrics.left),
                        Float(pixel.y - metrics.top),
                        Float(metrics.width),
                        Float(metrics.height)
                    ),
                    textureFrame: SIMD4(
                        Float(entry.x),
                        Float(entry.y),
                        Float(metrics.width),
                        Float(metrics.height)
                    ),
                    color: color,
                    isColor: 0
                )
                Self.append(
                    quad,
                    samplingPage: page,
                    overlapsFrom: overlaps.count,
                    to: &batches,
                    overlaps: &overlaps
                )
            }
        }
    }

    /// Appends a quad to the last batch if that batch can bind the pages that the quad and its
    /// overlaps sample, or to a new batch.
    ///
    /// The overlaps from `firstOverlap` to the end of `overlaps` belong to the quad and name atlas
    /// pages. Once appended, the quad and those overlaps name pages by their fragment texture
    /// indexes in the batch instead.
    private static func append(
        _ quad: GlyphQuad,
        samplingPage page: Int?,
        overlapsFrom firstOverlap: Int,
        to batches: inout [QuadBatch],
        overlaps: inout [GlyphOverlap]
    ) {
        guard let page else {
            if let last = batches.indices.last, !batches[last].samplesPages {
                batches[last].quads.append(quad)
            } else {
                batches.append(QuadBatch(samplesPages: false, quads: [quad]))
            }
            return
        }
        let quadOverlaps = firstOverlap..<overlaps.count
        if let last = batches.indices.last,
            batches[last].append(quad, samplingPage: page, overlaps: &overlaps, quadOverlaps)
        {
            return
        }
        var batch = QuadBatch(samplesPages: true)
        _ = batch.append(quad, samplingPage: page, overlaps: &overlaps, quadOverlaps)
        batches.append(batch)
    }

    /// Returns the key of the bitmap of a task box, a check mark or a bullet and the pixel that
    /// holds the top-left corner of its rectangle, or `nil` for another rectangle or one too far
    /// from the origin.
    private static func markerKey(
        of rectangle: TextRectangle,
        scale: UInt8
    ) -> (key: ListMarkerKey, pixel: (x: Int, y: Int))? {
        let frame = rectangle.frame
        let left = frame.minX * CGFloat(scale)
        let top = frame.minY * CGFloat(scale)
        let column = left.rounded(.down)
        let row = top.rounded(.down)
        let limit = GlyphRasterizer.coordinateLimit
        switch rectangle.kind {
        case .uncheckedTaskBox, .checkedTaskBox, .checkMark, .bullet:
            break
        case .background, .rule, .strikethrough, .underline:
            return nil
        }
        guard frame.width > 0, frame.height > 0, frame.maxX.isFinite, frame.maxY.isFinite,
            abs(column) < limit, abs(row) < limit
        else {
            return nil
        }
        let key = ListMarkerKey(
            kind: rectangle.kind,
            width: frame.width,
            height: frame.height,
            x: left - column,
            y: top - row,
            scale: scale
        )
        return (key, (Int(column), Int(row)))
    }

    /// Returns a rectangle's edges in pixels where its quad draws them, or `nil` if it draws
    /// nothing.
    ///
    /// A background's left and right edges move left to whole pixels, as TextKit draws a
    /// background.
    private static func pixelEdges(
        of rectangle: TextRectangle,
        scale: CGFloat
    ) -> (minX: CGFloat, minY: CGFloat, maxX: CGFloat, maxY: CGFloat)? {
        let frame = rectangle.frame
        guard frame.width > 0, frame.height > 0, frame.minX.isFinite, frame.maxX.isFinite,
            frame.minY.isFinite, frame.maxY.isFinite
        else {
            return nil
        }
        var minX = frame.minX * scale
        var maxX = frame.maxX * scale
        if rectangle.kind == .background {
            minX.round(.down)
            maxX.round(.down)
        }
        return (minX, frame.minY * scale, maxX, frame.maxY * scale)
    }

    /// Appends a quad for each glyph of a run, with the overlaps of each outline glyph if Core
    /// Graphics merges the glyphs of the run's font.
    ///
    /// An outline glyph's overlaps are the nearest ``overlapLimit`` of the ``overlapLookback``
    /// outline glyphs before it whose ink overlaps its ink. The ink of a bitmap is the bitmap
    /// without its clear padding.
    private func appendQuads(
        of run: GlyphRun,
        scale pixelsPerPoint: UInt8,
        in frame: GlyphAtlasFrame,
        to batches: inout [QuadBatch],
        overlaps: inout [GlyphOverlap]
    ) {
        let color = Self.components(of: run.color)
        let opaque = SIMD4(color.x, color.y, color.z, 1)
        let padding = GlyphRasterizer.padding
        let fontInstance = fontInstances.identifier(for: run.font)
        let mergesGlyphs =
            run.glyphs.count > 1
            && mergesOverlappingGlyphs(
                in: run.font,
                fontInstance: fontInstance,
                scale: pixelsPerPoint
            )
        var earlierGlyphs: [(ink: SIMD4<Int>, overlap: GlyphOverlap)] = []
        if mergesGlyphs {
            earlierGlyphs.reserveCapacity(Self.overlapLookback)
        }
        forEachGlyph(of: run, fontInstance: fontInstance, scale: pixelsPerPoint, in: frame) {
            entry,
            page,
            origin in
            let metrics = entry.metrics
            let left = origin.x + metrics.left
            let top = origin.y - metrics.top
            let quad = GlyphQuad(
                frame: SIMD4(Float(left), Float(top), Float(metrics.width), Float(metrics.height)),
                textureFrame: SIMD4(
                    Float(entry.x),
                    Float(entry.y),
                    Float(metrics.width),
                    Float(metrics.height)
                ),
                color: metrics.isColor ? opaque : color,
                isColor: metrics.isColor ? 1 : 0
            )
            let firstOverlap = overlaps.count
            if mergesGlyphs, !metrics.isColor {
                let ink = SIMD4(
                    left + padding,
                    top + padding,
                    left + metrics.width - padding,
                    top + metrics.height - padding
                )
                for earlier in earlierGlyphs.reversed()
                where overlaps.count - firstOverlap < Self.overlapLimit {
                    if earlier.ink.x < ink.z, ink.x < earlier.ink.z, earlier.ink.y < ink.w,
                        ink.y < earlier.ink.w
                    {
                        overlaps.append(earlier.overlap)
                    }
                }
                if earlierGlyphs.count == Self.overlapLookback {
                    earlierGlyphs.removeFirst()
                }
                earlierGlyphs.append(
                    (
                        ink,
                        GlyphOverlap(
                            textureEdges: SIMD4(
                                Float(entry.x),
                                Float(entry.y),
                                Float(entry.x + metrics.width),
                                Float(entry.y + metrics.height)
                            ),
                            textureOffset: SIMD2(Float(entry.x - left), Float(entry.y - top)),
                            page: UInt32(page)
                        )
                    )
                )
            }
            Self.append(
                quad,
                samplingPage: page,
                overlapsFrom: firstOverlap,
                to: &batches,
                overlaps: &overlaps
            )
        }
    }

    /// Returns whether Core Graphics merges the overlapping glyphs of a font at a scale, as
    /// ``GlyphRasterizer/mergesOverlappingGlyphs(in:scale:)`` finds once for each font instance
    /// and scale.
    private func mergesOverlappingGlyphs(
        in font: UIFont,
        fontInstance: UInt32,
        scale: UInt8
    ) -> Bool {
        let key = FontAtScale(fontInstance: fontInstance, scale: scale)
        if let merges = mergingFonts[key] {
            return merges
        }
        let merges = GlyphRasterizer.mergesOverlappingGlyphs(
            in: font as CTFont,
            scale: CGFloat(scale)
        )
        mergingFonts[key] = merges
        return merges
    }

    /// Calls `body` for each glyph of a run that the atlas holds with ink, with the glyph's entry,
    /// the page that holds its bitmap and the pixel of its origin.
    private func forEachGlyph(
        of run: GlyphRun,
        fontInstance: UInt32,
        scale pixelsPerPoint: UInt8,
        in frame: GlyphAtlasFrame,
        _ body: (GlyphAtlas.Entry, Int, (x: Int, y: Int)) -> Void
    ) {
        let scale = CGFloat(pixelsPerPoint)
        let font = run.font as CTFont
        let numberOfPositions = GlyphRasterizer.numberOfSubpixelPositions(for: font, scale: scale)
        let imageSubpixelPosition = GlyphRasterizer.imageSubpixelPosition(
            forLineAt: run.lineOrigin,
            scale: scale
        )
        for (glyph, position) in zip(run.glyphs, run.positions) {
            let isColor = GlyphRasterizer.isColorGlyph(glyph, in: font)
            let subpixelPosition =
                isColor
                ? 0
                : GlyphRasterizer.subpixelPosition(
                    forOriginAt: position.x * scale,
                    numberOfPositions: numberOfPositions
                )
            let key = GlyphKey(
                fontInstance: fontInstance,
                glyph: glyph,
                subpixelPosition: subpixelPosition,
                imageSubpixelPosition: isColor ? imageSubpixelPosition : .zero,
                scale: pixelsPerPoint
            )
            guard
                let entry = atlas.entry(for: key, in: frame),
                let page = entry.page,
                let origin = entry.metrics.originPixel(
                    forGlyphAt: position,
                    lineOrigin: run.lineOrigin,
                    scale: scale
                )
            else {
                continue
            }
            body(entry, page, origin)
        }
    }

    /// Returns a buffer of at least `length` bytes with a capacity of the next power of two, and at
    /// least that of 64 quads.
    ///
    /// The renderer reuses the free buffer if it has that capacity. Otherwise it releases the free
    /// buffer before it allocates the new one, so the two never take memory at the same time.
    private func vertexBuffer(length: Int) -> (any MTLBuffer)? {
        let length = max(length, 64 * MemoryLayout<GlyphQuad>.stride).nextPowerOfTwo
        vertexBufferLength = length
        if freeVertexBuffer?.length == length {
            return freeVertexBuffer.take()
        }
        freeVertexBuffer = nil
        return device.makeBuffer(length: length, options: .storageModeShared)
    }

    /// Takes back the vertex buffers of the frames that completed since the last call.
    ///
    /// The renderer keeps one of them as its free buffer if the latest frame needed the same
    /// capacity, and releases the others. If a smaller or empty frame follows a large one, the
    /// large frame's buffer is released once the GPU completes it. The last frame's buffer stays
    /// for the next frame of its size. Each render calls this method before it draws. A completed
    /// handler schedules a call on the render actor unless one is already scheduled. Buffers
    /// therefore return both while the render actor renders frame after frame without yielding and
    /// after the last frame.
    ///
    /// - Parameter endsScheduledRecycling: Whether the call is the scheduled one. Only that call
    ///   lets the next completed handler schedule another, so frames rendered before it runs
    ///   add no tasks.
    private func recycleVertexBuffers(endsScheduledRecycling: Bool = false) {
        let serials = completedFrames.state.withLock { state in
            defer {
                state.serials.removeAll()
                if endsScheduledRecycling {
                    state.isRecyclingScheduled = false
                }
            }
            return state.serials
        }
        for serial in serials {
            guard let buffer = vertexBuffersInFlight.removeValue(forKey: serial) else {
                continue
            }
            if freeVertexBuffer == nil, buffer.length == vertexBufferLength {
                freeVertexBuffer = buffer
            }
        }
    }

    nonisolated private static func components(of color: UIColor) -> SIMD4<Float> {
        var red: CGFloat = 0
        var green: CGFloat = 0
        var blue: CGFloat = 0
        var alpha: CGFloat = 0
        if color.getRed(&red, green: &green, blue: &blue, alpha: &alpha) {
            return SIMD4(Float(red), Float(green), Float(blue), Float(alpha)).clamped(
                lowerBound: .zero,
                upperBound: .one
            )
        }
        let cgColor = color.cgColor
        guard
            let space = CGColorSpace(name: CGColorSpace.extendedSRGB),
            let components = cgColor.converted(to: space, intent: .defaultIntent, options: nil)?
                .components,
            components.count == 4
        else {
            return SIMD4(0, 0, 0, Float(cgColor.alpha))
        }
        return SIMD4(components.map { Float($0) }).clamped(lowerBound: .zero, upperBound: .one)
    }
}

/// Quads in draw order that either sample up to ``GlyphShaders/pagesPerDrawCall`` atlas pages or
/// fill rectangles.
private struct QuadBatch {
    /// Whether the quads sample atlas pages, as glyphs, task boxes and bullets do.
    var samplesPages: Bool

    /// The atlas pages that the quads sample, each at the fragment texture index of its place in
    /// the array.
    var pages: [Int] = []

    var quads: [GlyphQuad] = []

    /// Appends a glyph's quad if the batch samples atlas pages and can bind the ones that it lacks
    /// among `page` and the pages of the overlaps in `range`, and returns whether it did.
    ///
    /// The quad and the overlaps then name each page by its fragment texture index. A batch
    /// without quads always has room, because a quad has at most
    /// ``GlyphRenderer/overlapLimit`` overlaps.
    mutating func append(
        _ quad: GlyphQuad,
        samplingPage page: Int,
        overlaps: inout [GlyphOverlap],
        _ range: Range<Int>
    ) -> Bool {
        guard samplesPages else {
            return false
        }
        var lacking = pages.contains(page) ? 0 : 1
        for index in range {
            let candidate = Int(overlaps[index].page)
            let isLacking =
                candidate != page && !pages.contains(candidate)
                && !overlaps[range.lowerBound..<index].contains { Int($0.page) == candidate }
            if isLacking {
                lacking += 1
            }
        }
        guard pages.count + lacking <= GlyphShaders.pagesPerDrawCall else {
            return false
        }
        var quad = quad
        quad.page = index(binding: page)
        quad.firstOverlap = UInt32(range.lowerBound)
        quad.overlapCount = UInt32(range.count)
        for index in range {
            overlaps[index].page = self.index(binding: Int(overlaps[index].page))
        }
        quads.append(quad)
        return true
    }

    /// Returns the fragment texture index of an atlas page, which the batch binds if it does not
    /// yet.
    private mutating func index(binding page: Int) -> UInt32 {
        if let index = pages.firstIndex(of: page) {
            return UInt32(index)
        }
        pages.append(page)
        return UInt32(pages.count - 1)
    }
}

/// A font instance of a ``FontInstances`` table at a number of pixels in a point.
private struct FontAtScale: Hashable {
    var fontInstance: UInt32
    var scale: UInt8
}

/// One glyph quad as the vertex function reads it.
///
/// `page` is the fragment texture index of the page that the quad samples. An outline glyph's
/// overlaps are the `overlapCount` overlaps from `firstOverlap`.
private struct GlyphQuad {
    var frame: SIMD4<Float>
    var textureFrame: SIMD4<Float>
    var color: SIMD4<Float>
    var isColor: UInt32
    var page: UInt32 = 0
    var firstOverlap: UInt32 = 0
    var overlapCount: UInt32 = 0
}

/// The bitmap of an earlier glyph of a run that overlaps a glyph, as the fragment function reads
/// it.
///
/// `textureEdges` holds the bitmap's left, top, right and bottom edges in its page, and adding
/// `textureOffset` to a pixel of the drawn glyph gives the point of the bitmap at that pixel.
/// `page` is the fragment texture index of the bitmap's page.
private struct GlyphOverlap {
    var textureEdges: SIMD4<Float>
    var textureOffset: SIMD2<Float>
    var page: UInt32
}

/// The frames whose command buffers completed since the renderer last took their buffers back.
///
/// `isRecyclingScheduled` is true while a task on the render actor will take them back, so the
/// completed handlers of many frames schedule one task between them.
private final class CompletedFrames: Sendable {
    struct State {
        var serials: [Int] = []
        var isRecyclingScheduled = false
    }

    let state = Mutex(State())
}

extension Int {
    fileprivate var nextPowerOfTwo: Int {
        self <= 1 ? 1 : 1 << (Int.bitWidth - (self - 1).leadingZeroBitCount)
    }
}
