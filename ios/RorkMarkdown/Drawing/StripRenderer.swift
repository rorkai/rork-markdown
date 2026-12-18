import CoreVideo
import IOSurface
package import Metal
package import UIKit

/// What one strip of a view draws, in the strip's coordinates.
package struct StripContent: Sendable {
    /// The runs, in points from the view's left edge and the strip's top, with colors that no
    /// longer depend on traits.
    package var runs: [GlyphRun]

    /// The rectangles, in the same coordinates as ``runs`` and with colors resolved the same way.
    package var rectangles: [TextRectangle]

    /// The view's width in points.
    package var width: CGFloat

    /// The strip's height in points, a whole number of pixels.
    package var height: CGFloat

    /// The number of pixels in a point.
    package var scale: CGFloat

    /// The traits that resolve dynamic colors.
    package var traits: UITraitCollection

    /// Creates the content of a strip and resolves its dynamic colors with `traits`.
    ///
    /// A dynamic color's provider can be isolated to the main actor, so the colors resolve here
    /// and the render queue never calls a provider.
    ///
    /// - Parameters:
    ///   - runs: The runs, in points from the view's left edge and the strip's top.
    ///   - rectangles: The rectangles, in the same coordinates as `runs`.
    ///   - width: The view's width in points.
    ///   - height: The strip's height in points, a whole number of pixels.
    ///   - scale: The number of pixels in a point.
    ///   - traits: The traits that resolve dynamic colors.
    @MainActor package init(
        runs: [GlyphRun],
        rectangles: [TextRectangle],
        width: CGFloat,
        height: CGFloat,
        scale: CGFloat,
        traits: UITraitCollection
    ) {
        self.runs = runs.map { run in
            var run = run
            run.color = Self.resolve(run.color, with: traits)
            return run
        }
        self.rectangles = rectangles.map { rectangle in
            var rectangle = rectangle
            rectangle.color = Self.resolve(rectangle.color, with: traits)
            return rectangle
        }
        self.width = width
        self.height = height
        self.scale = scale
        self.traits = traits
    }

    private static func resolve(_ color: UIColor, with traits: UITraitCollection) -> UIColor {
        UIColor(cgColor: color.resolvedColor(with: traits).cgColor)
    }
}

/// A drawn strip, which a layer shows as its contents.
///
/// No one writes to the surface after the GPU finishes it, so any thread can hand it to Core
/// Animation.
package struct StripImage: @unchecked Sendable {
    /// The strip's pixels in BGRA order with premultiplied alpha.
    package let surface: IOSurface

    /// The strip's frame in points, from the view's left edge and the strip's top.
    ///
    /// The strip reaches ``StripRenderer/horizontalMargin`` past a side of the view only when
    /// ink crosses that side.
    package let frame: CGRect

    /// The bytes that the surface holds.
    package let bytes: Int

    /// A number that no other strip of the process has.
    package let serial: UInt64

    /// What the strip draws, which a snapshot draws again with Core Graphics.
    package let content: StripContent
}

