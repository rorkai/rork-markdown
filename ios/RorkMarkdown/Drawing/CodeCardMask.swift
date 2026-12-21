package import CoreGraphics
import QuartzCore
import UIKit

/// The coverage of a code card's background, content and border, as Core Animation draws the
/// layer of a card with continuous corners, in an image that stretches over cards of any size.
///
/// A card's layer clips its sublayers to its corners, and Core Animation draws the layer's border
/// over them. The image's red channel holds the coverage of the layer's background, its green
/// channel the coverage that the layer clips its sublayers to, and its blue channel the coverage
/// of its border. Its alpha channel is 255 where the sublayers' coverage is whole and the border
/// covers nothing, and 0 elsewhere.
///
/// The image holds a card's corners, its edges for ``capPixels(cornerRadius:borderWidth:scale:)``
/// from each corner and one row and column between them. It stretches over a card's frame as a resizable
/// image with cap insets does, as ``GlyphShaders/source`` describes. A side of a card shorter than
/// two caps and one pixel has its own image, as long as that side.
///
/// Each image is drawn once for its corner radius, border width, scale and size, and then shared.
package final class CodeCardMask: Sendable {
    /// What an image is drawn for.
    package struct Key: Hashable, Sendable {
        /// The card's corner radius in points.
        package var cornerRadius: CGFloat

        /// The width of the card's border in points.
        package var borderWidth: CGFloat

        /// The number of pixels in a point.
        package var scale: CGFloat

        /// The image's width in pixels.
        package var pixelWidth: Int

        /// The image's height in pixels.
        package var pixelHeight: Int
    }

    /// The channels of the image.
    package enum Channel: Int, Sendable {
        /// The coverage of the card's background.
        case background

        /// The coverage that the card clips its content to.
        case content

        /// The coverage of the card's border.
        case border

        /// Whether the content's coverage is whole and the border covers nothing.
        case inside
    }

    /// What the image is drawn for.
    package let key: Key

    /// The image's pixels, four channels each, from the top row down.
    package let pixels: [UInt8]

    /// The images that cards share, by what each is drawn for.
    @MainActor private static var shared: [Key: CodeCardMask] = [:]

    /// The most images that ``shared`` keeps before it starts over.
    private static let sharedLimit = 32

    private init(key: Key, pixels: [UInt8]) {
        self.key = key
        self.pixels = pixels
    }

    /// An image of one pixel that covers nothing.
    static let empty = CodeCardMask(
        key: Key(cornerRadius: 0, borderWidth: 0, scale: 1, pixelWidth: 1, pixelHeight: 1),
        pixels: [0, 0, 0, 0]
    )

    /// Returns the number of pixels from a corner of a card along each of its edges that the
    /// image holds as they are.
    ///
    /// When Core Animation draws a layer with a continuous corner of a 24-point radius, the edge
    /// pixels next to the corner are whole only from 33.5 points along the edge at 2x and from
    /// 34.3 points at 3x, which is 1.43 radii (iOS 27.2 simulator, 2026-12-21). The caps reach
    /// 1.6 radii or the border's width, whichever is longer, and one pixel, so that the row and
    /// column between them hold the inside of the card.
    ///
    /// - Parameters:
    ///   - cornerRadius: The card's corner radius in points.
    ///   - borderWidth: The width of the card's border in points.
    ///   - scale: The number of pixels in a point.
    /// - Returns: The number of pixels.
    package nonisolated static func capPixels(
        cornerRadius: CGFloat,
        borderWidth: CGFloat,
        scale: CGFloat
    ) -> Int {
        Int((max(0, cornerRadius * 1.6, borderWidth) * scale).rounded(.up)) + 1
    }

    /// The most pixels that an image holds.
    ///
    /// A card whose image would hold more, such as a long card with a corner radius of half its
    /// width, draws in tiles, so the shared images stay small.
    package nonisolated static let maximumPixels = 262_144

    /// Returns the width and height in pixels of the image for cards of a corner radius, border
    /// width and size.
    ///
    /// - Parameters:
    ///   - cornerRadius: The card's corner radius in points.
    ///   - borderWidth: The width of the card's border in points.
    ///   - scale: The number of pixels in a point.
    ///   - pixelWidth: The card's width in pixels.
    ///   - pixelHeight: The card's height in pixels.
    /// - Returns: The image's width and height in pixels.
    package nonisolated static func imageSize(
        cornerRadius: CGFloat,
        borderWidth: CGFloat,
        scale: CGFloat,
        pixelWidth: Int,
        pixelHeight: Int
    ) -> (width: Int, height: Int) {
        let longestSide = CGFloat(max(pixelWidth, pixelHeight)) / scale
        let cap = capPixels(
            cornerRadius: min(cornerRadius, longestSide),
            borderWidth: min(borderWidth, longestSide),
            scale: scale
        )
        let side = 2 * cap + 1
        return (max(1, min(pixelWidth, side)), max(1, min(pixelHeight, side)))
    }

    /// Returns the image for cards of a corner radius, border width and size.
    ///
    /// - Parameters:
    ///   - cornerRadius: The card's corner radius in points.
    ///   - borderWidth: The width of the card's border in points.
    ///   - scale: The number of pixels in a point.
    ///   - pixelWidth: The card's width in pixels.
    ///   - pixelHeight: The card's height in pixels.
    /// - Returns: The image, drawn now unless an earlier card drew it.
    @MainActor
    package static func mask(
        cornerRadius: CGFloat,
        borderWidth: CGFloat,
        scale: CGFloat,
        pixelWidth: Int,
        pixelHeight: Int
    ) -> CodeCardMask {
        let size = imageSize(
            cornerRadius: cornerRadius,
            borderWidth: borderWidth,
            scale: scale,
            pixelWidth: pixelWidth,
            pixelHeight: pixelHeight
        )
        let key = Key(
            cornerRadius: cornerRadius,
            borderWidth: borderWidth,
            scale: scale,
            pixelWidth: size.width,
            pixelHeight: size.height
        )
        if let mask = shared[key] {
            return mask
        }
        if shared.count >= sharedLimit {
            shared.removeAll()
        }
        let mask = CodeCardMask(key: key, pixels: draw(key))
        shared[key] = mask
        return mask
    }

    /// Draws an image's channels with Core Animation.
    @MainActor
    private static func draw(_ key: Key) -> [UInt8] {
        let size = CGSize(
            width: CGFloat(key.pixelWidth) / key.scale,
            height: CGFloat(key.pixelHeight) / key.scale
        )
        func card() -> CALayer {
            let layer = CALayer()
            layer.frame = CGRect(origin: .zero, size: size)
            layer.cornerCurve = .continuous
            layer.cornerRadius = key.cornerRadius
            layer.masksToBounds = true
            return layer
        }
        let background = card()
        background.backgroundColor = UIColor.white.cgColor
        let content = card()
        let filling = CALayer()
        filling.frame = content.bounds.insetBy(dx: -1, dy: -1)
        filling.backgroundColor = UIColor.white.cgColor
        content.addSublayer(filling)
        let border = card()
        border.borderWidth = key.borderWidth
        border.borderColor = UIColor.white.cgColor
        let count = key.pixelWidth * key.pixelHeight
        var pixels = [UInt8](repeating: 0, count: count * 4)
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        for (channel, layer) in [background, content, border].enumerated() {
            let alpha = coverage(of: layer, key: key)
            for index in 0..<min(count, alpha.count) {
                pixels[index * 4 + channel] = alpha[index]
            }
        }
        CATransaction.commit()
        for index in 0..<count {
            let isInside =
                pixels[index * 4 + Channel.content.rawValue] == 255
                && pixels[index * 4 + Channel.border.rawValue] == 0
            pixels[index * 4 + Channel.inside.rawValue] = isInside ? 255 : 0
        }
        return pixels
    }

    /// Returns the alpha that `render(in:)` of a layer draws, one byte for each pixel.
    @MainActor
    private static func coverage(of layer: CALayer, key: Key) -> [UInt8] {
        let width = key.pixelWidth
        let height = key.pixelHeight
        var pixels = [UInt8](repeating: 0, count: width * height * 4)
        pixels.withUnsafeMutableBytes { buffer in
            guard
                let context = CGContext(
                    data: buffer.baseAddress,
                    width: width,
                    height: height,
                    bitsPerComponent: 8,
                    bytesPerRow: width * 4,
                    space: CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB(),
                    bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
                )
            else {
                return
            }
            context.translateBy(x: 0, y: CGFloat(height))
            context.scaleBy(x: key.scale, y: -key.scale)
            layer.render(in: context)
        }
        return stride(from: 3, to: pixels.count, by: 4).map { pixels[$0] }
    }

    /// Returns the pixel of the image that stretches over a pixel of a card, along one side.
    ///
    /// - Parameters:
    ///   - pixel: The pixel of the card, from its left or top edge.
    ///   - cardSide: The card's width or height in pixels.
    ///   - imageSide: The image's width or height in pixels.
    /// - Returns: The pixel of the image along the same side.
    package nonisolated static func imagePixel(_ pixel: Int, cardSide: Int, imageSide: Int) -> Int {
        let center = imageSide / 2
        let tail = imageSide - 1 - center
        if pixel < center {
            return pixel
        }
        if pixel > cardSide - 1 - tail {
            return pixel - (cardSide - imageSide)
        }
        return center
    }

    /// Returns a channel of the image stretched over part of a card, as a gray image for
    /// `clip(to:mask:)`, or `nil` if Core Graphics creates none.
    ///
    /// - Parameters:
    ///   - channel: The channel.
    ///   - cardWidth: The card's width in pixels.
    ///   - cardHeight: The card's height in pixels.
    ///   - columns: The card's columns of pixels that the image holds, from its left edge.
    ///   - rows: The card's rows of pixels that the image holds, from its top edge.
    /// - Returns: The image, from the top row down.
    package func image(
        of channel: Channel,
        cardWidth: Int,
        cardHeight: Int,
        columns: Range<Int>,
        rows: Range<Int>
    ) -> CGImage? {
        let width = columns.count
        let height = rows.count
        guard width > 0, height > 0 else {
            return nil
        }
        let imageColumns = columns.map {
            Self.imagePixel($0, cardSide: cardWidth, imageSide: key.pixelWidth)
        }
        var gray = [UInt8](repeating: 0, count: width * height)
        for (y, row) in rows.enumerated() {
            let imageRow = Self.imagePixel(row, cardSide: cardHeight, imageSide: key.pixelHeight)
            let start = imageRow * key.pixelWidth
            for (x, column) in imageColumns.enumerated() {
                gray[y * width + x] = pixels[(start + column) * 4 + channel.rawValue]
            }
        }
        guard let provider = CGDataProvider(data: Data(gray) as CFData) else {
            return nil
        }
        return CGImage(
            width: width,
            height: height,
            bitsPerComponent: 8,
            bitsPerPixel: 8,
            bytesPerRow: width,
            space: CGColorSpaceCreateDeviceGray(),
            bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.none.rawValue),
            provider: provider,
            decode: nil,
            shouldInterpolate: false,
            intent: .defaultIntent
        )
    }

    /// The image's ``Channel/inside`` channel as the alpha of a white image, for the mask of a
    /// layer that stretches it with `contentsCenter`, or `nil` if Core Graphics creates none.
    package var insideImage: CGImage? {
        var white = pixels
        for index in stride(from: 0, to: white.count, by: 4) {
            let alpha = white[index + Channel.inside.rawValue]
            white[index] = alpha
            white[index + 1] = alpha
            white[index + 2] = alpha
        }
        guard let provider = CGDataProvider(data: Data(white) as CFData) else {
            return nil
        }
        return CGImage(
            width: key.pixelWidth,
            height: key.pixelHeight,
            bitsPerComponent: 8,
            bitsPerPixel: 32,
            bytesPerRow: key.pixelWidth * 4,
            space: CGColorSpace(name: CGColorSpace.sRGB) ?? CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue),
            provider: provider,
            decode: nil,
            shouldInterpolate: false,
            intent: .defaultIntent
        )
    }
}
