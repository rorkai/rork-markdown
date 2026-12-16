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

    /// The color of outline glyphs, whose alpha is also the opacity of color glyphs.
    ///
    /// The renderer clamps each component to sRGB, as a Core Graphics context in sRGB does. A
    /// color without RGB components, such as a pattern color, draws outline glyphs in black with
    /// the color's alpha.
    package var color: UIColor

    /// Creates a run.
    ///
    /// - Parameters:
    ///   - font: The font that draws the glyphs.
    ///   - glyphs: The glyphs' indexes in `font`.
    ///   - positions: One origin for each glyph, in points from the top left of the drawn area.
    ///   - color: The color of outline glyphs and the opacity of color glyphs.
    package init(font: UIFont, glyphs: [CGGlyph], positions: [CGPoint], color: UIColor) {
        self.font = font
        self.glyphs = glyphs
        self.positions = positions
        self.color = color
    }
}

/// A filled rectangle that a renderer draws with glyph runs.
package struct TextRectangle: Sendable {
    /// What a rectangle stands for, which decides whether it draws below or above the glyphs.
    package enum Kind: Sendable {
        /// The background of some text, such as inline code, which draws below the glyphs.
        ///
        /// Its left and right edges move left to whole pixels, as TextKit draws a background.
        case background

        /// A rule, such as the one beside a quote, which draws above the glyphs.
        case rule
    }

    /// Whether the rectangle draws below or above the glyphs.
    package var kind: Kind

    /// The rectangle in points from the top left of the drawn area.
    package var frame: CGRect

    /// The fill color, which the renderer clamps to sRGB like a run's color.
    package var color: UIColor

    /// Creates a rectangle.
    ///
    /// - Parameters:
    ///   - kind: Whether the rectangle draws below or above the glyphs.
    ///   - frame: The rectangle in points from the top left of the drawn area.
    ///   - color: The fill color.
    package init(kind: Kind, frame: CGRect, color: UIColor) {
        self.kind = kind
        self.frame = frame
        self.color = color
    }
}

