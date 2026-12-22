import UIKit

/// A rule of a formula, such as a fraction bar or the bar of a radical.
struct FormulaRule {
    /// A glyph of a formula with the bounds of its ink.
    private struct GlyphInk {
        var x: CGFloat
        var baseline: CGFloat
        var right: CGFloat
        var top: CGFloat
    }

    /// The glyphs of a part of a formula, by the height of their ink's top.
    ///
    /// A formula can have as many rules as glyphs, as one with `\hdashline` does, so each rule
    /// looks only at the glyphs that start left of it at its own height.
    private struct GlyphTops {
        private var glyphs: [CGFloat: [GlyphInk]]

        init(_ ink: [GlyphInk]) {
            glyphs = Dictionary(grouping: ink.filter(\.top.isFinite)) { Self.step(at: $0.top) }
                .mapValues { $0.sorted { $0.x < $1.x } }
        }

        private static func step(at y: CGFloat) -> CGFloat {
            (y / joinTolerance).rounded()
        }

        /// Returns the glyph whose ink reaches the left end of a rule and is as high as the rule
        /// there, as that of a radical sign does at its bar.
        func sign(joining rule: CGRect) -> GlyphInk? {
            let step = Self.step(at: rule.minY)
            for step in [step - 1, step, step + 1] {
                guard let glyphs = glyphs[step] else {
                    continue
                }
                let end = glyphs.partitioningIndex { $0.x >= rule.minX }
                if end > 0, glyphs[end - 1].right >= rule.minX - joinTolerance,
                    abs(glyphs[end - 1].top - rule.minY) <= joinTolerance
                {
                    return glyphs[end - 1]
                }
            }
            return nil
        }
    }

    /// The largest distance in points between the tops of a radical sign and of its bar, which the
    /// core puts at one height and rounds to `Float` values.
    private static let joinTolerance: CGFloat = 0.02

    /// The rule in the block's coordinates.
    var frame: CGRect

    /// The color of the formula, which may be dynamic.
    var color: UIColor

    /// The baseline of the radical sign that the rule continues, or `nil` for any other rule.
    var signBaseline: CGFloat?

    /// Finds the rules of a part of a formula.
    ///
    /// - Parameters:
    ///   - piece: The part of the formula.
    ///   - group: The line group that holds it.
    ///   - baseline: The baseline of the piece's line in the group's coordinates.
    ///   - offset: The distance in points that the line lies below its place in the group.
    ///   - color: The color of the formula.
    ///   - inkBounds: Returns the bounds of a glyph's ink in the font of a font instance, from the
    ///     glyph's origin with y pointing up.
    /// - Returns: The rules in the order of the piece.
    static func rules(
        of piece: LineGroup.FormulaPiece,
        in group: LineGroup,
        baseline: CGFloat,
        offset: CGFloat,
        color: UIColor,
        inkBounds: (CGGlyph, UInt16) -> CGRect
    ) -> [FormulaRule] {
        guard !piece.rectangleIndices.isEmpty else {
            return []
        }
        let glyphs = GlyphTops(
            glyphInk(of: piece, in: group, baseline: baseline, inkBounds: inkBounds)
        )
        return piece.rectangleIndices.map { index in
            let frame = group.rectangle(at: index).frame
            return FormulaRule(
                frame: frame.offsetBy(dx: 0, dy: offset),
                color: color,
                signBaseline: glyphs.sign(joining: frame).map { $0.baseline + offset }
            )
        }
    }

    /// Returns the ink of each glyph of a part of a formula in the group's coordinates.
    private static func glyphInk(
        of piece: LineGroup.FormulaPiece,
        in group: LineGroup,
        baseline: CGFloat,
        inkBounds: (CGGlyph, UInt16) -> CGRect
    ) -> [GlyphInk] {
        piece.runIndices.flatMap { runIndex in
            let run = group.run(at: runIndex)
            return run.glyphIndices.enumerated().map { order, glyphIndex in
                let glyph = group.glyph(at: glyphIndex)
                let down =
                    run.verticalOffsetIndices.isEmpty
                    ? 0 : group.verticalOffset(at: run.verticalOffsetIndices.lowerBound + order)
                let x = CGFloat(run.x + glyph.x)
                let y = baseline + CGFloat(down)
                let ink = inkBounds(glyph.id, run.fontInstance)
                return GlyphInk(x: x, baseline: y, right: x + ink.maxX, top: y - ink.maxY)
            }
        }
    }

    /// Returns the rectangle that draws the rule on a display with `scale` pixels per point.
    ///
    /// Core Graphics moves each glyph down to a whole pixel. The bar of a radical moves down as far
    /// as its sign, so that the two meet.
    func rectangle(scale: CGFloat) -> TextRectangle {
        var frame = frame
        if let signBaseline, scale > 0 {
            let pixel = (signBaseline * scale - GlyphRasterizer.positionTolerance).rounded(.up)
            frame.origin.y += pixel / scale - signBaseline
        }
        return TextRectangle(kind: .rule, frame: frame, color: color)
    }
}
