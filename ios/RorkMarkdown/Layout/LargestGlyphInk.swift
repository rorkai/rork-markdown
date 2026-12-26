package import CoreGraphics

/// The sizes in points of the largest ink among the glyphs that a layout draws.
///
/// The widest ink, the tallest ink and the largest area of ink can each come from a different
/// glyph.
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

    /// Adds the sizes of another layout's glyphs.
    package mutating func formUnion(_ other: LargestGlyphInk) {
        width = max(width, other.width)
        height = max(height, other.height)
        outlineArea = max(outlineArea, other.outlineArea)
        colorArea = max(colorArea, other.colorArea)
    }
}
