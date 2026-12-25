import CoreText
import UIKit

/// Gathers the horizontal extent of what a layout draws and the sizes of its largest glyphs, and
/// looks up the ink bounds of each glyph of a font once.
struct HorizontalInk {
    /// The sizes of the largest ink among the glyphs added.
    private(set) var largestGlyphs = LargestGlyphInk()

    /// How far drawing reaches from the origin of a glyph added, to the left as a negative
    /// distance and to the right.
    ///
    /// It holds the 2 points that ``drawnExtent`` adds on each side.
    private(set) var glyphReach: ClosedRange<CGFloat> = -2...2

    private var minX = CGFloat.infinity
    private var maxX = -CGFloat.infinity
    private let glyphInkBounds: GlyphInkBounds
    private var inkBounds: [SharedFont: [CGGlyph: CGRect]] = [:]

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
            let isColor = CTFontGetSymbolicTraits(run.font as CTFont).contains(.traitColorGlyphs)
            let font = SharedFont(run.font)
            var bounds = inkBounds.removeValue(forKey: font) ?? [:]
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
                    let left = min(glyphReach.lowerBound, glyphBounds.minX - 2)
                    let right = max(glyphReach.upperBound, glyphBounds.maxX + 2)
                    glyphReach = left...right
                    largestGlyphs.add(glyphBounds, isColor: isColor)
                }
            }
            inkBounds[font] = bounds
        }
    }
}
