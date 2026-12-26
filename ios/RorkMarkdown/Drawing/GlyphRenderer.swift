package import CoreText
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

/// Draws glyph runs and rectangles with Core Graphics.
package enum GlyphRenderer {
    /// Draws backgrounds, then the glyphs of some runs, and then every other rectangle.
    ///
    /// Glyphs draw with `CTFontDrawGlyphs`, as TextKit draws them. Each run draws from its line's
    /// origin, as TextKit draws a line, so a color glyph's image lands where TextKit puts it. The
    /// text matrix flips y, so the glyph positions go to Core Text from that origin with y negated.
    /// If the context neither rotates nor shears user space, the left and right edges of a
    /// background move left to whole pixels of its device space. Otherwise backgrounds draw where
    /// the rectangles are. Dynamic colors resolve with the current trait collection, so call this
    /// method inside `performAsCurrent(_:)` of the traits to draw with.
    ///
    /// - Parameters:
    ///   - runs: The runs to draw, in points from the top left of the drawn area.
    ///   - rectangles: The rectangles to draw, in the same coordinates. Backgrounds draw below
    ///     every glyph and the other rectangles above, each in the order of the array.
    ///   - context: A context whose user space starts at the top left of the drawn area, with y
    ///     growing downward, as in a UIKit drawing context. Its graphics state and text matrix
    ///     are the same after the call.
    package static func draw(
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
    private static func draw(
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

    /// Returns a color in sRGB with each component clamped to it, and black for a pattern color.
    private static func cgColor(of color: UIColor) -> CGColor {
        let components = components(of: color)
        return CGColor(
            srgbRed: CGFloat(components.x),
            green: CGFloat(components.y),
            blue: CGFloat(components.z),
            alpha: CGFloat(components.w)
        )
    }

    private static func components(of color: UIColor) -> SIMD4<Float> {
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
