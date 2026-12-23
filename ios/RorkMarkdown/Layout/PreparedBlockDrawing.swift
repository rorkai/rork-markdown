package import UIKit

/// What a ``BlockLayout`` draws once ``BlockLayout/prepareGlyphRuns()`` has read its glyphs from
/// Core Text, which any thread can read.
struct PreparedBlockDrawing: UnitDrawing {
    /// What one line draws, in the block's coordinates.
    struct Line {
        var runs: [GlyphRun]
        var backgrounds: [TextRectangle]
        var decorations: TextDecorations?
    }

    /// The lines of the block's text, from the top.
    let lines: [Line]

    let shapes: BlockShapes

    let colors: [UIColor]

    init(lines: [Line], shapes: BlockShapes) {
        self.lines = lines
        self.shapes = shapes
        var found = ColorObjects()
        for line in lines {
            for run in line.runs {
                found.insert(run.color)
            }
            found.insert(contentsOf: line.backgrounds.map(\.color))
            found.insert(contentsOf: line.decorations?.colors ?? [])
        }
        found.insert(contentsOf: shapes.colors)
        colors = found.colors
    }

    func glyphRuns(lines range: Range<Int>) -> [GlyphRun] {
        range.clamped(to: lines.indices).flatMap { lines[$0].runs }
    }

    func rectangles(lines range: Range<Int>, scale: CGFloat) -> [TextRectangle] {
        range.clamped(to: lines.indices).flatMap { line in
            lines[line].backgrounds + (lines[line].decorations?.rectangles(scale: scale) ?? [])
        } + shapes.rectangles(lines: range)
    }

    func glyphRuns(lines: RangeSet<Int>, drawingIn heights: Range<CGFloat>) -> [GlyphRun] {
        lines.ranges.flatMap { glyphRuns(lines: $0) }
    }

    func rectangles(
        lines: RangeSet<Int>,
        drawingIn heights: Range<CGFloat>,
        scale: CGFloat
    ) -> [TextRectangle] {
        lines.ranges.flatMap { rectangles(lines: $0, scale: scale) }
    }
}