/// Draws strips of text with the glyph renderer into textures backed by `IOSurface`.
///
/// Creating the renderer compiles the glyph shaders, so it starts when a view first needs it and
/// is ready later. A device without Metal never gets one.
@TextRenderActor
package final class StripRenderer {
    /// The renderer of the process, or `nil` until ``load()`` creates it.
    package private(set) static var shared: StripRenderer?

    /// How far a strip reaches past a side of the view when ink crosses that side, in points.
    package nonisolated static let horizontalMargin: CGFloat = 64

    /// The longest side in pixels of a texture that Metal creates on every device that the
    /// package supports, which the simulator's limit sets.
    package nonisolated static let maximumPixelWidth: CGFloat = 8_192

    /// Returns whether strips can draw a view.
    ///
    /// - Parameters:
    ///   - width: The view's width in points.
    ///   - scale: The number of pixels in a point.
    /// - Returns: Whether the glyph renderer draws at `scale` and a strip that reaches past both
    ///   sides of the view fits ``maximumPixelWidth``.
    package nonisolated static func draws(width: CGFloat, scale: CGFloat) -> Bool {
        GlyphRenderer.draws(atScale: scale)
            && ((width + 2 * horizontalMargin) * scale).rounded(.up) <= maximumPixelWidth
    }

    /// The renderer that draws the glyphs.
    package let glyphRenderer: GlyphRenderer

    private let device: any MTLDevice
    private let commandQueue: any MTLCommandQueue
    private var turn: UInt64 = 0

    /// The most bytes of glyph bitmaps that wait for the atlas outside it.
    private static let bitmapCostLimit = 4 << 20

    private init(
        device: any MTLDevice,
        commandQueue: any MTLCommandQueue,
        glyphRenderer: GlyphRenderer
    ) {
        self.device = device
        self.commandQueue = commandQueue
        self.glyphRenderer = glyphRenderer
    }

    /// Creates the shared renderer unless it exists.
    ///
    /// - Returns: Whether the renderer exists afterward. It is `false` if the device has no Metal
    ///   or the shaders do not compile.
    package static func load() async -> Bool {
        if shared != nil {
            return true
        }
        guard let device = MTLCreateSystemDefaultDevice(),
            let commandQueue = device.makeCommandQueue()
        else {
            return false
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
            return false
        }
        if shared == nil {
            shared = StripRenderer(
                device: device,
                commandQueue: commandQueue,
                glyphRenderer: glyphRenderer
            )
        }
        return true
    }

    /// Draws a strip and returns once the GPU finishes it.
    ///
    /// - Parameter content: What the strip draws.
    /// - Returns: The strip, or `nil` if the content's scale is not one that the glyph renderer
    ///   draws, its size in pixels is not one that fits a texture, or Metal could not create its
    ///   texture, encode all that it draws or finish it.
    package func render(_ content: StripContent) async -> StripImage? {
        let scale = content.scale
        guard GlyphRenderer.draws(atScale: scale) else {
            return nil
        }
        let ink = glyphRenderer.horizontalInkExtent(
            of: content.runs,
            rectangles: content.rectangles,
            scale: scale
        )
        let left = (ink?.lowerBound ?? 0) < 0 ? Self.horizontalMargin : 0
        let right = (ink?.upperBound ?? 0) > content.width ? Self.horizontalMargin : 0
        let pixelWidth = ((content.width + left + right) * scale).rounded(.up)
        let pixelHeight = (content.height * scale).rounded(.up)
        guard pixelWidth > 0, pixelWidth <= Self.maximumPixelWidth, pixelHeight > 0,
            pixelHeight <= Self.maximumPixelWidth,
            let (surface, texture, bytes) = makeTarget(
                width: Int(pixelWidth),
                height: Int(pixelHeight)
            ),
            let commandBuffer = commandQueue.makeCommandBuffer()
        else {
            return nil
        }
        guard
            let (serial, isEncoded) = encode(
                content,
                shiftedBy: left,
                into: texture,
                commandBuffer: commandBuffer
            )
        else {
            return nil
        }
        let isCompleted = await withCheckedContinuation { continuation in
            commandBuffer.addCompletedHandler { buffer in
                continuation.resume(returning: buffer.status == .completed)
            }
            commandBuffer.commit()
        }
        guard isEncoded, isCompleted else {
            return nil
        }
        return StripImage(
            surface: surface,
            frame: CGRect(
                x: -left,
                y: 0,
                width: pixelWidth / scale,
                height: pixelHeight / scale
            ),
            bytes: bytes,
            serial: serial,
            content: content
        )
    }

    private func makeTarget(
        width: Int,
        height: Int
    ) -> (surface: IOSurface, texture: any MTLTexture, bytes: Int)? {
        let bytesPerRow = (width * 4 + 63) / 64 * 64
        guard
            let surface = IOSurface(properties: [
                .width: width,
                .height: height,
                .bytesPerElement: 4,
                .bytesPerRow: bytesPerRow,
                .pixelFormat: kCVPixelFormatType_32BGRA,
            ])
        else {
            return nil
        }
        let descriptor = MTLTextureDescriptor.texture2DDescriptor(
            pixelFormat: .bgra8Unorm,
            width: width,
            height: height,
            mipmapped: false
        )
        descriptor.usage = [.renderTarget]
        descriptor.storageMode = .shared
        guard
            let texture = device.makeTexture(
                descriptor: descriptor,
                iosurface: unsafeBitCast(surface, to: IOSurfaceRef.self),
                plane: 0
            )
        else {
            return nil
        }
        return (surface, texture, bytesPerRow * height)
    }

    /// Encodes a strip's render pass, and returns the strip's serial and whether the glyph
    /// renderer encoded all that the strip draws, or `nil` if Metal could not create the encoder.
    ///
    /// Once the encoder exists, commit the command buffer even if the glyph renderer failed, so
    /// that the atlas pages that the frame holds become free again.
    private func encode(
        _ content: StripContent,
        shiftedBy dx: CGFloat,
        into texture: any MTLTexture,
        commandBuffer: any MTLCommandBuffer
    ) -> (serial: UInt64, isEncoded: Bool)? {
        let pass = MTLRenderPassDescriptor()
        pass.colorAttachments[0].texture = texture
        pass.colorAttachments[0].loadAction = .clear
        pass.colorAttachments[0].clearColor = MTLClearColor(red: 0, green: 0, blue: 0, alpha: 0)
        pass.colorAttachments[0].storeAction = .store
        guard let encoder = commandBuffer.makeRenderCommandEncoder(descriptor: pass) else {
            return nil
        }
        let runs = content.runs.map { run in
            var run = run
            run.positions = run.positions.map { CGPoint(x: $0.x + dx, y: $0.y) }
            return run
        }
        let rectangles = content.rectangles.map { rectangle in
            var rectangle = rectangle
            rectangle.frame = rectangle.frame.offsetBy(dx: dx, dy: 0)
            return rectangle
        }
        turn += 1
        var isEncoded = false
        content.traits.performAsCurrent {
            isEncoded = glyphRenderer.render(
                runs,
                rectangles: rectangles,
                viewportSize: CGSize(
                    width: CGFloat(texture.width) / content.scale,
                    height: CGFloat(texture.height) / content.scale
                ),
                scale: content.scale,
                commandBuffer: commandBuffer,
                turn: turn,
                renderCommandEncoder: encoder
            )
        }
        encoder.endEncoding()
        return (turn, isEncoded)
    }
}
