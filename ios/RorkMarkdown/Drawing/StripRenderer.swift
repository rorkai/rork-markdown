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

    /// The cards of code blocks that the strip draws over its runs and rectangles, from the top.
    package var cards: [CodeCard]

    /// The card of a code block that a strip draws, with colors that no longer depend on traits.
    ///
    /// The strip draws the card's background, then its code, then its border, each through the
    /// channel of ``mask`` that Core Animation draws it through on the card's layer. The code
    /// draws only within ``codeArea``, as the card's scroll view clips it.
    package struct CodeCard: Sendable {
        /// The card's frame in points from the view's left edge and the strip's top, with its
        /// edges on whole pixels.
        package var frame: CGRect

        /// The part of the card that the code draws in, below the row with the code's language,
        /// in the same coordinates as ``frame``.
        package var codeArea: CGRect

        /// The coverage of the card's background, content and border.
        package var mask: CodeCardMask

        /// The color of the card's background.
        package var background: UIColor

        /// The color of the card's border.
        package var border: UIColor

        /// The runs of the card's code, in the strip's coordinates.
        package var runs: [GlyphRun]

        /// The rectangles of the card's code, in the strip's coordinates.
        package var rectangles: [TextRectangle]

        /// Describes a card that a strip draws.
        ///
        /// - Parameters:
        ///   - frame: The card's frame in points from the view's left edge and the strip's top,
        ///     with its edges on whole pixels.
        ///   - codeArea: The part of the card that the code draws in, in the same coordinates as
        ///     `frame`.
        ///   - mask: The coverage of the card's background, content and border.
        ///   - background: The color of the card's background.
        ///   - border: The color of the card's border.
        ///   - runs: The runs of the card's code, in the strip's coordinates.
        ///   - rectangles: The rectangles of the card's code, in the strip's coordinates.
        package init(
            frame: CGRect,
            codeArea: CGRect,
            mask: CodeCardMask,
            background: UIColor,
            border: UIColor,
            runs: [GlyphRun],
            rectangles: [TextRectangle]
        ) {
            self.frame = frame
            self.codeArea = codeArea
            self.mask = mask
            self.background = background
            self.border = border
            self.runs = runs
            self.rectangles = rectangles
        }
    }

    /// Creates the content of a strip and resolves its dynamic colors with `traits`.
    ///
    /// A dynamic color's provider can be isolated to the main actor, so the colors resolve here
    /// and the render queue never calls a provider.
    ///
    /// - Parameters:
    ///   - runs: The runs, in points from the view's left edge and the strip's top.
    ///   - rectangles: The rectangles, in the same coordinates as `runs`.
    ///   - cards: The cards of code blocks that the strip draws over `runs` and `rectangles`.
    ///   - width: The view's width in points.
    ///   - height: The strip's height in points, a whole number of pixels.
    ///   - scale: The number of pixels in a point.
    ///   - traits: The traits that resolve dynamic colors.
    @MainActor package init(
        runs: [GlyphRun],
        rectangles: [TextRectangle],
        cards: [CodeCard] = [],
        width: CGFloat,
        height: CGFloat,
        scale: CGFloat,
        traits: UITraitCollection
    ) {
        self.runs = Self.resolve(runs, with: traits)
        self.rectangles = Self.resolve(rectangles, with: traits)
        self.cards = cards.map { card in
            var card = card
            card.background = Self.resolve(card.background, with: traits)
            card.border = Self.resolve(card.border, with: traits)
            card.runs = Self.resolve(card.runs, with: traits)
            card.rectangles = Self.resolve(card.rectangles, with: traits)
            return card
        }
        self.width = width
        self.height = height
        self.scale = scale
        self.traits = traits
    }

    private static func resolve(_ color: UIColor, with traits: UITraitCollection) -> UIColor {
        UIColor(cgColor: color.resolvedColor(with: traits).cgColor)
    }

    private static func resolve(_ runs: [GlyphRun], with traits: UITraitCollection) -> [GlyphRun] {
        runs.map { run in
            var run = run
            run.color = resolve(run.color, with: traits)
            return run
        }
    }

    private static func resolve(
        _ rectangles: [TextRectangle],
        with traits: UITraitCollection
    ) -> [TextRectangle] {
        rectangles.map { rectangle in
            var rectangle = rectangle
            rectangle.color = resolve(rectangle.color, with: traits)
            return rectangle
        }
    }
}

