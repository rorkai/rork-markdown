import CoreText
package import UIKit

/// What a ``CoreBlockLayout`` draws, which any thread can read.
///
/// The arrays share their storage with the layout, so a copy takes no more memory than the
/// references. Lines count as in ``UnitLayout/lines``.
struct BlockDrawing: UnitDrawing {
    /// The look of the boxes of task list items.
    let taskBoxStyle: TaskBoxStyle

    var paragraphs: [Paragraph] = []

    /// The parts of each line, from the top.
    var lineParts: [[LinePart]] = []

    /// Where each line lies in the core's layout of its paragraph.
    var placements: [LinePlacement] = []

    /// The fonts of the core's font instances that the runs use.
    var instanceFonts: [UInt16: UIFont] = [:]

    /// The color of the text up to each UTF-16 offset of the block's text, in the order of the
    /// text.
    var textColors: [(end: Int, color: UIColor)] = []

    /// The backgrounds of the text on each line.
    var lineBackgrounds: [[TextRectangle]] = []

    /// The strikethroughs and underlines of each line, or no entries when the block's text has
    /// none.
    var lineDecorations: [TextDecorations?] = []

    /// The rules of the formulas on each line that has some, by the index of the line.
    var formulaRules: [Int: [FormulaRule]] = [:]

    /// The task boxes in the order of their lines, with the index of each one's line.
    var taskBoxes: [(frame: CGRect, isChecked: Bool, line: Int)] = []

    /// The rules beside quotes and those that draw thematic breaks.
    var placedRules: [TextRectangle] = []

    /// The indices in ``placedRules`` of the rules on each line, or no entries without any rule.
    var rulesByLine: [[Int]] = []

    /// The parts of formulas that scroll on cards of their own, in the order of their lines.
    var formulaCards: [FormulaCard] = []

    /// The colors that ``findColors()`` found.
    private(set) var colors: [UIColor] = []

    /// One paragraph of the block's text and the core's layout of it.
    struct Paragraph {
        var displayList: CoreDisplayList

        /// The index of the entry in ``paragraphs`` that first holds ``displayList``.
        ///
        /// It is the entry's own index, apart from the entry that holds only the empty line after
        /// the separator at the end of the text.
        var source: Int

        /// The UTF-16 offset of the paragraph's first character in the block's text.
        var start: Int

        /// The length of the paragraph's text in UTF-16 code units, with its separator.
        var length: Int

        /// The distance in points from the top of the block to the top of the paragraph's first
        /// line box, before the lines of earlier paragraphs grow to keep their ink apart.
        var top: CGFloat

        /// The line spacing in points that the box of the paragraph's first line holds below the
        /// height that the core gives it, which only an empty paragraph after another has.
        var spacingInFirstLine: CGFloat
    }

    /// The part of a line that one line group holds.
    struct LinePart {
        var paragraph: Int
        var group: Int
        var line: Int
    }

    /// Where a line of the block lies in the core's layout of its paragraph.
    struct LinePlacement {
        /// The index in ``paragraphs`` of the paragraph whose display list holds the line, which
        /// is that paragraph's ``Paragraph/source``.
        var paragraph: Int

        /// The top of the line's box in the coordinates of its paragraph's display list.
        var coreTop: CGFloat

        /// The distance in points that the line's glyphs and ink lie below where its paragraph's
        /// display list puts them.
        var glyphOffset: CGFloat

        /// The top of the line's ink in the block's coordinates, or `nil` if it has no ink.
        var inkTop: CGFloat?

        /// The bottom of the line's ink in the block's coordinates, or `nil` if it has no ink.
        var inkBottom: CGFloat?

        /// Whether the line's paragraph runs right to left.
        var isRightToLeft: Bool

        /// The UTF-16 offset in the block's text of the line's first character.
        var start: Int
    }

    init(taskBoxStyle: TaskBoxStyle) {
        self.taskBoxStyle = taskBoxStyle
    }

    /// Finds ``colors``, once everything else is in place.
    mutating func findColors() {
        var found = ColorObjects()
        found.insert(contentsOf: textColors.map(\.color))
        found.insert(contentsOf: lineBackgrounds.joined().map(\.color))
        for case let decorations? in lineDecorations {
            found.insert(contentsOf: decorations.colors)
        }
        found.insert(contentsOf: formulaRules.values.joined().map(\.color))
        found.insert(contentsOf: placedRules.map(\.color))
        if !taskBoxes.isEmpty {
            found.insert(contentsOf: taskBoxStyle.colors)
        }
        colors = found.colors
    }

    /// Returns the color of the character at a UTF-16 offset of the block's text.
    func color(at offset: Int) -> UIColor {
        let index = textColors.partitioningIndex { $0.end > offset }
        return index < textColors.count ? textColors[index].color : textColors.last?.color ?? .black
    }

    func glyphRuns(
        lines: RangeSet<Int>,
        drawingIn heights: Range<CGFloat>
    ) -> [GlyphRun] {
        lines.ranges.flatMap { range in
            range.clamped(to: lineParts.indices)
                .filter { formulaCards.card(onLine: $0) == nil }
                .flatMap { glyphRuns(onLine: $0, drawingIn: heights) }
        }
    }

    /// The heights of everything that a block draws.
    static let allHeights = -CGFloat.infinity..<CGFloat.infinity

