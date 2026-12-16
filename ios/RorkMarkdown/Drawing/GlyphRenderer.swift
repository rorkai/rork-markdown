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

/// Draws glyph runs with Metal from a glyph atlas.
///
/// The renderer draws the glyphs of each atlas page with one draw call. Each call to
/// ``render(_:viewportSize:scale:commandBuffer:renderCommandEncoder:)`` is one frame of the atlas.
/// The pages it samples and its vertex buffer stay in use until the GPU completes the command
/// buffer. Create one renderer for each atlas and share it, because creating one compiles the
/// shaders.
@MainActor
package final class GlyphRenderer {
    /// The atlas that the renderer copies glyphs into and samples.
    package let atlas: GlyphAtlas

    /// The fonts that the atlas's glyph keys identify.
    package let fontInstances: FontInstances

    private let device: any MTLDevice
    private let pipelineState: any MTLRenderPipelineState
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
    ///   - colorPixelFormat: The pixel format of the render pass's color attachment.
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
        pipelineState = try await GlyphShaders.makePipelineState(
            device: device,
            colorPixelFormat: colorPixelFormat,
            sampleCount: sampleCount
        )
    }

    /// Encodes the glyphs of `runs` into a render pass.
    ///
    /// A glyph that the atlas cannot hold, such as one whose bitmap would be larger than
    /// ``GlyphRasterizer/maximumSide``, is not drawn.
    ///
    /// - Parameters:
    ///   - runs: The runs to draw, in points from the top left of the color attachment.
    ///   - viewportSize: The size of the color attachment in points.
    ///   - scale: The number of pixels of the color attachment in a point.
    ///   - commandBuffer: The command buffer that `renderCommandEncoder` belongs to. Commit it, or
    ///     the atlas pages that the frame samples and its vertex buffer stay in use for good.
    ///   - renderCommandEncoder: The encoder of a render pass whose color attachment has the
    ///     renderer's pixel format and sample count.
    package func render(
        _ runs: [GlyphRun],
        viewportSize: CGSize,
        scale: CGFloat,
        commandBuffer: any MTLCommandBuffer,
        renderCommandEncoder: any MTLRenderCommandEncoder
    ) {
        recycleBuffers()
        let frame = atlas.beginFrame(commandBuffer: commandBuffer)
        var quadsByPage: [Int: [GlyphQuad]] = [:]
        for run in runs {
            appendQuads(of: run, scale: scale, in: frame, to: &quadsByPage)
        }
        let count = quadsByPage.values.reduce(0) { $0 + $1.count }
        guard count > 0, let buffer = vertexBuffer(holding: count) else {
            return
        }
        nextFrame += 1
        let serial = nextFrame
        buffersInFlight[serial] = buffer
        let completedFrames = completedFrames
        commandBuffer.addCompletedHandler { _ in
            completedFrames.serials.withLock { $0.append(serial) }
        }
        var viewportPixels = SIMD2(
            Float(viewportSize.width * scale),
            Float(viewportSize.height * scale)
        )
        renderCommandEncoder.setRenderPipelineState(pipelineState)
        renderCommandEncoder.setVertexBytes(
            &viewportPixels,
            length: MemoryLayout<SIMD2<Float>>.size,
            index: 1
        )
        var offset = 0
        for (page, quads) in quadsByPage.sorted(by: { $0.key < $1.key }) {
            guard let texture = atlas.texture(forPage: page, in: frame) else {
                continue
            }
            let length = quads.count * MemoryLayout<GlyphQuad>.stride
            quads.withUnsafeBytes { bytes in
                if let base = bytes.baseAddress {
                    buffer.contents().advanced(by: offset).copyMemory(from: base, byteCount: length)
                }
            }
            renderCommandEncoder.setVertexBuffer(buffer, offset: offset, index: 0)
            renderCommandEncoder.setFragmentTexture(texture, index: 0)
            renderCommandEncoder.drawPrimitives(
                type: .triangleStrip,
                vertexStart: 0,
                vertexCount: 4,
                instanceCount: quads.count
            )
            offset += length
        }
    }

    private func appendQuads(
        of run: GlyphRun,
        scale: CGFloat,
        in frame: GlyphAtlasFrame,
        to quadsByPage: inout [Int: [GlyphQuad]]
    ) {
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
                scale: UInt8(scale)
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
            quadsByPage[page, default: []].append(quad)
        }
    }

    private func vertexBuffer(holding count: Int) -> (any MTLBuffer)? {
        let length = count * MemoryLayout<GlyphQuad>.stride
        if let index = freeBuffers.firstIndex(where: { $0.length >= length }) {
            return freeBuffers.remove(at: index)
        }
        let capacity = max(length, 64 * MemoryLayout<GlyphQuad>.stride).nextPowerOfTwo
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

    private static func components(of color: UIColor) -> SIMD4<Float> {
        var red: CGFloat = 0
        var green: CGFloat = 0
        var blue: CGFloat = 0
        var alpha: CGFloat = 0
        color.getRed(&red, green: &green, blue: &blue, alpha: &alpha)
        return SIMD4(Float(red), Float(green), Float(blue), Float(alpha))
    }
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
