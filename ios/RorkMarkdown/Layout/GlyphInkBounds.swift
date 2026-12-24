import CoreText
import Synchronization
package import UIKit

/// The ink bounds of the glyphs that a layout style's text draws, by font.
///
/// The bounds stay with the style, because a reply lays out each of its units apart and finding a
/// glyph's bounds creates the glyph's outline. The style outlives a reply, so the set keeps the
/// bounds of at most ``capacity`` glyphs and forgets them all when it reaches that number.
package final class GlyphInkBounds: Equatable, Sendable {
    private struct State {
        var bounds: [SharedFont: [CGGlyph: CGRect]] = [:]
        var count = 0
    }

    /// The most glyphs that a set keeps the bounds of.
    package static let capacity = 4_096

    private let state = Mutex(State())

    /// Creates an empty set of bounds.
    package init() {}

    /// Returns whether both are one set of bounds, which a style and its copies share.
    package static func == (first: GlyphInkBounds, second: GlyphInkBounds) -> Bool {
        first === second
    }

    /// Returns ``GlyphRasterizer/inkBounds(of:in:)`` for a glyph, and keeps the bounds the first
    /// time.
    package func bounds(of glyph: CGGlyph, in font: UIFont) -> CGRect {
        let shared = SharedFont(font)
        if let bounds = state.withLock({ $0.bounds[shared]?[glyph] }) {
            return bounds
        }
        let bounds = GlyphRasterizer.inkBounds(of: glyph, in: font as CTFont)
        state.withLock { state in
            if state.count >= Self.capacity {
                state = State()
            }
            if state.bounds[shared, default: [:]].updateValue(bounds, forKey: glyph) == nil {
                state.count += 1
            }
        }
        return bounds
    }
}