extension StripContent.CodeCard {
    /// Draws the card with Core Graphics, as a strip draws it with Metal.
    ///
    /// - Parameters:
    ///   - scale: The number of pixels in a point.
    ///   - context: A context whose user space starts at the top left of the strip, with y
    ///     growing downward. Its graphics state is the same after the call.
    package func draw(scale: CGFloat, in context: CGContext) {
        let shown = frame.intersection(context.boundingBoxOfClipPath)
        guard !shown.isNull, !shown.isEmpty else {
            return
        }
        let cardWidth = Int((frame.width * scale).rounded())
        let cardHeight = Int((frame.height * scale).rounded())
        let left = max(0, Int(((shown.minX - frame.minX) * scale).rounded(.down)))
        let right = min(cardWidth, Int(((shown.maxX - frame.minX) * scale).rounded(.up)))
        let top = max(0, Int(((shown.minY - frame.minY) * scale).rounded(.down)))
        let bottom = min(cardHeight, Int(((shown.maxY - frame.minY) * scale).rounded(.up)))
        guard left < right, top < bottom else {
            return
        }
        let area = CGRect(
            x: frame.minX + CGFloat(left) / scale,
            y: frame.minY + CGFloat(top) / scale,
            width: CGFloat(right - left) / scale,
            height: CGFloat(bottom - top) / scale
        )
        let layers: [(CodeCardMask.Channel, (CGContext) -> Void)] = [
            (
                .background,
                { context in
                    context.setFillColor(background.cgColor)
                    context.fill(area)
                }
            ),
            (
                .content,
                { context in
                    context.clip(to: codeArea)
                    GlyphRenderer.draw(runs, rectangles: rectangles, in: context)
                }
            ),
            (
                .border,
                { context in
                    context.setFillColor(border.cgColor)
                    context.fill(area)
                }
            ),
        ]
        for (channel, drawLayer) in layers {
            guard
                let image = mask.image(
                    of: channel,
                    cardWidth: cardWidth,
                    cardHeight: cardHeight,
                    columns: left..<right,
                    rows: top..<bottom
                )
            else {
                continue
            }
            context.saveGState()
            let flip = area.minY + area.maxY
            context.translateBy(x: 0, y: flip)
            context.scaleBy(x: 1, y: -1)
            context.clip(to: area, mask: image)
            context.scaleBy(x: 1, y: -1)
            context.translateBy(x: 0, y: -flip)
            drawLayer(context)
            context.restoreGState()
        }
    }
}

/// A drawn strip, which a layer shows as its contents.
///
/// No one writes to the surface while a layer may show it, so any thread can hand it to Core
/// Animation. The surface of a strip is never written again after the GPU finishes it. The
/// surface of a ``RenderTarget`` is written again only once no layer shows it and Core Animation
/// no longer uses it, as the target requires.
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

