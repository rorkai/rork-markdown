package import UIKit

/// The glyphs and rectangles of a unit, which any thread can collect while the unit's layout stays
/// on the main thread.
///
/// It never changes. If a strip draws a unit and the view replaces the unit's layout meanwhile, the
/// strip still draws the lines that it was asked for.
package protocol UnitDrawing: Sendable {
    /// Every color object that the runs and the rectangles of all lines hold.
    ///
    /// The colors may be dynamic. The view resolves them on the main actor, because a dynamic
    /// color's provider can be isolated to it.
    var colors: [UIColor] { get }

    /// Returns the glyphs of some of the lines that can draw into a band of heights.
    ///
    /// A line that holds a formula can be taller than the screen. The runs can leave out the glyphs
    /// that the band does not show, so that a strip or a tile does not draw the whole formula.
    ///
    /// - Parameters:
    ///   - lines: The indices in ``UnitLayout/lines``. Indices outside them have no glyphs.
    ///   - heights: The band in points from the top of the unit.
    /// - Returns: The runs in the order of the lines, with every glyph whose ink reaches into the
    ///   band. They can hold glyphs outside it too.
    func glyphRuns(lines: RangeSet<Int>, drawingIn heights: Range<CGFloat>) -> [GlyphRun]

    /// Returns the rectangles of some of the lines that can draw into a band of heights.
    ///
    /// A rectangle that a table row draws behind or between its cells comes once.
    ///
    /// - Parameters:
    ///   - lines: The indices in ``UnitLayout/lines``. Indices outside them have no rectangles.
    ///   - heights: The band in points from the top of the unit.
    ///   - scale: The pixels per point of the display that the rectangles draw on.
    /// - Returns: Every rectangle that reaches into the band, in the unit's coordinates. They can
    ///   hold rectangles outside it too.
    func rectangles(
        lines: RangeSet<Int>,
        drawingIn heights: Range<CGFloat>,
        scale: CGFloat
    ) -> [TextRectangle]
}

/// The color objects that a unit draws with, each once.
struct ColorObjects {
    private(set) var colors: [UIColor] = []
    private var identifiers: Set<ObjectIdentifier> = []

    mutating func insert(_ color: UIColor) {
        guard color !== colors.last, identifiers.insert(ObjectIdentifier(color)).inserted else {
            return
        }
        colors.append(color)
    }

    mutating func insert(contentsOf newColors: some Sequence<UIColor>) {
        for color in newColors {
            insert(color)
        }
    }
}
