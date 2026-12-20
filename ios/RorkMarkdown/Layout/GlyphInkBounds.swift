import CoreText
import Synchronization
package import UIKit

/// The ink bounds of the glyphs that a layout style's text draws, by font.
///
/// The bounds stay for as long as the style lives, because a reply lays out each of its units
/// apart and finding a glyph's bounds creates the glyph's outline.
package final class GlyphInkBounds: Sendable {
    private let found = Mutex<[UIFont: [CGGlyph: CGRect]]>([:])

    /// Creates an empty set of bounds.
    package init() {}

    /// Returns ``GlyphRasterizer/inkBounds(of:in:)`` for a glyph, and keeps the bounds the first
    /// time.
    package func bounds(of glyph: CGGlyph, in font: UIFont) -> CGRect {
        if let bounds = found.withLock({ $0[font]?[glyph] }) {
            return bounds
        }
        let bounds = GlyphRasterizer.inkBounds(of: glyph, in: font as CTFont)
        found.withLock { $0[font, default: [:]][glyph] = bounds }
        return bounds
    }
}