/// Draws glyph runs and rectangles with Metal from a glyph atlas.
///
/// The renderer draws backgrounds first, then glyphs in the order of their runs, then rules. It
/// makes one draw call for each stretch of glyphs on the same atlas page and one for each kind of
/// rectangle. Each call to
/// ``render(_:rectangles:viewportSize:scale:commandBuffer:renderCommandEncoder:)`` is one frame
/// of the atlas.
/// The command buffer keeps the renderer, the pages the frame samples and its vertex buffer alive
/// until the GPU completes it. Create one renderer for each atlas and share it, because creating
/// one compiles the shaders.
@MainActor
package final class GlyphRenderer {
    /// The atlas that the renderer copies glyphs into and samples.
    package let atlas: GlyphAtlas

    /// The fonts that the atlas's glyph keys identify.
    package let fontInstances: FontInstances

    private let device: any MTLDevice
    private let glyphPipelineState: any MTLRenderPipelineState
    private let rectanglePipelineState: any MTLRenderPipelineState
    private let completedFrames = CompletedFrames()
    private var freeBuffers: [any MTLBuffer] = []
    private var buffersInFlight: [Int: any MTLBuffer] = [:]
    private var nextFrame = 0

    /// Compiles the shaders and creates a renderer that draws into one kind of color attachment.
    ///
    /// The shaders compile off the main thread.
    ///
    /// - Parameters:
    ///   - device: The device that draws.
    ///   - colorPixelFormat: The pixel format of the render pass's color attachment. Use a format
    ///     without sRGB conversion, such as `bgra8Unorm`. The shaders write colors as they are
    ///     encoded, so an sRGB format would encode them again and draw them too light.
    ///   - sampleCount: The number of samples for each pixel of the color attachment.
    ///   - atlas: The atlas that holds the glyphs. It must belong to `device`.
    ///   - fontInstances: The fonts that `atlas`'s bitmap cache knows.
    /// - Throws: The error from Metal if the shaders do not compile or the pipeline cannot be
    ///   built for the pixel format and sample count.
    package init(
        device: any MTLDevice,
        colorPixelFormat: MTLPixelFormat,
        sampleCount: Int,
        atlas: GlyphAtlas,
        fontInstances: FontInstances
    ) async throws {
        self.device = device
        self.atlas = atlas
        self.fontInstances = fontInstances
        let pipelineStates = try await GlyphShaders.makePipelineStates(
            device: device,
            colorPixelFormat: colorPixelFormat,
            sampleCount: sampleCount
        )
        glyphPipelineState = pipelineStates.glyphs
        rectanglePipelineState = pipelineStates.rectangles
    }

    /// Returns whether the renderer draws at a scale, which must be a whole number of pixels in a
    /// point from 1 to 255, because glyph bitmaps are keyed by that number.
    package static func draws(atScale scale: CGFloat) -> Bool {
        UInt8(exactly: scale).map { $0 > 0 } ?? false
    }

    /// Draws the glyphs of `runs` and the rectangles into a Core Graphics context, in the order
    /// that ``render(_:rectangles:viewportSize:scale:commandBuffer:renderCommandEncoder:)`` draws
    /// them.
    ///
    /// Use this method where Metal cannot draw, such as in the context that `render(in:)` of a
    /// layer tree draws into. Glyphs draw with `CTFontDrawGlyphs`, as TextKit draws them, so a
    /// glyph of any size draws. The text matrix flips y, so the glyph positions go to Core Text
    /// with y negated. If the context neither rotates nor shears user space, the left and right
    /// edges of a background move left to whole pixels of its device space. Otherwise backgrounds
    /// draw where the rectangles are. Dynamic colors resolve with the current trait collection,
    /// so call this method inside `performAsCurrent(_:)` of the traits to draw with.
    ///
    /// - Parameters:
    ///   - runs: The runs to draw, in points from the top left of the drawn area.
    ///   - rectangles: The rectangles to draw, in the same coordinates. Backgrounds draw below
    ///     every glyph and rules above, each kind in the order of the array.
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
        fill(rectangles, kind: .background, in: context)
        context.textMatrix = CGAffineTransform(scaleX: 1, y: -1)
        context.setTextDrawingMode(.fill)
        for run in runs where !run.glyphs.isEmpty && run.glyphs.count == run.positions.count {
            context.setFillColor(cgColor(of: run.color))
            let textPositions = run.positions.map { CGPoint(x: $0.x, y: -$0.y) }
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
        fill(rectangles, kind: .rule, in: context)
    }

    /// Fills the rectangles of one kind with Core Graphics.
    ///
    /// Backgrounds move to whole pixels only if the context neither rotates nor shears user
    /// space. Otherwise a pixel column does not follow the rectangle's edge, and the bounding box
    /// in device space would make the background larger.
    nonisolated private static func fill(
        _ rectangles: [TextRectangle],
        kind: TextRectangle.Kind,
        in context: CGContext
    ) {
        let transform = context.userSpaceToDeviceSpaceTransform
        let snapsToPixels = kind == .background && transform.b == 0 && transform.c == 0
        for rectangle in rectangles where rectangle.kind == kind && !rectangle.frame.isEmpty {
            var frame = rectangle.frame
            if snapsToPixels {
                let pixels = context.convertToDeviceSpace(frame)
                let left = pixels.minX.rounded(.down)
                let right = pixels.maxX.rounded(.down)
                frame = context.convertToUserSpace(
                    CGRect(x: left, y: pixels.minY, width: right - left, height: pixels.height)
                )
            }
            context.setFillColor(cgColor(of: rectangle.color))
            context.fill(frame)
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
    /// A later glyph draws over an earlier one where their ink overlaps. A rectangle's edge that
    /// falls inside a pixel covers that pixel in proportion to its area, as Core Graphics fills
    /// it. A glyph that the atlas cannot hold, such as one whose bitmap would be larger than
    /// ``GlyphRasterizer/maximumSide``, is not drawn. Dynamic colors resolve with the current
    /// trait collection, so call this method inside `performAsCurrent(_:)` of the traits to draw
    /// with.
    ///
    /// - Parameters:
    ///   - runs: The runs to draw, in points from the top left of the color attachment.
    ///   - rectangles: The rectangles to draw, in the same coordinates. Backgrounds draw below
    ///     every glyph and rules above, each kind in the order of the array.
    ///   - viewportSize: The size of the color attachment in points. The renderer sets the
    ///     encoder's viewport to cover all of it.
    ///   - scale: The number of pixels of the color attachment in a point. If
    ///     ``draws(atScale:)`` returns false for it, the renderer draws nothing.
    ///   - commandBuffer: The command buffer that `renderCommandEncoder` belongs to. Commit it, or
    ///     the atlas pages that the frame samples and its vertex buffer stay in use for good.
    ///   - renderCommandEncoder: The encoder of a render pass whose color attachment has the
    ///     renderer's pixel format and sample count.
    package func render(
        _ runs: [GlyphRun],
        rectangles: [TextRectangle] = [],
        viewportSize: CGSize,
        scale: CGFloat,
        commandBuffer: any MTLCommandBuffer,
        renderCommandEncoder: any MTLRenderCommandEncoder
    ) {
        guard Self.draws(atScale: scale), let pixelsPerPoint = UInt8(exactly: scale) else {
            return
        }
        recycleBuffers()
        let frame = atlas.beginFrame(commandBuffer: commandBuffer)
        var batches: [QuadBatch] = []
        appendQuads(of: rectangles, kind: .background, scale: scale, to: &batches)
        for run in runs {
            appendQuads(of: run, scale: pixelsPerPoint, in: frame, to: &batches)
        }
        appendQuads(of: rectangles, kind: .rule, scale: scale, to: &batches)
        let count = batches.reduce(0) { $0 + $1.quads.count }
        guard count > 0 else {
            freeBuffers.removeAll()
            return
        }
        guard let buffer = vertexBuffer(holding: count) else {
            return
        }
        nextFrame += 1
        let serial = nextFrame
        buffersInFlight[serial] = buffer
        let completedFrames = completedFrames
        commandBuffer.addCompletedHandler { [self] _ in
            withExtendedLifetime(self) {
                completedFrames.serials.withLock { $0.append(serial) }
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
        renderCommandEncoder.setVertexBytes(
            &viewportPixels,
            length: MemoryLayout<SIMD2<Float>>.size,
            index: 1
        )
        var offset = 0
        var drawsGlyphs: Bool?
        for batch in batches {
            if let page = batch.page {
                guard let texture = atlas.texture(forPage: page, in: frame) else {
                    continue
                }
                if drawsGlyphs != true {
                    renderCommandEncoder.setRenderPipelineState(glyphPipelineState)
                    drawsGlyphs = true
                }
                renderCommandEncoder.setFragmentTexture(texture, index: 0)
            } else if drawsGlyphs != false {
                renderCommandEncoder.setRenderPipelineState(rectanglePipelineState)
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
    }

    /// Appends one quad for each rectangle of a kind that covers every pixel the rectangle
    /// touches, with the rectangle's edges in pixels as its texture frame.
    private func appendQuads(
        of rectangles: [TextRectangle],
        kind: TextRectangle.Kind,
        scale: CGFloat,
        to batches: inout [QuadBatch]
    ) {
        var quads: [GlyphQuad] = []
        for rectangle in rectangles where rectangle.kind == kind {
            let frame = rectangle.frame
            guard frame.width > 0, frame.height > 0, frame.minX.isFinite, frame.maxX.isFinite,
                frame.minY.isFinite, frame.maxY.isFinite
            else {
                continue
            }
            var minX = frame.minX * scale
            var maxX = frame.maxX * scale
            if kind == .background {
                minX.round(.down)
                maxX.round(.down)
            }
            let minY = frame.minY * scale
            let maxY = frame.maxY * scale
            let left = minX.rounded(.down)
            let top = minY.rounded(.down)
            quads.append(
                GlyphQuad(
                    frame: SIMD4(
                        Float(left),
                        Float(top),
                        Float(maxX.rounded(.up) - left),
                        Float(maxY.rounded(.up) - top)
                    ),
                    textureFrame: SIMD4(Float(minX), Float(minY), Float(maxX), Float(maxY)),
                    color: Self.components(of: rectangle.color),
                    isColor: 0
                )
            )
        }
        if !quads.isEmpty {
            batches.append(QuadBatch(page: nil, quads: quads))
        }
    }

    private func appendQuads(
        of run: GlyphRun,
        scale pixelsPerPoint: UInt8,
        in frame: GlyphAtlasFrame,
        to batches: inout [QuadBatch]
    ) {
        let scale = CGFloat(pixelsPerPoint)
        let font = run.font as CTFont
        let fontInstance = fontInstances.identifier(for: run.font)
        let numberOfPositions = GlyphRasterizer.numberOfSubpixelPositions(for: font, scale: scale)
        let color = Self.components(of: run.color)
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
                scale: pixelsPerPoint
            )
            guard
                let entry = atlas.entry(for: key, in: frame),
                let page = entry.page,
                let origin = entry.metrics.originPixel(forGlyphAt: position, scale: scale)
            else {
                continue
            }
            let metrics = entry.metrics
            let quad = GlyphQuad(
                frame: SIMD4(
                    Float(origin.x + metrics.left),
                    Float(origin.y - metrics.top),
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
                isColor: metrics.isColor ? 1 : 0
            )
            if batches.last?.page == page {
                batches[batches.count - 1].quads.append(quad)
            } else {
                batches.append(QuadBatch(page: page, quads: [quad]))
            }
        }
    }

    /// Returns a buffer for `count` quads with a capacity of the next power of two, at least 64.
    ///
    /// Free buffers of any other capacity are released, so a frame with many glyphs does not
    /// keep its memory once later frames need less.
    private func vertexBuffer(holding count: Int) -> (any MTLBuffer)? {
        let capacity = max(count, 64).nextPowerOfTwo * MemoryLayout<GlyphQuad>.stride
        freeBuffers.removeAll { $0.length != capacity }
        if let buffer = freeBuffers.popLast() {
            return buffer
        }
        return device.makeBuffer(length: capacity, options: .storageModeShared)
    }

    private func recycleBuffers() {
        let serials = completedFrames.serials.withLock { serials in
            defer { serials.removeAll() }
            return serials
        }
        for serial in serials {
            if let buffer = buffersInFlight.removeValue(forKey: serial) {
                freeBuffers.append(buffer)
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

/// Quads in draw order that sample the same atlas page, or rectangles when the page is `nil`.
private struct QuadBatch {
    var page: Int?
    var quads: [GlyphQuad]
}

/// One glyph quad as the vertex function reads it.
private struct GlyphQuad {
    var frame: SIMD4<Float>
    var textureFrame: SIMD4<Float>
    var color: SIMD4<Float>
    var isColor: UInt32
}

/// The frames whose command buffers completed since the renderer last looked.
private final class CompletedFrames: Sendable {
    let serials = Mutex<[Int]>([])
}

extension Int {
    fileprivate var nextPowerOfTwo: Int {
        self <= 1 ? 1 : 1 << (Int.bitWidth - (self - 1).leadingZeroBitCount)
    }
}
