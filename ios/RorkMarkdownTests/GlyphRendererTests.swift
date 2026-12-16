import CoreText
import Metal
import RorkMarkdown
import Testing
import UIKit

@MainActor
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

@MainActor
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
    #expect(try canvas.draw(runs.reversed(), with: fresh, on: device) != drawn)
}

@MainActor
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
            renderCommandEncoder: encoder
        )
        encoder.endEncoding()
    }
    try #require(released != nil)
    commitAndWait(commandBuffer)
}

private func commitAndWait(_ commandBuffer: any MTLCommandBuffer) {
    commandBuffer.commit()
    commandBuffer.waitUntilCompleted()
}

@MainActor
private func makeRenderer(on device: any MTLDevice, pageSide: Int = 512) async throws
    -> GlyphRenderer
{
    let fontInstances = FontInstances()
    let cache = GlyphBitmapCache(fontInstances: fontInstances, totalCostLimit: 1 << 20)
    return try await GlyphRenderer(
        device: device,
        colorPixelFormat: .bgra8Unorm,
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
@MainActor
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
    func makeRenderCommandEncoder(
        drawingInto texture: any MTLTexture,
        in commandBuffer: any MTLCommandBuffer
    ) throws -> any MTLRenderCommandEncoder {
        let pass = MTLRenderPassDescriptor()
        pass.colorAttachments[0].texture = texture
        pass.colorAttachments[0].loadAction = .clear
        pass.colorAttachments[0].clearColor = MTLClearColor(red: 0, green: 0, blue: 0, alpha: 0)
        pass.colorAttachments[0].storeAction = .store
        return try #require(commandBuffer.makeRenderCommandEncoder(descriptor: pass))
    }

    func draw(_ runs: [GlyphRun], with renderer: GlyphRenderer, on device: any MTLDevice) throws
        -> [UInt8]
    {
        let texture = try makeTexture(on: device)
        let queue = try #require(device.makeCommandQueue())
        let commandBuffer = try #require(queue.makeCommandBuffer())
        let encoder = try makeRenderCommandEncoder(drawingInto: texture, in: commandBuffer)
        renderer.render(
            runs,
            viewportSize: size,
            scale: scale,
            commandBuffer: commandBuffer,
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

    /// Places each glyph's bitmap at its origin pixel, in the run's color.
    ///
    /// The glyphs do not overlap, so placing a bitmap is the same as blending it.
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
                        let target = (y * width + x) * 4
                        if metrics.isColor {
                            let source = row * bitmap.bytesPerRow + column * 4
                            pixels[target..<target + 4] = bitmap.pixels[source..<source + 4]
                        } else {
                            let coverage = CGFloat(bitmap.pixels[row * bitmap.bytesPerRow + column])
                            pixels[target] = UInt8((blue * coverage).rounded())
                            pixels[target + 1] = UInt8((green * coverage).rounded())
                            pixels[target + 2] = UInt8((red * coverage).rounded())
                            pixels[target + 3] = UInt8((alpha * coverage).rounded())
                        }
                    }
                }
            }
        }
        return pixels
    }
}
