import CoreText
import CryptoKit
import Foundation
import Metal
import RorkMarkdown
import Testing
import UIKit

@TextRenderActor
@Test(
    "Metal draws each glyph with exactly the pixels of its bitmap at its origin pixel, twice in a row",
    arguments: [CGFloat(2), CGFloat(3)]
)
func metalDrawsTheRasterizedPixels(scale: CGFloat) async throws {
    let device = try #require(MTLCreateSystemDefaultDevice())
    let renderer = try await makeRenderer(on: device)
    let samples: [(UIFont, String, UIColor)] = [
        (UIFont.systemFont(ofSize: 17), "Wag", .white),
        (UIFont.italicSystemFont(ofSize: 15.5), "fy", .red),
        (try #require(UIFont(name: "PingFangSC-Regular", size: 17)), "文字", .white),
        (try #require(UIFont(name: "AppleColorEmoji", size: 20.5)), "😀🚀", .white),
    ]
    let fractions: [CGFloat] = [0.1, 0.37, 0.5, 0.75, 0.9]
    var runs: [GlyphRun] = []
    var index = 0
    for (font, text, color) in samples {
        var positions: [CGPoint] = []
        let glyphs = glyphs(of: text, in: font)
        #expect(glyphs.count == text.count, "\(text)")
        for _ in glyphs {
            positions.append(
                CGPoint(x: 8 + 36 * CGFloat(index) + fractions[index % fractions.count], y: 50.3)
            )
            index += 1
        }
        runs.append(GlyphRun(font: font, glyphs: glyphs, positions: positions, color: color))
    }
    let canvas = RenderCanvas(width: 8 + 36 * CGFloat(index), height: 80, scale: scale)
    let expected = try canvas.expectedPixels(of: runs)
    for _ in 0..<2 {
        let drawn = try canvas.draw(runs, with: renderer, on: device)
        let different = zip(drawn, expected).count(where: { $0.0 != $0.1 })
        #expect(different == 0, "\(different) of \(drawn.count) bytes differ")
    }
}

@TextRenderActor
@Test(
    "Metal scales each outline glyph by its run's opacity, draws color glyphs opaque and clamps wide colors to sRGB, within a level"
)
func metalDrawsTranslucentGlyphs() async throws {
    let device = try #require(MTLCreateSystemDefaultDevice())
    let renderer = try await makeRenderer(on: device)
    let samples: [(UIFont, String, UIColor)] = [
        (UIFont.systemFont(ofSize: 17), "Wag", UIColor.red.withAlphaComponent(0.25)),
        (
            UIFont.italicSystemFont(ofSize: 15.5), "fy",
            UIColor(displayP3Red: 1, green: 0, blue: 0, alpha: 0.6)
        ),
        (
            try #require(UIFont(name: "AppleColorEmoji", size: 20.5)), "😀",
            UIColor.white.withAlphaComponent(0.5)
        ),
    ]
    var runs: [GlyphRun] = []
    var index = 0
    for (font, text, color) in samples {
        let glyphs = glyphs(of: text, in: font)
        let positions = glyphs.indices.map {
            CGPoint(x: 8 + 36 * CGFloat(index + $0) + 0.37, y: 50.3)
        }
        index += glyphs.count
        runs.append(GlyphRun(font: font, glyphs: glyphs, positions: positions, color: color))
    }
    let canvas = RenderCanvas(width: 8 + 36 * CGFloat(index), height: 80, scale: 2)
    let expected = try canvas.expectedPixels(of: runs)
    let drawn = try canvas.draw(runs, with: renderer, on: device)
    #expect(expected.contains { $0 > 0 })
    #expect(largestDifference(drawn, expected) <= 1)
}

@TextRenderActor
@Test("A later glyph draws over an earlier one on another atlas page, whichever page came first")
func laterGlyphsDrawOverEarlierOnes() async throws {
    let device = try #require(MTLCreateSystemDefaultDevice())
    let font = UIFont.italicSystemFont(ofSize: 40)
    let glyphs = glyphs(of: "fl", in: font)
    try #require(glyphs.count == 2)
    let runs = [
        GlyphRun(font: font, glyphs: [glyphs[0]], positions: [CGPoint(x: 10, y: 50)], color: .red),
        GlyphRun(font: font, glyphs: [glyphs[1]], positions: [CGPoint(x: 18, y: 50)], color: .blue),
    ]
    let canvas = RenderCanvas(width: 60, height: 64, scale: 2)
    let fresh = try await makeRenderer(on: device, pageSide: 16)
    let drawn = try canvas.draw(runs, with: fresh, on: device)
    let reused = try await makeRenderer(on: device, pageSide: 16)
    _ = try canvas.draw([runs[1]], with: reused, on: device)
    #expect(try canvas.draw(runs, with: reused, on: device) == drawn)
    let expected = try canvas.expectedPixels(of: runs)
    let reversed = try canvas.expectedPixels(of: runs.reversed())
    #expect(reversed != expected)
    #expect(largestDifference(drawn, expected) <= 1)
    let drawnReversed = try canvas.draw(runs.reversed(), with: fresh, on: device)
    #expect(largestDifference(drawnReversed, reversed) <= 1)
}

@TextRenderActor
@Test(
    "Glyphs draw their pixels in a pass with depth and stencil attachments whatever cull mode, fill mode and depth and stencil tests the encoder had"
)
func glyphsDrawWhateverStateTheEncoderHad() async throws {
    let device = try #require(MTLCreateSystemDefaultDevice())
    let renderer = try await makeRenderer(
        on: device,
        depthAttachmentPixelFormat: .depth32Float_stencil8,
        stencilAttachmentPixelFormat: .depth32Float_stencil8
    )
    let font = UIFont.systemFont(ofSize: 17)
    let glyphs = glyphs(of: "Wag", in: font)
    let positions = glyphs.indices.map { CGPoint(x: 8 + 20 * CGFloat($0), y: 30) }
    let runs = [GlyphRun(font: font, glyphs: glyphs, positions: positions, color: .white)]
    let canvas = RenderCanvas(width: 72, height: 40, scale: 2)
    let descriptor = MTLDepthStencilDescriptor()
    descriptor.depthCompareFunction = .never
    let stencil = MTLStencilDescriptor()
    stencil.stencilCompareFunction = .never
    descriptor.frontFaceStencil = stencil
    descriptor.backFaceStencil = stencil
    let rejectingState = try #require(device.makeDepthStencilState(descriptor: descriptor))
    let drawn = try canvas.draw(
        runs,
        with: renderer,
        on: device,
        depthStencilPixelFormat: .depth32Float_stencil8
    ) { encoder in
        encoder.setCullMode(.front)
        encoder.setTriangleFillMode(.lines)
        encoder.setDepthStencilState(rejectingState)
    }
    let expected = try canvas.expectedPixels(of: runs)
    let different = zip(drawn, expected).count { $0 != $1 }
    #expect(expected.contains { $0 > 0 })
    #expect(different == 0, "\(different) of \(drawn.count) bytes differ")
}

@TextRenderActor
@Test(
    "A large frame's vertex buffer is released once its frame completes if the next frame draws nothing"
)
func largeVertexBuffersAreReleasedWhenTheirFramesComplete() async throws {
    let device = try #require(MTLCreateSystemDefaultDevice())
    let renderer = try await makeRenderer(on: device)
    let canvas = RenderCanvas(width: 40, height: 40, scale: 2)
    let texture = try canvas.makeTexture(on: device)
    let queue = try #require(device.makeCommandQueue())
    let count = 10_000
    let run = try largeRun(count: count)
    var commandBuffers: [any MTLCommandBuffer] = []
    for runs in [[run], []] {
        let commandBuffer = try #require(queue.makeCommandBuffer())
        let encoder = try canvas.makeRenderCommandEncoder(drawingInto: texture, in: commandBuffer)
        renderer.render(
            runs,
            viewportSize: canvas.size,
            scale: canvas.scale,
            commandBuffer: commandBuffer,
            turn: 1,
            renderCommandEncoder: encoder
        )
        encoder.endEncoding()
        commandBuffers.append(commandBuffer)
    }
    #expect(renderer.vertexBufferAllocatedSize >= count * 52)
    for commandBuffer in commandBuffers {
        commitAndWait(commandBuffer)
    }
    await runJobsEnqueuedOnRenderActor()
    #expect(renderer.vertexBufferAllocatedSize == 0)
}

/// Returns once the render actor has run every job that was enqueued on it before the call.
///
/// The render actor's executor is a serial dispatch queue, which runs jobs in the order they are
/// enqueued. A task that this function enqueues therefore runs after them.
@TextRenderActor
private func runJobsEnqueuedOnRenderActor() async {
    await Task { @TextRenderActor in }.value
}

@TextRenderActor
@Test("A frame's command buffer keeps the renderer and its vertex buffer alive until it completes")
func commandBuffersKeepTheRendererAlive() async throws {
    let device = try #require(MTLCreateSystemDefaultDevice())
    let canvas = RenderCanvas(width: 40, height: 40, scale: 2)
    let texture = try canvas.makeTexture(on: device)
    let queue = try #require(device.makeCommandQueue())
    let commandBuffer = try #require(queue.makeCommandBufferWithUnretainedReferences())
    let font = UIFont.systemFont(ofSize: 17)
    let run = GlyphRun(
        font: font,
        glyphs: glyphs(of: "A", in: font),
        positions: [CGPoint(x: 10, y: 30)],
        color: .white
    )
    weak var released: GlyphRenderer?
    do {
        let renderer = try await makeRenderer(on: device)
        released = renderer
        let encoder = try canvas.makeRenderCommandEncoder(drawingInto: texture, in: commandBuffer)
        renderer.render(
            [run],
            viewportSize: canvas.size,
            scale: canvas.scale,
            commandBuffer: commandBuffer,
            turn: 1,
            renderCommandEncoder: encoder
        )
        encoder.endEncoding()
    }
    try #require(released != nil)
    commitAndWait(commandBuffer)
}

/// Commits the buffer and returns after the GPU completes it and every completed handler of the
/// buffer has run.
private func commitAndWait(_ commandBuffer: any MTLCommandBuffer) {
    commandBuffer.commit()
    commandBuffer.waitUntilCompleted()
}

@TextRenderActor
@Test(
    "Frames that the render actor renders one after another without yielding keep at most three vertex buffers"
)
func framesRenderedWithoutYieldingReuseVertexBuffers() async throws {
    let device = try #require(MTLCreateSystemDefaultDevice())
    let renderer = try await makeRenderer(on: device)
    let canvas = RenderCanvas(width: 40, height: 40, scale: 2)
    let run = try largeRun(count: 10_000)
    for _ in 0..<20 {
        _ = try canvas.draw([run], with: renderer, on: device)
    }
    #expect(renderer.vertexBufferAllocatedSize <= 3 << 20)
}

/// Returns a run that repeats one glyph `count` times within the first 30 points of a line.
private func largeRun(count: Int) throws -> GlyphRun {
    let font = UIFont.systemFont(ofSize: 17)
    let glyph = try #require(glyphs(of: "A", in: font).first)
    return GlyphRun(
        font: font,
        glyphs: Array(repeating: glyph, count: count),
        positions: (0..<count).map { CGPoint(x: CGFloat($0 % 30), y: 30) },
        color: .white
    )
}

private func largestDifference(_ drawn: [UInt8], _ expected: [UInt8]) -> Int {
    zip(drawn, expected).map { abs(Int($0) - Int($1)) }.max() ?? 0
}

@TextRenderActor
private func makeRenderer(
    on device: any MTLDevice,
    pageSide: Int = 512,
    depthAttachmentPixelFormat: MTLPixelFormat = .invalid,
    stencilAttachmentPixelFormat: MTLPixelFormat = .invalid
) async throws -> GlyphRenderer {
    let fontInstances = FontInstances()
    let cache = GlyphBitmapCache(fontInstances: fontInstances, totalCostLimit: 1 << 20)
    return try await GlyphRenderer(
        device: device,
        colorPixelFormat: .bgra8Unorm,
        depthAttachmentPixelFormat: depthAttachmentPixelFormat,
        stencilAttachmentPixelFormat: stencilAttachmentPixelFormat,
        sampleCount: 1,
        atlas: GlyphAtlas(device: device, cache: cache, pageSide: pageSide),
        fontInstances: fontInstances
    )
}

private func glyphs(of text: String, in font: UIFont) -> [CGGlyph] {
    let characters = Array(text.utf16)
    var glyphs = [CGGlyph](repeating: 0, count: characters.count)
    CTFontGetGlyphsForCharacters(font as CTFont, characters, &glyphs, characters.count)
    return glyphs.filter { $0 != 0 }
}

/// A transparent BGRA canvas that a renderer draws into and that the expected pixels fill.
@TextRenderActor
private struct RenderCanvas {
    let size: CGSize
    let scale: CGFloat
    let width: Int
    let height: Int

    init(width: CGFloat, height: CGFloat, scale: CGFloat) {
        size = CGSize(width: width, height: height)
        self.scale = scale
        self.width = Int(width * scale)
        self.height = Int(height * scale)
    }

    func makeTexture(on device: any MTLDevice) throws -> any MTLTexture {
        let descriptor = MTLTextureDescriptor.texture2DDescriptor(
            pixelFormat: .bgra8Unorm,
            width: width,
            height: height,
            mipmapped: false
        )
        descriptor.usage = [.renderTarget, .shaderRead]
        descriptor.storageMode = .shared
        return try #require(device.makeTexture(descriptor: descriptor))
    }

    /// Starts a render pass that clears `texture` to transparent black.
    ///
    /// If `depthStencilTexture` is not `nil`, the pass also uses it as its depth attachment and
    /// its stencil attachment, cleared to 0.
    func makeRenderCommandEncoder(
        drawingInto texture: any MTLTexture,
        depthStencilTexture: (any MTLTexture)? = nil,
        in commandBuffer: any MTLCommandBuffer
    ) throws -> any MTLRenderCommandEncoder {
        let pass = MTLRenderPassDescriptor()
        pass.colorAttachments[0].texture = texture
        pass.colorAttachments[0].loadAction = .clear
        pass.colorAttachments[0].clearColor = MTLClearColor(red: 0, green: 0, blue: 0, alpha: 0)
        pass.colorAttachments[0].storeAction = .store
        if let depthStencilTexture {
            pass.depthAttachment.texture = depthStencilTexture
            pass.depthAttachment.loadAction = .clear
            pass.depthAttachment.clearDepth = 0
            pass.stencilAttachment.texture = depthStencilTexture
            pass.stencilAttachment.loadAction = .clear
            pass.stencilAttachment.clearStencil = 0
        }
        return try #require(commandBuffer.makeRenderCommandEncoder(descriptor: pass))
    }

    /// Draws runs into a new texture and returns its BGRA bytes.
    ///
    /// Unless `depthStencilPixelFormat` is `invalid`, the pass also uses a texture of that format
    /// as its depth and stencil attachments. `prepare` sets state on the encoder before the
    /// renderer draws.
    func draw(
        _ runs: [GlyphRun],
        with renderer: GlyphRenderer,
        on device: any MTLDevice,
        depthStencilPixelFormat: MTLPixelFormat = .invalid,
        preparing prepare: (any MTLRenderCommandEncoder) -> Void = { _ in }
    ) throws -> [UInt8] {
        let texture = try makeTexture(on: device)
        var depthStencilTexture: (any MTLTexture)?
        if depthStencilPixelFormat != .invalid {
            let descriptor = MTLTextureDescriptor.texture2DDescriptor(
                pixelFormat: depthStencilPixelFormat,
                width: width,
                height: height,
                mipmapped: false
            )
            descriptor.usage = .renderTarget
            descriptor.storageMode = .private
            let texture = try #require(device.makeTexture(descriptor: descriptor))
            depthStencilTexture = texture
        }
        let queue = try #require(device.makeCommandQueue())
        let commandBuffer = try #require(queue.makeCommandBuffer())
        let encoder = try makeRenderCommandEncoder(
            drawingInto: texture,
            depthStencilTexture: depthStencilTexture,
            in: commandBuffer
        )
        prepare(encoder)
        renderer.render(
            runs,
            viewportSize: size,
            scale: scale,
            commandBuffer: commandBuffer,
            turn: 1,
            renderCommandEncoder: encoder
        )
        encoder.endEncoding()
        commitAndWait(commandBuffer)
        var pixels = [UInt8](repeating: 0, count: width * height * 4)
        texture.getBytes(
            &pixels,
            bytesPerRow: width * 4,
            from: MTLRegionMake2D(0, 0, width, height),
            mipmapLevel: 0
        )
        return pixels
    }

    /// Blends each glyph's bitmap over the pixels at its origin pixel, in the order of the runs.
    ///
    /// Each bitmap blends as premultiplied color over the pixels. An outline glyph's coverage
    /// takes the run's color, with each component clamped to sRGB, and is scaled by the run's
    /// opacity. A color glyph's bitmap blends as it is.
    func expectedPixels(of runs: [GlyphRun]) throws -> [UInt8] {
        var pixels = [UInt8](repeating: 0, count: width * height * 4)
        for run in runs {
            let font = run.font as CTFont
            let count = GlyphRasterizer.numberOfSubpixelPositions(for: font, scale: scale)
            var red: CGFloat = 0
            var green: CGFloat = 0
            var blue: CGFloat = 0
            var alpha: CGFloat = 0
            run.color.getRed(&red, green: &green, blue: &blue, alpha: &alpha)
            let color = [blue, green, red].map { min(max($0, 0), 1) }
            let opacity = min(max(alpha, 0), 1)
            for (glyph, position) in zip(run.glyphs, run.positions) {
                let isColor = GlyphRasterizer.isColorGlyph(glyph, in: font)
                let subpixelPosition =
                    isColor
                    ? 0
                    : GlyphRasterizer.subpixelPosition(
                        forOriginAt: position.x * scale,
                        numberOfPositions: count
                    )
                let bitmap = try #require(
                    GlyphRasterizer.bitmap(
                        of: glyph,
                        in: font,
                        subpixelPosition: subpixelPosition,
                        scale: scale
                    )
                )
                let metrics = bitmap.metrics
                let origin = try #require(metrics.originPixel(forGlyphAt: position, scale: scale))
                for row in 0..<metrics.height {
                    for column in 0..<metrics.width {
                        let x = origin.x + metrics.left + column
                        let y = origin.y - metrics.top + row
                        guard (0..<width).contains(x), (0..<height).contains(y) else {
                            continue
                        }
                        let source: [CGFloat]
                        if metrics.isColor {
                            let start = row * bitmap.bytesPerRow + column * 4
                            source = bitmap.pixels[start..<start + 4].map { CGFloat($0) }
                        } else {
                            let coverage =
                                CGFloat(bitmap.pixels[row * bitmap.bytesPerRow + column]) * opacity
                            source = color.map { $0 * coverage } + [coverage]
                        }
                        let target = (y * width + x) * 4
                        let remaining = 1 - source[3] / 255
                        for channel in 0..<4 {
                            let blended =
                                source[channel] + CGFloat(pixels[target + channel]) * remaining
                            pixels[target + channel] = UInt8(min(max(blended, 0), 255).rounded())
                        }
                    }
                }
            }
        }
        return pixels
    }
}

@Test("The compiled glyph shaders come from the current source and load on this device")
func compiledShadersMatchTheirSource() throws {
    let device = try #require(MTLCreateSystemDefaultDevice())
    let digest = SHA256.hash(data: Data(GlyphShaders.source.utf8))
        .map { String(format: "%02x", $0) }
        .joined()
    #expect(digest == GlyphShaders.librarySourceDigest)
    #if !targetEnvironment(macCatalyst)
        let library = try #require(GlyphShaders.compiledLibrary(device: device))
        #expect(
            Set(library.functionNames) == [
                "glyphVertex", "glyphFragment", "rectangleFragment", "maskedGlyphFragment",
                "maskedRectangleFragment",
            ]
        )
    #endif
}
