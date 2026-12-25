package import CoreGraphics

/// The sizes of the largest ink among the glyphs that a layout draws, which tell whether a glyph
/// atlas holds their bitmaps.
///
/// The widest ink, the tallest ink and the largest area of ink can each come from a different
/// glyph. Outline glyphs and color glyphs keep their areas apart, because a color bitmap takes four
/// bytes for each pixel and an outline bitmap one. The sizes are those of
/// ``GlyphRasterizer/inkBounds(of:in:)``, in points.
package struct LargestGlyphInk: Equatable, Sendable {
    /// The width of the widest ink.
    package private(set) var width: CGFloat = 0

    /// The height of the tallest ink.
    package private(set) var height: CGFloat = 0

    /// The largest area of an outline glyph's ink, in square points.
    package private(set) var outlineArea: CGFloat = 0

    /// The largest area of a color glyph's ink, in square points.
    package private(set) var colorArea: CGFloat = 0

    /// Creates the sizes of a layout without glyphs.
    package init() {}

    /// Creates the sizes of a layout whose largest ink is known.
    init(width: CGFloat, height: CGFloat, outlineArea: CGFloat, colorArea: CGFloat) {
        self.width = width
        self.height = height
        self.outlineArea = outlineArea
        self.colorArea = colorArea
    }

    /// Adds the ink bounds of a glyph.
    ///
    /// - Parameters:
    ///   - bounds: The glyph's ink bounds in points.
    ///   - isColor: Whether the glyph's font has color glyphs, so that the glyph's bitmap can take
    ///     four bytes for each pixel.
    package mutating func add(_ bounds: CGRect, isColor: Bool) {
        width = max(width, bounds.width)
        height = max(height, bounds.height)
        if isColor {
            colorArea = max(colorArea, bounds.width * bounds.height)
        } else {
            outlineArea = max(outlineArea, bounds.width * bounds.height)
        }
    }

    /// Adds the sizes of another layout's glyphs.
    package mutating func formUnion(_ other: LargestGlyphInk) {
        width = max(width, other.width)
        height = max(height, other.height)
        outlineArea = max(outlineArea, other.outlineArea)
        colorArea = max(colorArea, other.colorArea)
    }

    /// Returns whether a glyph atlas holds the bitmaps of all the glyphs at a scale.
    ///
    /// A glyph's bitmap is at most its ink at the scale with ``GlyphRasterizer/padding`` and a
    /// pixel of rounding on each side, and it has to fit within ``GlyphRasterizer/maximumSide``
    /// and ``GlyphRasterizer/maximumByteCount``. Because the sizes come from more than one glyph,
    /// the answer can be false for glyphs whose bitmaps all fit, but it is true only if they do,
    /// unless a glyph's font draws ink outside the glyph's bounds.
    ///
    /// - Parameter scale: The number of pixels in a point.
    /// - Returns: Whether every glyph's bitmap fits.
    package func fitsAtlas(atScale scale: CGFloat) -> Bool {
        let room = CGFloat(2 * GlyphRasterizer.padding + 2)
        let side = CGFloat(GlyphRasterizer.maximumSide)
        guard width * scale + room <= side, height * scale + room <= side else {
            return false
        }
        let edges = room * scale * (width + height) + room * room
        let byteCount = CGFloat(GlyphRasterizer.maximumByteCount)
        let fitsOutlines = outlineArea == 0 || outlineArea * scale * scale + edges <= byteCount
        let fitsColor = colorArea == 0 || 4 * (colorArea * scale * scale + edges) <= byteCount
        return fitsOutlines && fitsColor
    }
}