/// A surface that renders draw into again and again, such as an image of a card's code that a
/// layer shows while the card scrolls sideways.
///
/// Render into a target only while no layer shows its surface and Core Animation no longer uses
/// it, as `IOSurfaceIsInUse` tells.
package final class RenderTarget: @unchecked Sendable {
    /// The target's pixels in BGRA order with premultiplied alpha.
    package let surface: IOSurface

    /// The texture that renders draw into, which shares the surface's memory.
    let texture: any MTLTexture

    /// The bytes that the surface holds.
    package let bytes: Int

    /// The target's width in pixels.
    package let pixelWidth: Int

    /// The target's height in pixels.
    package let pixelHeight: Int

    init(surface: IOSurface, texture: any MTLTexture, bytes: Int) {
        self.surface = surface
        self.texture = texture
        self.bytes = bytes
        pixelWidth = texture.width
        pixelHeight = texture.height
    }

    /// Whether Core Animation or another user of the surface still holds it.
    package var isInUse: Bool {
        IOSurfaceIsInUse(unsafeBitCast(surface, to: IOSurfaceRef.self))
    }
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

    /// The textures of the cards' masks that strips drew last, by what each mask is drawn for.
    private var maskTextures: [CodeCardMask.Key: any MTLTexture] = [:]

    /// The most textures of masks that the renderer keeps before it starts over.
    private static let maskTextureLimit = 32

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

    /// Draws content into a target and returns once the GPU finishes it.
    ///
    /// The content draws without the margins that a strip adds for ink past the view's sides,
    /// into a target as large as the content.
    ///
    /// - Parameters:
    ///   - content: What the image draws, as wide as ``StripContent/width`` and as tall as
    ///     ``StripContent/height``.
    ///   - target: A target that the call may draw into again, or `nil` to create one. The call
    ///     creates another if this one's size is not the content's.
    /// - Returns: The target that the call drew into and the image, or `nil` if the content's
    ///   scale is not one that the glyph renderer draws, its size in pixels is not one that fits
    ///   a texture, or Metal could not create the target, encode all that it draws or finish it.
    package func render(
        _ content: StripContent,
        reusing target: RenderTarget?
    ) async -> (target: RenderTarget, image: StripImage)? {
        let scale = content.scale
        let pixelWidth = (content.width * scale).rounded(.up)
        let pixelHeight = (content.height * scale).rounded(.up)
        guard GlyphRenderer.draws(atScale: scale), pixelWidth > 0,
            pixelWidth <= Self.maximumPixelWidth, pixelHeight > 0,
            pixelHeight <= Self.maximumPixelWidth
        else {
            return nil
        }
        var drawn = target
        if drawn?.pixelWidth != Int(pixelWidth) || drawn?.pixelHeight != Int(pixelHeight) {
            drawn = makeTarget(width: Int(pixelWidth), height: Int(pixelHeight)).map {
                RenderTarget(surface: $0.surface, texture: $0.texture, bytes: $0.bytes)
            }
        }
        guard let drawn, let commandBuffer = commandQueue.makeCommandBuffer(),
            let (serial, isEncoded) = encode(
                content,
                shiftedBy: 0,
                into: drawn.texture,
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
        let image = StripImage(
            surface: drawn.surface,
            frame: CGRect(x: 0, y: 0, width: pixelWidth / scale, height: pixelHeight / scale),
            bytes: drawn.bytes,
            serial: serial,
            content: content
        )
        return (drawn, image)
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
        let runs = content.runs.map { $0.offsetBy(dx: dx, dy: 0) }
        let rectangles = content.rectangles.map { rectangle in
            var rectangle = rectangle
            rectangle.frame = rectangle.frame.offsetBy(dx: dx, dy: 0)
            return rectangle
        }
        turn += 1
        var isEncoded = false
        let viewportSize = CGSize(
            width: CGFloat(texture.width) / content.scale,
            height: CGFloat(texture.height) / content.scale
        )
        content.traits.performAsCurrent {
            isEncoded = glyphRenderer.render(
                runs,
                rectangles: rectangles,
                viewportSize: viewportSize,
                scale: content.scale,
                commandBuffer: commandBuffer,
                turn: turn,
                renderCommandEncoder: encoder
            )
            for card in content.cards {
                let isCardEncoded = encode(
                    card,
                    shiftedBy: dx,
                    viewportSize: viewportSize,
                    scale: content.scale,
                    commandBuffer: commandBuffer,
                    encoder: encoder
                )
                isEncoded = isEncoded && isCardEncoded
            }
        }
        encoder.endEncoding()
        return (turn, isEncoded)
    }

    /// Encodes a card's background, code and border, each through its channel of the card's
    /// mask, and returns whether the glyph renderer encoded all of them.
    private func encode(
        _ card: StripContent.CodeCard,
        shiftedBy dx: CGFloat,
        viewportSize: CGSize,
        scale: CGFloat,
        commandBuffer: any MTLCommandBuffer,
        encoder: any MTLRenderCommandEncoder
    ) -> Bool {
        guard let image = maskTexture(for: card.mask) else {
            return false
        }
        let frame = card.frame.offsetBy(dx: dx, dy: 0)
        let runs = card.runs.map { $0.offsetBy(dx: dx, dy: 0) }
        let rectangles = card.rectangles.map { rectangle in
            var rectangle = rectangle
            rectangle.frame = rectangle.frame.offsetBy(dx: dx, dy: 0)
            return rectangle
        }
        var layers: [(CodeCardMask.Channel, [GlyphRun], [TextRectangle])] = []
        if card.background.cgColor.alpha > 0 {
            layers.append(
                (
                    .background, [],
                    [TextRectangle(kind: .rule, frame: frame, color: card.background)]
                )
            )
        }
        if !runs.isEmpty || !rectangles.isEmpty {
            layers.append((.content, runs, rectangles))
        }
        if card.border.cgColor.alpha > 0 {
            layers.append(
                (.border, [], [TextRectangle(kind: .rule, frame: frame, color: card.border)])
            )
        }
        let pixelWidth = Int((viewportSize.width * scale).rounded())
        let pixelHeight = Int((viewportSize.height * scale).rounded())
        let whole = MTLScissorRect(x: 0, y: 0, width: pixelWidth, height: pixelHeight)
        var isEncoded = true
        for (channel, runs, rectangles) in layers {
            var scissor = whole
            if channel == .content {
                let area = card.codeArea.offsetBy(dx: dx, dy: 0)
                let left = min(max(0, Int((area.minX * scale).rounded())), pixelWidth)
                let top = min(max(0, Int((area.minY * scale).rounded())), pixelHeight)
                let right = min(max(left, Int((area.maxX * scale).rounded())), pixelWidth)
                let bottom = min(max(top, Int((area.maxY * scale).rounded())), pixelHeight)
                guard left < right, top < bottom else {
                    continue
                }
                scissor = MTLScissorRect(x: left, y: top, width: right - left, height: bottom - top)
            }
            encoder.setScissorRect(scissor)
            defer { encoder.setScissorRect(whole) }
            let isLayerEncoded = glyphRenderer.render(
                runs,
                rectangles: rectangles,
                mask: GlyphMask(frame: frame, image: image, channel: channel.rawValue),
                viewportSize: viewportSize,
                scale: scale,
                commandBuffer: commandBuffer,
                turn: turn,
                renderCommandEncoder: encoder
            )
            isEncoded = isEncoded && isLayerEncoded
        }
        return isEncoded
    }

    /// Returns the texture of a card's mask, which the renderer creates the first time that a
    /// strip draws through it, or `nil` if Metal creates none.
    private func maskTexture(for mask: CodeCardMask) -> (any MTLTexture)? {
        if let texture = maskTextures[mask.key] {
            return texture
        }
        let width = mask.key.pixelWidth
        let height = mask.key.pixelHeight
        let descriptor = MTLTextureDescriptor.texture2DDescriptor(
            pixelFormat: .rgba8Unorm,
            width: width,
            height: height,
            mipmapped: false
        )
        descriptor.usage = [.shaderRead]
        descriptor.storageMode = .shared
        guard let texture = device.makeTexture(descriptor: descriptor) else {
            return nil
        }
        mask.pixels.withUnsafeBytes { bytes in
            guard let base = bytes.baseAddress else {
                return
            }
            texture.replace(
                region: MTLRegionMake2D(0, 0, width, height),
                mipmapLevel: 0,
                withBytes: base,
                bytesPerRow: width * 4
            )
        }
        if maskTextures.count >= Self.maskTextureLimit {
            maskTextures.removeAll()
        }
        maskTextures[mask.key] = texture
        return texture
    }
}
