import CoreGraphics
package import CoreText

/// Identifies the bitmap of a glyph at one subpixel position and scale.
package struct GlyphKey: Hashable, Sendable {
    /// The identifier of the glyph's font in ``FontInstances``.
    package var fontInstance: UInt32

    /// The glyph's index in its font.
    package var glyph: CGGlyph

    /// The index of the horizontal subpixel position.
    ///
    /// ``GlyphRasterizer/subpixelPosition(forOriginAt:numberOfPositions:)`` returns it for an
    /// outline glyph. A color glyph always has position 0.
    package var subpixelPosition: UInt8

    /// Where a color glyph's image lies within its pixel, which the origin of the glyph's line
    /// decides, and zero for an outline glyph.
    ///
    /// ``GlyphRasterizer/imageSubpixelPosition(forLineAt:scale:)`` returns it.
    package var imageSubpixelPosition: ImageSubpixelPosition

    /// The number of device pixels in a point.
    package var scale: UInt8

    /// Creates the key of a glyph bitmap.
    ///
    /// Leave `subpixelPosition` at 0 for a color glyph. For an outline glyph, pass the position
    /// that ``GlyphRasterizer/subpixelPosition(forOriginAt:numberOfPositions:)`` returns for the
    /// glyph's origin. Leave `imageSubpixelPosition` at zero for an outline glyph.
    package init(
        fontInstance: UInt32,
        glyph: CGGlyph,
        subpixelPosition: UInt8 = 0,
        imageSubpixelPosition: ImageSubpixelPosition = .zero,
        scale: UInt8
    ) {
        self.fontInstance = fontInstance
        self.glyph = glyph
        self.subpixelPosition = subpixelPosition
        self.imageSubpixelPosition = imageSubpixelPosition
        self.scale = scale
    }
}

/// How far a color glyph's image lies from the pixel grid, counted in halves of
/// 1/``GlyphRasterizer/imageSubpixelSteps`` of a device pixel.
///
/// Core Graphics moves a color glyph's image to a whole number of pixels from the point that it
/// draws from, so the image lies as far from the grid as that point does. TextKit draws each line
/// from the line's origin on its baseline, and Core Graphics resamples the image for that
/// distance. A 17-point image changed only in steps of 1/256 of a pixel, and one that lies exactly
/// on a step can come out differently from one between two steps. A 58-point image at a scale of 3
/// changed by up to 47 levels in a row or a column between distances 1/65,536 of a pixel apart
/// (iOS 27.2 simulator, 2026-12-19). An even count therefore means a distance on a step, and an
/// odd count stands for every distance between the steps on either side of it.
package struct ImageSubpixelPosition: Hashable, Sendable {
    /// How far right of the left edge of its pixel the line's origin lies.
    package var x: UInt32

    /// How far above the bottom edge of its pixel the line's origin lies.
    package var y: UInt32

    /// The position of an image that lies on the grid.
    package static let zero = ImageSubpixelPosition(x: 0, y: 0)

    /// Creates a position from its counts of half steps.
    package init(x: UInt32, y: UInt32) {
        self.x = x
        self.y = y
    }
}

/// Identifies the coverage bitmap of a task box, a check mark or a bullet at one place within a
/// pixel and one scale.
package struct ListMarkerKey: Hashable, Sendable {
    /// What the bitmap draws, which is a task box, a check mark or a bullet.
    package var kind: TextRectangle.Kind

    /// The width of the rectangle that the bitmap draws in, in points.
    package var width: CGFloat

    /// The height of the rectangle that the bitmap draws in, in points.
    package var height: CGFloat

    /// How far right of the left edge of its pixel the rectangle's left edge lies, in device
    /// pixels.
    package var x: CGFloat

    /// How far below the top edge of its pixel the rectangle's top edge lies, in device pixels.
    package var y: CGFloat

    /// The number of device pixels in a point.
    package var scale: UInt8

    /// Creates the key of the bitmap of a list item's marker.
    package init(
        kind: TextRectangle.Kind,
        width: CGFloat,
        height: CGFloat,
        x: CGFloat,
        y: CGFloat,
        scale: UInt8
    ) {
        self.kind = kind
        self.width = width
        self.height = height
        self.x = x
        self.y = y
        self.scale = scale
    }
}

