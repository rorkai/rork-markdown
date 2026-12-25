import CoreGraphics
import RorkMarkdown
import UIKit

/// A drawing of a block on a transparent bitmap that leaves room around the block, so ink that
/// falls outside the block's frame still shows.
struct InkCanvas: Equatable {
    /// Pixels per point.
    static let scale: CGFloat = 2

    /// The room in points on each side of the block.
    static let margin: CGFloat = 40

    /// The smallest alpha that counts as ink, which leaves out the faintest antialiasing.
    static let inkAlpha: UInt8 = 24

    let pixelWidth: Int
    let pixelHeight: Int

    /// The canvas's pixels per point.
    let scale: CGFloat

    /// The pixels as RGBA, premultiplied, from the top row down.
    let pixels: [UInt8]

    /// Draws into a new canvas for a block of the given size.
    init(width: CGFloat, height: CGFloat, scale: CGFloat = Self.scale, draw: (CGContext) -> Void) {
        self.scale = scale
        pixelWidth = Int(((width + 2 * Self.margin) * scale).rounded(.up))
        pixelHeight = Int(((height + 2 * Self.margin) * scale).rounded(.up))
        var pixels = [UInt8](repeating: 0, count: pixelWidth * pixelHeight * 4)
        let width = pixelWidth
        let height = pixelHeight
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
            context.scaleBy(x: scale, y: -scale)
            context.translateBy(x: Self.margin, y: Self.margin)
            draw(context)
        }
        self.pixels = pixels
    }

    /// Draws a whole block.
    init(
        _ layout: CoreBlockLayout,
        traits: UITraitCollection = .standard,
        scale: CGFloat = Self.scale
    ) {
        self.init(width: layout.width, height: layout.height, scale: scale) { context in
            layout.draw(lines: layout.lines.indices, in: context, for: traits)
        }
    }

    /// Draws a whole block that TextKit 2 lays out.
    init(_ layout: TextKitLayout, traits: UITraitCollection = .standard) {
        self.init(width: layout.width, height: layout.height) { context in
            layout.draw(in: context, for: traits)
        }
    }

    /// Draws one line of a block.
    init(_ layout: CoreBlockLayout, line: Int, traits: UITraitCollection = .standard) {
        self.init(width: layout.width, height: layout.height) { context in
            layout.draw(lines: line..<(line + 1), in: context, for: traits)
        }
    }

    /// The rectangle in the block's points that holds all ink, or `nil` when nothing is inked.
    var inkBounds: CGRect? {
        var top = Int.max
        var bottom = Int.min
        var left = Int.max
        var right = Int.min
        for row in 0..<pixelHeight {
            let start = row * pixelWidth * 4
            for column in 0..<pixelWidth where pixels[start + column * 4 + 3] >= Self.inkAlpha {
                top = min(top, row)
                bottom = max(bottom, row)
                left = min(left, column)
                right = max(right, column)
            }
        }
        guard top <= bottom else {
            return nil
        }
        return CGRect(
            x: CGFloat(left) / scale - Self.margin,
            y: CGFloat(top) / scale - Self.margin,
            width: CGFloat(right - left + 1) / scale,
            height: CGFloat(bottom - top + 1) / scale
        )
    }

    /// The mean of the red, green and blue channels over every inked pixel, from 0 to 255.
    var meanInkBrightness: Double {
        var total = 0
        var count = 0
        for offset in stride(from: 0, to: pixels.count, by: 4)
        where pixels[offset + 3] >= Self.inkAlpha {
            let alpha = Int(pixels[offset + 3])
            let channels = Int(pixels[offset]) + Int(pixels[offset + 1]) + Int(pixels[offset + 2])
            total += channels * 255 / (3 * alpha)
            count += 1
        }
        return count == 0 ? 0 : Double(total) / Double(count)
    }

    /// The number of pixels that differ between two canvases of the same size.
    func differingPixels(from other: InkCanvas) -> Int {
        guard pixelWidth == other.pixelWidth, pixelHeight == other.pixelHeight else {
            return Int.max
        }
        var count = 0
        for offset in stride(from: 0, to: pixels.count, by: 4)
        where pixels[offset..<(offset + 4)] != other.pixels[offset..<(offset + 4)] {
            count += 1
        }
        return count
    }
}

extension UITraitCollection {
    /// Light appearance at the default text size.
    static let standard = traits(.light, .large)

    /// Returns traits with an appearance and a text size, at the canvas's scale.
    static func traits(
        _ style: UIUserInterfaceStyle,
        _ size: UIContentSizeCategory
    ) -> UITraitCollection {
        UITraitCollection(userInterfaceStyle: style)
            .replacing(UITraitPreferredContentSizeCategory.self, value: size)
            .replacing(UITraitDisplayScale.self, value: InkCanvas.scale)
    }
}