    /// Returns the baselines on which the glyphs of a font can draw into a band of heights, or
    /// `nil` if the font gives no bounding box for its glyphs.
    private static func baselines(
        of font: UIFont,
        drawingIn heights: Range<CGFloat>
    ) -> Range<CGFloat>? {
        let box = CTFontGetBoundingBox(font as CTFont)
        guard box.minY.isFinite, box.maxY.isFinite, box.minY <= box.maxY else {
            return nil
        }
        return heights.lowerBound + box.minY..<heights.upperBound + box.maxY
    }

    /// Returns the glyphs of a line that can draw into a band of heights.
    ///
    /// The glyphs of a run without vertical offsets share the line's baseline, so they all stay.
    func glyphRuns(
        onLine index: Int,
        drawingIn heights: Range<CGFloat> = allHeights
    ) -> [GlyphRun] {
        var runs: [GlyphRun] = []
        let placement = placements[index]
        var lineOrigin: CGPoint?
        for part in lineParts[index] {
            let paragraph = paragraphs[part.paragraph]
            let group = paragraph.displayList.lineGroups[part.group]
            let line = group.line(at: part.line)
            let baseline = placement.glyphOffset + CGFloat(line.baseline)
            for runIndex in line.runIndices {
                let run = group.run(at: runIndex)
                guard let font = instanceFonts[run.fontInstance], !run.glyphIndices.isEmpty
                else {
                    continue
                }
                let origin = lineOrigin ?? CGPoint(x: CGFloat(run.x), y: baseline)
                lineOrigin = origin
                let textStart = paragraph.start + run.textRange.lowerBound
                let baselines =
                    run.verticalOffsetIndices.isEmpty
                    ? nil : Self.baselines(of: font, drawingIn: heights)
                var glyphRun: GlyphRun?
                for (order, glyphIndex) in run.glyphIndices.enumerated() {
                    let down =
                        run.verticalOffsetIndices.isEmpty
                        ? 0
                        : CGFloat(
                            group.verticalOffset(at: run.verticalOffsetIndices.lowerBound + order)
                        )
                    if let baselines, !baselines.contains(baseline + down) {
                        continue
                    }
                    let glyph = group.glyph(at: glyphIndex)
                    guard glyph.id != 0xFFFF else {
                        continue
                    }
                    let color = color(at: textStart + Int(glyph.cluster))
                    if let current = glyphRun, current.color != color {
                        runs.append(current)
                        glyphRun = nil
                    }
                    if glyphRun == nil {
                        glyphRun = GlyphRun(
                            font: font,
                            glyphs: [],
                            positions: [],
                            lineOrigin: origin,
                            color: color
                        )
                    }
                    glyphRun?.glyphs.append(glyph.id)
                    glyphRun?.positions.append(
                        CGPoint(x: CGFloat(run.x + glyph.x), y: baseline + down)
                    )
                }
                if let glyphRun {
                    runs.append(glyphRun)
                }
            }
        }
        return runs
    }

    func rectangles(
        lines: RangeSet<Int>,
        drawingIn heights: Range<CGFloat>,
        scale: CGFloat
    ) -> [TextRectangle] {
        lines.ranges.flatMap { rectangles(lines: $0, drawingIn: heights, scale: scale) }
    }

    private func rectangles(
        lines range: Range<Int>,
        drawingIn heights: Range<CGFloat>,
        scale: CGFloat
    ) -> [TextRectangle] {
        var rectangles = textRectangles(lines: range, drawingIn: heights, scale: scale)
        var rules: Set<Int> = []
        for line in range.clamped(to: rulesByLine.indices) {
            rules.formUnion(rulesByLine[line])
        }
        for index in rules.sorted() {
            rectangles.append(placedRules[index])
        }
        return rectangles + taskBoxRectangles(lines: range)
    }

    /// Returns the rectangles that move with the text of some of the block's lines, as
    /// ``rectangles(lines:drawingIn:scale:)`` orders them, without those on the lines of
    /// ``formulaCards`` and without the rules of formulas that lie outside a band of heights.
    func textRectangles(
        lines range: Range<Int>,
        drawingIn heights: Range<CGFloat>,
        scale: CGFloat
    ) -> [TextRectangle] {
        range.clamped(to: placements.indices)
            .filter { formulaCards.card(onLine: $0) == nil }
            .flatMap { textRectangles(onLine: $0, drawingIn: heights, scale: scale) }
    }

    func textRectangles(
        onLine line: Int,
        drawingIn heights: Range<CGFloat>,
        scale: CGFloat
    ) -> [TextRectangle] {
        var rectangles: [TextRectangle] = []
        if lineBackgrounds.indices.contains(line) {
            rectangles += lineBackgrounds[line]
        }
        if lineDecorations.indices.contains(line) {
            rectangles += lineDecorations[line]?.rectangles(scale: scale) ?? []
        }
        for rule in formulaRules[line] ?? []
        where rule.frame.maxY > heights.lowerBound && rule.frame.minY < heights.upperBound {
            rectangles.append(rule.rectangle(scale: scale))
        }
        return rectangles
    }

    /// Returns the rectangles that draw the task boxes on some of the block's lines, with the
    /// check mark of a checked box after it.
    func taskBoxRectangles(lines range: Range<Int>) -> [TextRectangle] {
        let start = taskBoxes.partitioningIndex { $0.line >= range.lowerBound }
        let end = taskBoxes.partitioningIndex { $0.line >= range.upperBound }
        return taskBoxes[start..<end].flatMap { box in
            taskBoxStyle.rectangles(in: box.frame, isChecked: box.isChecked)
        }
    }
}