/// The size of a glyph's bitmap and where it goes relative to the glyph's origin.
package struct GlyphMetrics: Equatable, Sendable {
    /// The width in device pixels.
    ///
    /// A glyph without ink, such as a space, has a width of zero.
    package var width: Int

    /// The height in device pixels.
    package var height: Int

    /// The distance from the origin's pixel to the bitmap's left edge, in device pixels.
    package var left: Int

    /// The distance from the origin's pixel up to the bitmap's top edge, in device pixels.
    package var top: Int

    /// Whether the bitmap holds premultiplied BGRA color rather than one byte of coverage a pixel.
    package var isColor: Bool

    /// The distance from the glyph's origin right to the left edge of a color glyph's image, in
    /// device pixels, or zero for an outline glyph.
    package var imageLeft: CGFloat

    /// The distance from the glyph's origin down to the bottom edge of a color glyph's image, in
    /// device pixels, or zero for an outline glyph.
    package var imageBottom: CGFloat

    /// Returns the pixel that holds the glyph's origin when Core Graphics draws it at a point.
    ///
    /// Core Graphics moves an outline glyph's origin 0.001 device pixels right and up, then down
    /// to a whole pixel and left to one of a few subpixel positions. The bitmap already holds
    /// the glyph at its subpixel position. A color glyph's image moves to the nearest whole
    /// number of pixels from the point that Core Graphics draws from, which for TextKit is the
    /// origin of the glyph's line, and an image corner that lies exactly halfway between two
    /// pixels moves away from that point (iOS 27.2 simulator, 2026-12-19). The bitmap already
    /// holds the image at the line origin's
    /// ``GlyphRasterizer/imageSubpixelPosition(forLineAt:scale:)``.
    /// If the font's em square is more than 1,024 device pixels wide or tall, Core Graphics
    /// draws an outline at its exact origin. The bitmap then lands within 0.501 device pixels of
    /// it in each direction, because this method still moves the origin by 0.001. TextKit draws
    /// its text through Core Graphics, so a bitmap copied to this pixel matches TextKit's
    /// drawing.
    ///
    /// An outline glyph's origin that lies exactly 0.001 device pixels from a pixel's edge can
    /// still land a pixel away. An outline in a color font, such as a lone regional indicator or
    /// the `*` of a keycap in Apple Color Emoji, moves to a grid of its own that this method does
    /// not reproduce.
    ///
    /// - Parameters:
    ///   - point: The glyph's origin in points, with y growing downward.
    ///   - lineOrigin: The origin of the glyph's line on its baseline, in the same coordinates,
    ///     which places a color glyph. A point on the pixel grid, such as the default, puts the
    ///     image on whole pixels.
    ///   - scale: The number of device pixels in a point.
    /// - Returns: The pixel's column and its row counted from the top. The bitmap's top left
    ///   corner goes to `x + left` and `y - top`. It is `nil` if either coordinate is 2²⁴ device
    ///   pixels or more from zero, which no surface reaches.
    package func originPixel(
        forGlyphAt point: CGPoint,
        lineOrigin: CGPoint = .zero,
        scale: CGFloat
    ) -> (x: Int, y: Int)? {
        let x = point.x * scale
        let y = point.y * scale
        let column: CGFloat
        let row: CGFloat
        if isColor {
            let fromLineX = (point.x - lineOrigin.x) * scale
            let fromLineY = (point.y - lineOrigin.y) * scale
            column =
                (lineOrigin.x * scale).rounded(.down) + (fromLineX + imageLeft).rounded()
                - imageLeft.rounded()
            row =
                (lineOrigin.y * scale).rounded(.up) + (fromLineY + imageBottom).rounded()
                - imageBottom.rounded()
        } else {
            let tolerance = GlyphRasterizer.positionTolerance
            column = (x + tolerance).rounded(.down)
            row = (y - tolerance).rounded(.up)
        }
        let limit = GlyphRasterizer.coordinateLimit
        guard abs(column) < limit, abs(row) < limit else {
            return nil
        }
        return (Int(column), Int(row))
    }
}

/// A glyph's pixels as Core Text draws them, ready to copy into an atlas.
package struct GlyphBitmap: Sendable {
    /// The bitmap's size and position.
    package var metrics: GlyphMetrics

    /// The rows of pixels from the top, each ``bytesPerRow`` long.
    package var pixels: [UInt8]

    /// The number of bytes in one row of ``pixels``.
    package var bytesPerRow: Int {
        metrics.isColor ? metrics.width * 4 : metrics.width
    }
}

