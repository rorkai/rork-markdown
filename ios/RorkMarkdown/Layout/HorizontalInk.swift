import UIKit

/// Gathers the horizontal extent of what a layout draws, and looks up the ink bounds of each glyph
/// of a font once.
struct HorizontalInk {
    private var minX = CGFloat.infinity
    private var maxX = -CGFloat.infinity
    private let glyphInkBounds: GlyphInkBounds
    private var inkBounds: [UIFont: [CGGlyph: CGRect]] = [:]

    init(glyphInkBounds: GlyphInkBounds) {
        self.glyphInkBounds = glyphInkBounds
    }

    /// The extent that drawing reaches, or `nil` if nothing added has bounds.
    ///
    /// It reaches 2 points past what was added on each side and out to whole points, because
    /// antialiasing and placing bitmaps on whole pixels move the drawn pixels past those bounds.
    var drawnExtent: ClosedRange<CGFloat>? {
        guard minX <= maxX else {
            return nil
        }
        return (minX - 2).rounded(.down)...(maxX + 2).rounded(.up)
    }

    /// Adds a horizontal extent that something drawn covers, such as a rule.
    mutating func add(_ range: ClosedRange<CGFloat>) {
        minX = min(minX, range.lowerBound)
        maxX = max(maxX, range.upperBound)
    }

    /// Adds each glyph of some runs with ``GlyphRasterizer/inkBounds(of:in:)`` at its position.
    mutating func add(_ runs: [GlyphRun]) {
        for run in runs {
            var bounds = inkBounds.removeValue(forKey: run.font) ?? [:]
            for (glyph, position) in zip(run.glyphs, run.positions) {
                let glyphBounds: CGRect
                if let known = bounds[glyph] {
                    glyphBounds = known
                } else {
                    glyphBounds = glyphInkBounds.bounds(of: glyph, in: run.font)
                    bounds[glyph] = glyphBounds
                }
                if !glyphBounds.isNull {
                    minX = min(minX, position.x + glyphBounds.minX)
                    maxX = max(maxX, position.x + glyphBounds.maxX)
                }
            }
            inkBounds[run.font] = bounds
        }
    }
}
