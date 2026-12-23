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

    /// Returns what ``UnitLayout/glyphRuns(lines:drawingIn:)`` returns for the unit's layout.
    func glyphRuns(lines: RangeSet<Int>, drawingIn heights: Range<CGFloat>) -> [GlyphRun]

    /// Returns what ``UnitLayout/rectangles(lines:drawingIn:scale:)`` returns for the unit's
    /// layout.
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