/// Rasterizes glyphs with Core Text, and task boxes and bullets with Core Graphics, on any thread.
package enum GlyphRasterizer {
    /// The largest width or height of a bitmap in device pixels, which is the longest side of a
    /// texture that Metal creates on every device that the package supports.
    package static let maximumSide = Int(StripRenderer.maximumPixelWidth)

    /// The most bytes that a bitmap holds, at one byte for each pixel of an outline glyph and
    /// four for each pixel of a color glyph.
    ///
    /// The atlas gives a glyph whose bitmap does not fit a shared page a page of the bitmap's
    /// size, so no glyph takes a larger page than this. It is the size of a color bitmap 1,024
    /// pixels square, and an outline glyph's bitmap can be 2,048 pixels square. In the default
    /// styles at the largest text size and 3x, no glyph of the system fonts, their fallback fonts
    /// or STIX Two Math had a bitmap larger than 238 KB (iOS 27.2 simulator, 2026-12-20).
    package static let maximumByteCount = 4 << 20

    /// The number of steps in a device pixel that a color glyph's image can lie at.
    ///
    /// It is the most whose half steps fit in 32 bits. Each step of 1/256 of a pixel that Core
    /// Graphics resamples a 17-point image in falls on one of them, and Core Graphics drew a
    /// 58-point image at a scale of 3 the same within each of them (iOS 27.2 simulator,
    /// 2026-12-19).
    package static let imageSubpixelSteps = 1 << 31

    /// The largest width or height in device pixels of the temporary bitmap that an outline
    /// glyph is drawn into before its ink is cropped.
    private static let drawingSideLimit = 2 * maximumSide

    /// The most bytes of the temporary bitmap that a glyph is drawn into before its ink is
    /// cropped, four times as many as the largest bitmap holds.
    private static let drawingByteLimit = 4 * maximumByteCount

    /// The transparent pixels around a glyph's ink, so that sampling at a bitmap's edge reads none.
    static let padding = 2

    /// The distance in device pixels that Core Graphics moves an outline glyph's origin right and
    /// up before it rounds the origin.
    ///
    /// An origin that layout arithmetic leaves a hair short of a pixel, such as 59.9999, therefore
    /// draws as if it were on the pixel (iOS 27.2 simulator, 2026-12-15).
    static let positionTolerance: CGFloat = 0.001

    /// The distance from zero, in device pixels, at which a glyph's bounds or origin no longer
    /// fit any surface, so the rasterizer returns `nil` instead of converting them to `Int`.
    static let coordinateLimit = CGFloat(1 << 24)

    /// Returns whether Core Text draws a glyph as a color image rather than as an outline in the
    /// text color.
    ///
    /// A glyph counts as a color image if its font has color glyphs and no outline for it, which
    /// is how Apple Color Emoji stores its images, and its bounds have an area. A color font can
    /// hold outlines too. Apple Color Emoji draws a lone regional indicator, such as the first
    /// half of a flag that is still streaming in, as an outline. The tag characters of a flag
    /// that is still streaming in have glyphs with neither an outline nor an area (iOS 27.2
    /// simulator, 2026-12-19). They draw nothing, and as outline glyphs their empty bitmaps do
    /// not depend on where their line starts. This method does not read color layers in a `COLR`
    /// table, so a glyph with such layers rasterizes as its outline. Of the fonts that iOS 26.5
    /// ships for text, only Apple Color Emoji has color glyphs (simulator, 2026-12-15).
    package static func isColorGlyph(_ glyph: CGGlyph, in font: CTFont) -> Bool {
        guard
            CTFontGetSymbolicTraits(font).contains(.traitColorGlyphs),
            CTFontCreatePathForGlyph(font, glyph, nil) == nil
        else {
            return false
        }
        var glyph = glyph
        var bounds = CGRect.zero
        CTFontGetBoundingRectsForGlyphs(font, .horizontal, &glyph, &bounds, 1)
        return !bounds.isEmpty
    }

    /// Returns the number of horizontal subpixel positions that Core Graphics draws a font's
    /// outline glyphs at.
    ///
    /// Core Graphics uses fewer positions for larger text. It measures the font's size in device
    /// pixels and multiplies it by how much the font's matrix stretches x. That stretch is 1
    /// divided by the length in glyph space of one unit along x in device space, which is
    /// |ad − bc| / hypot(b, d) for a matrix that is not singular. A font of at least 100/3 device
    /// pixels has one position, a font of at least 50/3 has two, and a smaller font has three.
    /// A font large enough that Core Graphics draws its outlines at their exact origin has no
    /// positions, as ``bitmap(of:in:subpixelPosition:imageSubpixelPosition:scale:)`` describes,
    /// and this returns 1. This matched Core Graphics for the matrices the tests cover, which
    /// scale and shear (iOS 27.2 simulator, 2026-12-15). Mac Catalyst uses another grid. There,
    /// Core Graphics drew the 5-point system font at 2x with four positions, and bitmaps placed
    /// with this method were a pixel off (macOS 27.0.1, 2026-12-15).
    ///
    /// - Parameters:
    ///   - font: The font that draws the glyphs.
    ///   - scale: The number of device pixels in a point.
    /// - Returns: 1, 2 or 3.
    package static func numberOfSubpixelPositions(for font: CTFont, scale: CGFloat) -> Int {
        let matrix = CTFontGetMatrix(font)
        let length = hypot(matrix.b, matrix.d)
        let stretch = length > 0 ? abs(matrix.a * matrix.d - matrix.b * matrix.c) / length : 0
        let pixels = CTFontGetSize(font) * stretch * scale
        if pixels >= 100 / 3 || drawsAtExactOrigin(font, scale: scale) {
            return 1
        }
        return pixels >= 50 / 3 ? 2 : 3
    }

    /// Returns the subpixel position that Core Graphics draws an outline glyph at.
    ///
    /// - Parameters:
    ///   - x: The glyph's horizontal origin in device pixels.
    ///   - numberOfPositions: The number of positions for the glyph's font. Get it from
    ///     ``numberOfSubpixelPositions(for:scale:)``.
    /// - Returns: The index of the position, from 0 up to `numberOfPositions - 1`. The positions
    /// divide a pixel into equal parts, and the glyph moves left to the start of its part. It is 0
    /// if `x` is infinite or not a number, where
    /// ``GlyphMetrics/originPixel(forGlyphAt:lineOrigin:scale:)`` returns `nil`.
    package static func subpixelPosition(forOriginAt x: CGFloat, numberOfPositions: Int) -> UInt8 {
        guard x.isFinite else {
            return 0
        }
        let x = x + positionTolerance
        let part = Int(((x - x.rounded(.down)) * CGFloat(numberOfPositions)).rounded(.down))
        return UInt8(min(numberOfPositions - 1, part))
    }

    /// Returns where the color glyphs of a line lie within their pixels, which the line's origin
    /// decides.
    ///
    /// - Parameters:
    ///   - origin: The origin of the line on its baseline, in points with y growing downward.
    ///   - scale: The number of device pixels in a point.
    /// - Returns: The position. It is zero if either coordinate is infinite or not a number.
    package static func imageSubpixelPosition(
        forLineAt origin: CGPoint,
        scale: CGFloat
    ) -> ImageSubpixelPosition {
        let x = origin.x * scale
        let y = origin.y * scale
        guard x.isFinite, y.isFinite else {
            return .zero
        }
        return ImageSubpixelPosition(
            x: halfSteps(in: x - x.rounded(.down)),
            y: halfSteps(in: y.rounded(.up) - y)
        )
    }

    /// Returns the number of half steps in a fraction of a pixel, which is even for a fraction
    /// that lies on a step.
    private static func halfSteps(in fraction: CGFloat) -> UInt32 {
        let steps = fraction * CGFloat(imageSubpixelSteps)
        let step = steps.rounded(.down)
        let count = 2 * Int(step) + (steps == step ? 0 : 1)
        return UInt32(min(2 * imageSubpixelSteps - 1, count))
    }

    /// Rasterizes a glyph with its origin at one of its subpixel positions.
    ///
    /// An outline glyph is drawn in the middle of its part of the pixel, with the default text
    /// settings. Core Graphics then moves it to the start of that part, as it does when it draws
    /// the glyph in place. If the font's em square, transformed by its matrix, is more than 1,024
    /// device pixels wide or tall, Core Graphics draws outlines at their exact origin instead (iOS
    /// 26.1 and 27.2 simulators, 2026-12-16). No bitmap matches such a glyph at every origin, so it
    /// is drawn in the middle of the pixel in both directions. Placed at its origin pixel, it then
    /// lands within 0.501 device pixels of where Core Text draws it. A color glyph is drawn with
    /// its image's corner already on the nearest pixel, because Core Graphics can round a corner
    /// that lies exactly halfway between two pixels one way inside the bitmap and the other way in
    /// place. The bitmap's origin then moves by `imageSubpixelPosition`, so that Core Graphics
    /// resamples the image as it does for a line at that position.
    ///
    /// The bitmap holds every pixel that Core Text paints for the glyph, with ``padding`` around
    /// them. To find those pixels, an outline glyph is drawn into the bounds that its font reports
    /// joined with the bounds of its outline, because some fonts report bounds that leave part of
    /// the outline out, such as Arial for ŉ. A font with color glyphs can draw its outline glyphs
    /// away from both. At 17 points, Apple Color Emoji drew the `*` of a keycap smaller and about
    /// 6 points lower than its outline (iOS 27.2 simulator, 2026-12-15). For such a font, the
    /// glyph is drawn into those bounds with half the font size added on each side, scaled by
    /// the font's matrix. A color glyph is drawn into the bounds of its image.
    ///
    /// The ink can lie far from both bounds, and the two bounds can lie apart, so that their union
    /// is larger than either, as for a lone regional indicator in Apple Color Emoji (iOS 26.1 and
    /// 27.2 simulators, 2026-12-16). An outline glyph is therefore drawn into a temporary bitmap of
    /// up to twice ``maximumSide`` on each side and four times ``maximumByteCount`` in all, and
    /// only the ink cropped from it has to fit within ``maximumSide`` and ``maximumByteCount``. On
    /// each axis, the margin stops where the temporary bitmap would grow past twice
    /// ``maximumSide``, and the glyph gets no margin if the margins would take the bitmap past four
    /// times ``maximumByteCount``. If the union of the bounds does not fit those limits, the glyph
    /// is drawn into its outline's bounds alone.
    ///
    /// Other fonts can draw outside both bounds too. On iOS 26.1, PingFang SC drew part of a glyph
    /// of `文字` outside them at 17 points (simulator, 2026-12-16). If an outline glyph's ink
    /// reaches an edge of the area it was drawn into, the glyph is drawn again with that edge
    /// moved out, up to three times. If the ink stays clear of the opposite edge, that edge moves
    /// in toward the ink, so the area shifts toward the side the ink spills over. On each axis,
    /// the edges stop moving out where the temporary bitmap would exceed twice ``maximumSide``,
    /// and the glyph is not drawn again if the moved edges would take the bitmap past four times
    /// ``maximumByteCount``. If the ink still reaches an edge of the last area, the bitmap keeps
    /// the ink inside it and loses the rest.
    ///
    /// - Parameters:
    ///   - glyph: The glyph's index in `font`.
    ///   - font: The font that draws the glyph.
    ///   - subpixelPosition: The index of the horizontal subpixel position. Get it from
    ///     ``subpixelPosition(forOriginAt:numberOfPositions:)``. A color glyph ignores it.
    ///   - imageSubpixelPosition: Where a color glyph's image lies within its pixel. Get it from
    ///     ``imageSubpixelPosition(forLineAt:scale:)``. An outline glyph ignores it.
    ///   - scale: The number of device pixels in a point.
    /// - Returns: The bitmap. It is empty for a glyph that paints no pixel. It is `nil` if the
    ///   cropped bitmap would not fit within ``maximumSide`` and ``maximumByteCount`` with its
    ///   padding, if a color glyph's image would be wider or taller than ``maximumSide``, if the
    ///   temporary bitmap would not fit its limits, or if Core Graphics cannot create its context.
    package static func bitmap(
        of glyph: CGGlyph,
        in font: CTFont,
        subpixelPosition: UInt8,
        imageSubpixelPosition: ImageSubpixelPosition = .zero,
        scale: CGFloat
    ) -> GlyphBitmap? {
        let glyphBounds = glyphBounds(of: glyph, in: font)
        let isColor = glyphBounds.isColor
        var bounds = glyphBounds.bounds
        guard bounds.width.isFinite, bounds.height.isFinite else {
            return nil
        }
        guard !bounds.isEmpty else {
            return emptyBitmap(isColor: isColor)
        }
        let step = glyphBounds.step
        let side = CGFloat(drawingSideLimit - drawingRoom) / scale
        if let outlineBounds = glyphBounds.outline, !fitsDrawing(bounds, scale: scale) {
            bounds = outlineBounds
        }
        let room = CGSize(width: side - bounds.width, height: side - bounds.height)
        var margins = Margins.zero
        if glyphBounds.isOutlineOfColorFont {
            let x = max(0, min(step, room.width / 2))
            let y = max(0, min(step, room.height / 2))
            margins = Margins(minX: x, maxX: x, minY: y, maxY: y)
            if !fitsDrawing(margins.area(around: bounds), scale: scale) {
                margins = .zero
            }
        }
        guard
            var drawn = Self.drawing(
                glyph,
                in: font,
                area: margins.area(around: bounds),
                isColor: isColor,
                subpixelPosition: subpixelPosition,
                imageSubpixelPosition: imageSubpixelPosition,
                scale: scale
            )
        else {
            return nil
        }
        var retries = 0
        while !isColor, let ink = drawn.ink, drawn.inkReachesEdge, retries < maximumRetries {
            retries += 1
            let metrics = drawn.bitmap.metrics
            let x = nextMargins(
                (margins.minX, margins.maxX),
                empty: (ink.columns.lowerBound, metrics.width - 1 - ink.columns.upperBound),
                step: step,
                room: room.width,
                scale: scale
            )
            let y = nextMargins(
                (margins.minY, margins.maxY),
                empty: (metrics.height - 1 - ink.rows.upperBound, ink.rows.lowerBound),
                step: step,
                room: room.height,
                scale: scale
            )
            let wider = Margins(minX: x.low, maxX: x.high, minY: y.low, maxY: y.high)
            guard
                wider != margins,
                fitsDrawing(wider.area(around: bounds), scale: scale),
                let next = Self.drawing(
                    glyph,
                    in: font,
                    area: wider.area(around: bounds),
                    isColor: isColor,
                    subpixelPosition: subpixelPosition,
                    imageSubpixelPosition: imageSubpixelPosition,
                    scale: scale
                )
            else {
                break
            }
            margins = wider
            drawn = next
        }
        guard let ink = drawn.ink else {
            return emptyBitmap(isColor: isColor)
        }
        guard
            fits(
                width: ink.columns.count + 2 * padding,
                height: ink.rows.count + 2 * padding,
                isColor: isColor
            )
        else {
            return nil
        }
        return cropped(drawn.bitmap, to: ink)
    }

    /// Returns whether a bitmap of a size fits within ``maximumSide`` and ``maximumByteCount``.
    ///
    /// - Parameters:
    ///   - width: The bitmap's width in pixels, with its padding.
    ///   - height: The bitmap's height in pixels, with its padding.
    ///   - isColor: Whether the bitmap holds a color glyph, at four bytes for each pixel.
    /// - Returns: Whether the bitmap fits.
    static func fits(width: Int, height: Int, isColor: Bool) -> Bool {
        width <= maximumSide && height <= maximumSide
            && width * height * (isColor ? 4 : 1) <= maximumByteCount
    }

    /// The pixels that drawing a glyph's area can add to its width or height, for its padding and
    /// for rounding its edges out to whole pixels.
    private static let drawingRoom = 4 * padding + 2

    /// Returns whether an outline glyph drawn into an area in points fits within
    /// ``drawingSideLimit`` and ``drawingByteLimit`` at a scale.
    private static func fitsDrawing(_ area: CGRect, scale: CGFloat) -> Bool {
        let width = area.width * scale + CGFloat(drawingRoom)
        let height = area.height * scale + CGFloat(drawingRoom)
        let side = CGFloat(drawingSideLimit)
        return width <= side && height <= side && width * height <= CGFloat(drawingByteLimit)
    }

    /// Returns the rectangle around a glyph's origin that drawing the glyph can paint, in points
    /// with y pointing up.
    ///
    /// It holds the area that ``bitmap(of:in:subpixelPosition:imageSubpixelPosition:scale:)``
    /// first draws the glyph into at any scale. That area is a color glyph's image, or an outline
    /// glyph's reported bounds joined with its outline, with any slant that the font's matrix adds
    /// and with margins around an outline glyph of a font with color glyphs. A glyph too large for
    /// that method's drawing limit at a scale is first drawn into less. Only ink that a font draws
    /// outside both of its bounds, which that method finds by drawing the glyph again, lies
    /// outside the rectangle. A glyph can paint nothing inside it, as U+0338 does in Hoefler Text
    /// (iOS 27.2 simulator, 2026-12-20).
    ///
    /// - Parameters:
    ///   - glyph: The glyph's index in `font`.
    ///   - font: The font that draws the glyph.
    /// - Returns: The rectangle in points from the glyph's origin, or a null rectangle if the
    ///   glyph's bounds are empty or not finite, so that the rasterizer draws nothing.
    package static func inkBounds(of glyph: CGGlyph, in font: CTFont) -> CGRect {
        let glyphBounds = glyphBounds(of: glyph, in: font)
        let bounds = glyphBounds.bounds
        guard bounds.width.isFinite, bounds.height.isFinite, !bounds.isEmpty else {
            return .null
        }
        guard glyphBounds.isOutlineOfColorFont else {
            return bounds
        }
        return bounds.insetBy(dx: -glyphBounds.step, dy: -glyphBounds.step)
    }

    /// Returns whether Core Graphics merges the glyphs that one call draws in a font where they
    /// overlap, at a scale.
    ///
    /// In some fonts, Core Graphics draws the glyphs of a call into one mask that keeps the
    /// largest coverage of each pixel. In the others, it blends each glyph over the ones before
    /// it. No documentation describes which fonts merge. Of 312 fonts on the iOS 27.2 simulator,
    /// the 39 that hold the letters of a joining script, such as Arabic or Mongolian, or of
    /// Devanagari, Bengali or Gurmukhi merged, and 271 blended (2026-12-20). The glyphs of a font
    /// drew alike, except that the system font merged only its underscore.
    ///
    /// The method asks ``mergesOverlappingGlyphs(in:drawing:scale:)`` about the font's outline
    /// glyphs in the order of their indexes, among the first ``mergeProbeGlyphLimit``, and the
    /// font merges only if the first three that answer all merge. The answer therefore depends
    /// on the font and the scale alone, not on the text that a caller draws.
    package static func mergesOverlappingGlyphs(in font: CTFont, scale: CGFloat) -> Bool {
        let glyphCount = min(CTFontGetGlyphCount(font), mergeProbeGlyphLimit)
        var mergingGlyphs = 0
        for index in 1..<max(glyphCount, 1) {
            let glyph = CGGlyph(index)
            guard !isColorGlyph(glyph, in: font),
                let merges = mergesOverlappingGlyphs(in: font, drawing: glyph, scale: scale)
            else {
                continue
            }
            guard merges else {
                return false
            }
            mergingGlyphs += 1
            if mergingGlyphs == 3 {
                return true
            }
        }
        return false
    }

    /// The number of glyph indexes, from 0, among which
    /// ``mergesOverlappingGlyphs(in:scale:)`` looks for glyphs that tell whether a font merges.
    package static let mergeProbeGlyphLimit = 64

    /// Returns whether Core Graphics merges a glyph with itself where one call draws it twice at
    /// the same place, or `nil` if drawing it cannot tell.
    ///
    /// The glyph merges if no pixel of the second drawing is more than two levels darker than
    /// the first. A pixel that the first drawing covers by 18 to 237 of 255 levels would come out
    /// at least 16 levels darker if Core Graphics blended the glyphs, so the method answers only
    /// if the glyph covers such a pixel.
    ///
    /// - Parameters:
    ///   - font: The font.
    ///   - glyph: The index of an outline glyph in `font`.
    ///   - scale: The number of pixels in a point.
    /// - Returns: `nil` if the glyph covers no pixel by 18 to 237 levels, as a space does, or if
    ///   its bitmap would not fit within ``maximumSide`` and ``maximumByteCount``.
    package static func mergesOverlappingGlyphs(
        in font: CTFont,
        drawing glyph: CGGlyph,
        scale: CGFloat
    ) -> Bool? {
        let bounds = glyphBounds(of: glyph, in: font).bounds
        let largestInk = CGFloat(maximumSide - 2 * padding - 1)
        let inkWidth = (bounds.width * scale).rounded(.up)
        let inkHeight = (bounds.height * scale).rounded(.up)
        guard !bounds.isEmpty, inkWidth <= largestInk, inkHeight <= largestInk else {
            return nil
        }
        let width = Int(inkWidth) + 2 * padding + 1
        let height = Int(inkHeight) + 2 * padding + 1
        guard fits(width: width, height: height, isColor: false) else {
            return nil
        }
        func pixels(drawingTimes count: Int) -> [UInt8]? {
            var pixels = [UInt8](repeating: 0, count: width * height)
            let isDrawn = pixels.withUnsafeMutableBytes { buffer -> Bool in
                guard
                    let context = context(
                        for: buffer.baseAddress,
                        width: width,
                        height: height,
                        isColor: false
                    )
                else {
                    return false
                }
                context.translateBy(x: CGFloat(padding) + 0.3, y: CGFloat(padding))
                context.scaleBy(x: scale, y: scale)
                let glyphs = [CGGlyph](repeating: glyph, count: count)
                let origin = CGPoint(x: -bounds.minX, y: -bounds.minY)
                let origins = [CGPoint](repeating: origin, count: count)
                CTFontDrawGlyphs(font, glyphs, origins, count, context)
                return true
            }
            return isDrawn ? pixels : nil
        }
        guard
            let once = pixels(drawingTimes: 1),
            let twice = pixels(drawingTimes: 2),
            once.contains(where: { (18...237).contains($0) })
        else {
            return nil
        }
        return !zip(once, twice).contains { Int($1) - Int($0) > 2 }
    }

    /// What a glyph's font tells about where the glyph draws, in points around its origin with y
    /// pointing up.
    private struct GlyphBounds {
        /// Whether the glyph is a color image.
        var isColor: Bool

        /// The bounds that the font reports, joined with ``outline`` if the glyph has one.
        var bounds: CGRect

        /// The bounds of the glyph's outline, or `nil` for a color glyph or a glyph without one.
        var outline: CGRect?

        /// Half the font's size, stretched by the font's matrix, which is how far the area that
        /// the glyph is drawn into grows on a side.
        var step: CGFloat

        /// Whether the glyph is an outline glyph of a font with color glyphs, which such a font
        /// can draw away from both bounds.
        var isOutlineOfColorFont: Bool
    }

    private static func glyphBounds(of glyph: CGGlyph, in font: CTFont) -> GlyphBounds {
        var glyph = glyph
        var bounds = CGRect.zero
        let isColor = isColorGlyph(glyph, in: font)
        CTFontGetBoundingRectsForGlyphs(
            isColor ? imageFont(for: font) : font,
            .horizontal,
            &glyph,
            &bounds,
            1
        )
        var outlineBounds: CGRect?
        if !isColor, let outline = CTFontCreatePathForGlyph(font, glyph, nil), !outline.isEmpty {
            let pathBounds = outline.boundingBoxOfPath
            outlineBounds = pathBounds
            bounds = bounds.isEmpty ? pathBounds : bounds.union(pathBounds)
        }
        let matrix = CTFontGetMatrix(font)
        let stretch = max(hypot(matrix.a, matrix.b), hypot(matrix.c, matrix.d))
        return GlyphBounds(
            isColor: isColor,
            bounds: bounds,
            outline: outlineBounds,
            step: CTFontGetSize(font) * stretch / 2,
            isOutlineOfColorFont: !isColor
                && CTFontGetSymbolicTraits(font).contains(.traitColorGlyphs)
        )
    }

    /// Returns the coverage of a task box, a check mark or a bullet as
    /// ``TextRectangle/Kind/drawMarker(in:color:context:)`` draws it at a key's place within a
    /// pixel.
    ///
    /// The bitmap covers every pixel that the key's rectangle touches, with ``padding`` around it.
    ///
    /// - Parameter key: The key of the bitmap.
    /// - Returns: The bitmap, or `nil` if it would not fit within ``maximumSide`` and
    ///   ``maximumByteCount`` or Core Graphics cannot create its context. Its origin is the pixel
    ///   that holds the rectangle's top-left corner.
    package static func bitmap(for key: ListMarkerKey) -> GlyphBitmap? {
        let scale = CGFloat(key.scale)
        let right = (key.x + key.width * scale).rounded(.up)
        let bottom = (key.y + key.height * scale).rounded(.up)
        guard right.isFinite, bottom.isFinite,
            max(right, bottom) <= CGFloat(maximumSide - 2 * padding)
        else {
            return nil
        }
        guard key.width > 0, key.height > 0 else {
            return emptyBitmap(isColor: false)
        }
        let width = Int(right) + 2 * padding
        let height = Int(bottom) + 2 * padding
        guard fits(width: width, height: height, isColor: false) else {
            return nil
        }
        var pixels = [UInt8](repeating: 0, count: width * height)
        let isDrawn = pixels.withUnsafeMutableBytes { buffer in
            guard
                let context = context(
                    for: buffer.baseAddress,
                    width: width,
                    height: height,
                    isColor: false
                )
            else {
                return false
            }
            context.translateBy(x: CGFloat(padding), y: CGFloat(height - padding))
            context.scaleBy(x: scale, y: -scale)
            let frame = CGRect(
                x: key.x / scale,
                y: key.y / scale,
                width: key.width,
                height: key.height
            )
            key.kind.drawMarker(in: frame, color: CGColor(gray: 1, alpha: 1), context: context)
            return true
        }
        guard isDrawn else {
            return nil
        }
        let metrics = GlyphMetrics(
            width: width,
            height: height,
            left: -padding,
            top: padding,
            isColor: false,
            imageLeft: 0,
            imageBottom: 0
        )
        return GlyphBitmap(metrics: metrics, pixels: pixels)
    }

    /// The most times ``bitmap(of:in:subpixelPosition:imageSubpixelPosition:scale:)`` draws an
    /// outline glyph again with a wider margin when its ink reaches the edge of the area it was
    /// drawn into.
    private static let maximumRetries = 3

    /// How far in points the area that a glyph is drawn into reaches past each side of its bounds.
    ///
    /// A negative margin leaves out part of the bounds that holds no ink.
    private struct Margins: Equatable {
        var minX: CGFloat
        var maxX: CGFloat
        var minY: CGFloat
        var maxY: CGFloat

        static let zero = Margins(minX: 0, maxX: 0, minY: 0, maxY: 0)

        func area(around bounds: CGRect) -> CGRect {
            CGRect(
                x: bounds.minX - minX,
                y: bounds.minY - minY,
                width: bounds.width + minX + maxX,
                height: bounds.height + minY + maxY
            )
        }
    }

    /// Returns the margins on the low and the high side of one axis for drawing a glyph again
    /// after its ink reached an edge.
    ///
    /// A side that the ink reached moves out by its margin or by `step`, whichever is larger. If
    /// the ink reached only the other side, this side moves in to the ink and leaves twice
    /// ``padding`` pixels clear. The two margins never add up to more than `room`.
    ///
    /// - Parameters:
    ///   - margins: The margins in points that the glyph was drawn with.
    ///   - empty: The number of pixels on each side between the ink and the bitmap's edge.
    ///   - step: The least that a side moves out by, in points.
    ///   - room: The most that the two margins can add up to, in points.
    ///   - scale: The number of device pixels in a point.
    /// - Returns: The margins in points on the low and the high side.
    private static func nextMargins(
        _ margins: (low: CGFloat, high: CGFloat),
        empty: (low: Int, high: Int),
        step: CGFloat,
        room: CGFloat,
        scale: CGFloat
    ) -> (low: CGFloat, high: CGFloat) {
        let unused = { (pixels: Int) in CGFloat(max(0, pixels - 2 * padding)) / scale }
        var low = margins.low
        var high = margins.high
        if empty.high == 0 {
            low -= unused(empty.low)
        }
        if empty.low == 0 {
            high -= unused(empty.high)
        }
        let outLow = empty.low == 0 ? max(margins.low, step) : 0
        let outHigh = empty.high == 0 ? max(margins.high, step) : 0
        let free = max(0, room - low - high)
        let addedLow = min(outLow, max(free / 2, free - outHigh))
        let addedHigh = min(outHigh, free - addedLow)
        return (low + addedLow, high + addedHigh)
    }

    /// A glyph drawn into an area, with the columns and rows that hold its ink.
    private struct Drawing {
        var bitmap: GlyphBitmap
        var ink: (columns: ClosedRange<Int>, rows: ClosedRange<Int>)?

        /// Whether ink lies in the outermost column or row, where Core Graphics may have cut it
        /// off.
        var inkReachesEdge: Bool {
            guard let ink else {
                return false
            }
            let metrics = bitmap.metrics
            return ink.columns.lowerBound == 0 || ink.columns.upperBound == metrics.width - 1
                || ink.rows.lowerBound == 0 || ink.rows.upperBound == metrics.height - 1
        }
    }

    /// Draws a glyph into an area in points, with ``padding`` around it, or returns `nil` if the
    /// area is wider or taller than ``maximumSide`` for a color glyph or ``drawingSideLimit`` for
    /// an outline glyph, if its pixels would take more than ``drawingByteLimit``, or if Core
    /// Graphics cannot create its context.
    private static func drawing(
        _ glyph: CGGlyph,
        in font: CTFont,
        area bounds: CGRect,
        isColor: Bool,
        subpixelPosition: UInt8,
        imageSubpixelPosition: ImageSubpixelPosition,
        scale: CGFloat
    ) -> Drawing? {
        var glyph = glyph
        let deviceBounds = CGRect(
            x: bounds.minX * scale,
            y: bounds.minY * scale,
            width: bounds.width * scale,
            height: bounds.height * scale
        )
        let limit = coordinateLimit
        let side = CGFloat(isColor ? maximumSide : drawingSideLimit)
        guard
            deviceBounds.width <= side, deviceBounds.height <= side,
            abs(deviceBounds.minX) < limit, abs(deviceBounds.minY) < limit
        else {
            return nil
        }
        let count = numberOfSubpixelPositions(for: font, scale: scale)
        let halfStep = CGFloat(2 * imageSubpixelSteps)
        let offset =
            isColor
            ? CGFloat(imageSubpixelPosition.x) / halfStep
            : (CGFloat(subpixelPosition) + 0.5) / CGFloat(count)
        let offsetY: CGFloat =
            if isColor {
                CGFloat(imageSubpixelPosition.y) / halfStep
            } else {
                drawsAtExactOrigin(font, scale: scale) ? 0.5 : 0
            }
        let imageOffsetX = isColor ? deviceBounds.minX - deviceBounds.minX.rounded() : 0
        let imageOffsetY = isColor ? deviceBounds.minY - deviceBounds.minY.rounded() : 0
        let shiftX = offset - imageOffsetX
        let shiftY = offsetY - imageOffsetY
        let left = Int((deviceBounds.minX + shiftX).rounded(.down)) - padding
        let right = Int((deviceBounds.maxX + shiftX).rounded(.up)) + padding
        let bottom = Int((deviceBounds.minY + shiftY).rounded(.down)) - padding
        let top = Int((deviceBounds.maxY + shiftY).rounded(.up)) + padding
        let width = right - left
        let height = top - bottom
        guard width * height * (isColor ? 4 : 1) <= drawingByteLimit else {
            return nil
        }
        let metrics = GlyphMetrics(
            width: width,
            height: height,
            left: left,
            top: top,
            isColor: isColor,
            imageLeft: isColor ? deviceBounds.minX : 0,
            imageBottom: isColor ? -deviceBounds.minY : 0
        )
        var pixels = [UInt8](repeating: 0, count: (isColor ? width * 4 : width) * height)
        let isDrawn = pixels.withUnsafeMutableBytes { buffer -> Bool in
            guard
                let context = context(
                    for: buffer.baseAddress,
                    width: width,
                    height: height,
                    isColor: isColor
                )
            else {
                return false
            }
            context.translateBy(x: CGFloat(-left) + offset, y: CGFloat(-bottom) + offsetY)
            context.scaleBy(x: scale, y: scale)
            var origin = CGPoint(x: -imageOffsetX / scale, y: -imageOffsetY / scale)
            CTFontDrawGlyphs(font, &glyph, &origin, 1, context)
            return true
        }
        guard isDrawn else {
            return nil
        }
        let ink = inkBounds(of: pixels, width: width, height: height, isColor: isColor)
        return Drawing(bitmap: GlyphBitmap(metrics: metrics, pixels: pixels), ink: ink)
    }

    /// Returns whether Core Graphics draws the font's outline glyphs at their exact origin
    /// instead of on the pixel grid, which it does once the font's em square, transformed by its
    /// matrix, is more than 1,024 device pixels wide or tall.
    private static func drawsAtExactOrigin(_ font: CTFont, scale: CGFloat) -> Bool {
        let side = CTFontGetSize(font) * scale
        let em = CGRect(x: 0, y: 0, width: side, height: side).applying(CTFontGetMatrix(font))
        return max(em.width, em.height) > 1024
    }

    private static func emptyBitmap(isColor: Bool) -> GlyphBitmap {
        let metrics = GlyphMetrics(
            width: 0,
            height: 0,
            left: 0,
            top: 0,
            isColor: isColor,
            imageLeft: 0,
            imageBottom: 0
        )
        return GlyphBitmap(metrics: metrics, pixels: [])
    }

    /// Returns the columns and the rows from the top that hold a pixel with any coverage, or
    /// `nil` if no pixel has any.
    private static func inkBounds(
        of pixels: [UInt8],
        width: Int,
        height: Int,
        isColor: Bool
    ) -> (columns: ClosedRange<Int>, rows: ClosedRange<Int>)? {
        let bytesPerPixel = isColor ? 4 : 1
        let alpha = isColor ? 3 : 0
        var columns: ClosedRange<Int>?
        var rows: ClosedRange<Int>?
        for row in 0..<height {
            let start = row * width * bytesPerPixel + alpha
            var first: Int?
            var last = 0
            for column in 0..<width where pixels[start + column * bytesPerPixel] != 0 {
                first = first ?? column
                last = column
            }
            guard let first else {
                continue
            }
            let lowest = min(columns?.lowerBound ?? first, first)
            columns = lowest...max(columns?.upperBound ?? last, last)
            rows = (rows?.lowerBound ?? row)...row
        }
        guard let columns, let rows else {
            return nil
        }
        return (columns, rows)
    }

    /// Returns the part of a bitmap that holds its ink, with ``padding`` around it.
    private static func cropped(
        _ bitmap: GlyphBitmap,
        to ink: (columns: ClosedRange<Int>, rows: ClosedRange<Int>)
    ) -> GlyphBitmap {
        var metrics = bitmap.metrics
        let bytesPerPixel = metrics.isColor ? 4 : 1
        metrics.width = ink.columns.count + 2 * padding
        metrics.height = ink.rows.count + 2 * padding
        metrics.left += ink.columns.lowerBound - padding
        metrics.top -= ink.rows.lowerBound - padding
        let rowLength = ink.columns.count * bytesPerPixel
        var pixels = [UInt8](repeating: 0, count: metrics.width * metrics.height * bytesPerPixel)
        for (index, row) in ink.rows.enumerated() {
            let source = row * bitmap.bytesPerRow + ink.columns.lowerBound * bytesPerPixel
            let target = ((index + padding) * metrics.width + padding) * bytesPerPixel
            pixels[target..<target + rowLength] = bitmap.pixels[source..<source + rowLength]
        }
        return GlyphBitmap(metrics: metrics, pixels: pixels)
    }

    /// Returns a font that reports the bounds of the color images that a font draws.
    ///
    /// Core Text draws a color image at the font's size and ignores the font's matrix, but it
    /// reports the image's bounds with the matrix applied. A font with a matrix of 0.75 reported
    /// bounds that cut off 22% of the image's ink (iOS 27.2 simulator, 2026-12-15). A fallback
    /// font for emoji takes the matrix of the font it falls back from.
    private static func imageFont(for font: CTFont) -> CTFont {
        guard !CTFontGetMatrix(font).isIdentity else {
            return font
        }
        var identity = CGAffineTransform.identity
        return CTFontCreateCopyWithAttributes(font, 0, &identity, nil)
    }

    private static func context(
        for data: UnsafeMutableRawPointer?,
        width: Int,
        height: Int,
        isColor: Bool
    ) -> CGContext? {
        if isColor {
            guard let space = CGColorSpace(name: CGColorSpace.sRGB) else {
                return nil
            }
            return CGContext(
                data: data,
                width: width,
                height: height,
                bitsPerComponent: 8,
                bytesPerRow: width * 4,
                space: space,
                bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue
                    | CGBitmapInfo.byteOrder32Little.rawValue
            )
        }
        return CGContext(
            data: data,
            width: width,
            height: height,
            bitsPerComponent: 8,
            bytesPerRow: width,
            space: CGColorSpaceCreateDeviceGray(),
            bitmapInfo: CGImageAlphaInfo.alphaOnly.rawValue
        )
    }
}
