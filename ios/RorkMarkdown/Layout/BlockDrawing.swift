import CRorkMarkdown
import CoreText
import UIKit

/// What a ``CoreBlockLayout`` draws, which any thread can read.
///
/// The arrays share their storage with the layout, so a copy takes no more memory than the
/// references. Lines count as in ``LayoutFragment/lines``.
struct BlockDrawing: Sendable {
    /// The paragraphs of the block's text, in order.
    var paragraphs: [Paragraph] = []

    /// The lines, and what their text draws besides its glyphs.
    var fragment = CoreLayoutFragment.empty

    /// The core's font instances that the runs use, which are few, and their fonts.
    var instanceFonts: [(instance: UInt16, font: UIFont)] = []

    /// The color of the text up to each UTF-16 offset of the block's text, in the order of the
    /// text.
    var textColors: [(end: Int, color: UIColor)] = []

    /// The colors of the text and behind it, which the rectangles of ``fragment`` name by their
    /// indices, and then those of ``shapes``.
    var colors: [UIColor] = []

    /// The strikethroughs and underlines that ``prepareDecorations()`` placed, by the pixels per
    /// point.
    private(set) var preparedDecorations: [CGFloat: [RmdFragmentRectangle]] = [:]

    /// The rules, task boxes and bullets beside the text.
    var shapes = BlockShapes()

    /// The parts of formulas that scroll on cards of their own, in the order of their lines.
    var formulaCards: [FormulaCard] = []

    /// One paragraph of the block's text and the core's layout of it.
    struct Paragraph {
        var displayList: CoreDisplayList

        /// The UTF-16 offset of the paragraph's first character in the block's text.
        var start: Int

        /// The length of the paragraph's text in UTF-16 code units, with its separator.
        var length: Int
    }

    /// Places the strikethroughs and underlines at 1, 2 and 3 pixels per point.
    mutating func prepareDecorations() {
        guard fragment.contents.is_decorated else {
            return
        }
        for scale in [1, 2, 3] as [CGFloat] {
            preparedDecorations[scale] = fragment.decorations(
                onLines: fragment.lines.indices,
                scale: scale
            )
        }
    }

    /// Returns the strikethroughs and the underlines of at least some lines, in the order of the
    /// lines.
    private func decorations(onLines lines: Range<Int>, scale: CGFloat) -> [RmdFragmentRectangle] {
        preparedDecorations[scale] ?? fragment.decorations(onLines: lines, scale: scale)
    }

    /// Returns the font of a font instance, or `nil` for one that no run uses.
    func font(at instance: UInt16) -> UIFont? {
        instanceFonts.first { $0.instance == instance }?.font
    }

    /// Returns the color of the character at a UTF-16 offset of the block's text.
    func color(at offset: Int) -> UIColor {
        let index = textColors.partitioningIndex { $0.end > offset }
        return index < textColors.count ? textColors[index].color : textColors.last?.color ?? .black
    }

    /// Returns the glyphs of some of the block's lines, as
    /// ``glyphRuns(onLine:drawingIn:origins:)`` finds them, without those of ``formulaCards``.
    func glyphRuns(
        lines range: Range<Int>,
        drawingIn heights: Range<CGFloat>,
        origins: Range<CGFloat>
    ) -> [GlyphRun] {
        range.clamped(to: fragment.lines.indices)
            .filter { formulaCards.card(onLine: $0) == nil }
            .flatMap { glyphRuns(onLine: $0, drawingIn: heights, origins: origins) }
    }

    /// The heights of everything that a block draws.
    static let allHeights = -CGFloat.infinity..<CGFloat.infinity

    /// The places across the block that hold the origin of every glyph.
    static let allOrigins = -CGFloat.infinity..<CGFloat.infinity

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

    /// Returns the glyphs of a line that can draw into a band of heights and start in a range
    /// across the block.
    ///
    /// The glyphs of a run without vertical offsets share the line's baseline, so the heights leave
    /// none of them out.
    ///
    /// - Parameters:
    ///   - index: The index of the line.
    ///   - heights: The heights of the band in the block's coordinates.
    ///   - origins: The x coordinates in the block that the origin of a glyph has to lie in.
    /// - Returns: The runs in the order of the core's runs on the line.
    func glyphRuns(
        onLine index: Int,
        drawingIn heights: Range<CGFloat> = allHeights,
        origins: Range<CGFloat> = allOrigins
    ) -> [GlyphRun] {
        var runs: [GlyphRun] = []
        let fragmentLine = fragment.lines[index]
        let paragraph = paragraphs[Int(fragmentLine.paragraph)]
        var lineOrigin: CGPoint?
        for part in fragmentLine.parts {
            let group = paragraph.displayList.lineGroups[part.group]
            let line = group.line(at: part.line)
            let baseline = fragmentLine.y_offset + CGFloat(line.baseline)
            for runIndex in line.runIndices {
                let run = group.run(at: runIndex)
                guard let font = font(at: run.fontInstance), !run.glyphIndices.isEmpty
                else {
                    continue
                }
                let origin =
                    lineOrigin ?? CGPoint(x: CGFloat(run.x) + fragmentLine.x_offset, y: baseline)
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
                    let x = CGFloat(run.x + glyph.x) + fragmentLine.x_offset
                    guard glyph.id != 0xFFFF, origins.contains(x) else {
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
                    glyphRun?.positions.append(CGPoint(x: x, y: baseline + down))
                }
                if let glyphRun {
                    runs.append(glyphRun)
                }
            }
        }
        return runs
    }

    /// Returns whether the text of some lines draws the same as those lines of another block, with
    /// the same glyphs and rectangles at the same places and in equal colors.
    ///
    /// Two lines of ``formulaCards`` draw no text here, so they are alike. The comparison starts
    /// with the last line, because text that streams in changes the end of a block.
    func drawsText(onLines lines: Range<Int>, like other: Self, scale: CGFloat) -> Bool {
        let decorations = decorations(onLines: lines, scale: scale)
        let otherDecorations = other.decorations(onLines: lines, scale: scale)
        return lines.reversed().allSatisfy { line in
            let isOnCard = formulaCards.card(onLine: line) != nil
            guard isOnCard == (other.formulaCards.card(onLine: line) != nil) else {
                return false
            }
            guard !isOnCard else {
                return true
            }
            let rectangles = textRectangles(
                onLine: line,
                decorations: decorations,
                drawingIn: Self.allHeights,
                scale: scale
            )
            let otherRectangles = other.textRectangles(
                onLine: line,
                decorations: otherDecorations,
                drawingIn: Self.allHeights,
                scale: scale
            )
            return rectangles == otherRectangles && drawsGlyphs(onLine: line, like: other)
        }
    }

    /// Returns whether ``glyphRuns(onLine:drawingIn:origins:)`` gives equal runs for a line of two
    /// blocks.
    ///
    /// It compares what the core stores, because building the runs of both blocks takes several
    /// times as long.
    private func drawsGlyphs(onLine index: Int, like other: Self) -> Bool {
        let line = fragment.lines[index]
        let otherLine = other.fragment.lines[index]
        guard line.x_offset == otherLine.x_offset, line.y_offset == otherLine.y_offset,
            line.part_count == otherLine.part_count
        else {
            return false
        }
        let paragraph = paragraphs[Int(line.paragraph)]
        let otherParagraph = other.paragraphs[Int(otherLine.paragraph)]
        return zip(line.parts, otherLine.parts).allSatisfy { part, otherPart in
            let group = paragraph.displayList.lineGroups[part.group]
            let otherGroup = otherParagraph.displayList.lineGroups[otherPart.group]
            let placed = group.line(at: part.line)
            let otherPlaced = otherGroup.line(at: otherPart.line)
            guard placed.baseline == otherPlaced.baseline,
                placed.runIndices.count == otherPlaced.runIndices.count
            else {
                return false
            }
            return zip(placed.runIndices, otherPlaced.runIndices).allSatisfy {
                let run = group.run(at: $0)
                let otherRun = otherGroup.run(at: $1)
                let start = paragraph.start + run.textRange.lowerBound
                return font(at: run.fontInstance) === other.font(at: otherRun.fontInstance)
                    && run.x == otherRun.x && run.textRange.count == otherRun.textRange.count
                    && start == otherParagraph.start + otherRun.textRange.lowerBound
                    && group.hasGlyphs(of: run, like: otherRun, in: otherGroup)
                    && hasColors(of: other, from: start, to: start + max(1, run.textRange.count))
            }
        }
    }

    /// Returns whether the characters between two UTF-16 offsets have the colors that they have in
    /// another block.
    private func hasColors(of other: Self, from start: Int, to end: Int) -> Bool {
        var offset = start
        var index = textColors.partitioningIndex { $0.end > start }
        var otherIndex = other.textColors.partitioningIndex { $0.end > start }
        while offset < end {
            guard index < textColors.count, otherIndex < other.textColors.count else {
                return false
            }
            let (stretchEnd, color) = textColors[index]
            let (otherStretchEnd, otherColor) = other.textColors[otherIndex]
            guard color === otherColor || color == otherColor else {
                return false
            }
            offset = min(stretchEnd, otherStretchEnd)
            index += stretchEnd == offset ? 1 : 0
            otherIndex += otherStretchEnd == offset ? 1 : 0
        }
        return true
    }

    /// Returns the rectangles of some of the block's lines, those that move with the text first.
    func rectangles(lines range: Range<Int>, scale: CGFloat) -> [TextRectangle] {
        textRectangles(lines: range, drawingIn: Self.allHeights, scale: scale)
            + shapes.rectangles(lines: range)
    }

    /// Returns the rectangles that move with the text of some of the block's lines, as
    /// ``rectangles(lines:scale:)`` orders them, without those on the lines of
    /// ``formulaCards`` and without the rules of formulas that lie outside a band of heights.
    func textRectangles(
        lines range: Range<Int>,
        drawingIn heights: Range<CGFloat>,
        scale: CGFloat
    ) -> [TextRectangle] {
        let lines = range.clamped(to: fragment.lines.indices)
        let decorations = decorations(onLines: lines, scale: scale)
        return
            lines
            .filter { formulaCards.card(onLine: $0) == nil }
            .flatMap {
                textRectangles(
                    onLine: $0,
                    decorations: decorations,
                    drawingIn: heights,
                    scale: scale
                )
            }
    }

    func textRectangles(
        onLine line: Int,
        drawingIn heights: Range<CGFloat>,
        scale: CGFloat
    ) -> [TextRectangle] {
        textRectangles(
            onLine: line,
            decorations: decorations(onLines: line..<line + 1, scale: scale),
            drawingIn: heights,
            scale: scale
        )
    }

    private func textRectangles(
        onLine line: Int,
        decorations: [RmdFragmentRectangle],
        drawingIn heights: Range<CGFloat>,
        scale: CGFloat
    ) -> [TextRectangle] {
        var rectangles = fragment.backgrounds.onLine(line).map { rectangle in
            TextRectangle(
                kind: .background,
                frame: rectangle.frame,
                color: colors[Int(rectangle.color)]
            )
        }
        for rectangle in decorations.onLine(line) {
            rectangles.append(
                TextRectangle(
                    kind: rectangle.kind == RMD_RECTANGLE_STRIKETHROUGH
                        ? .strikethrough : .underline,
                    frame: rectangle.frame,
                    color: colors[Int(rectangle.color)]
                )
            )
        }
        for rule in fragment.formulaRules.onLine(line)
        where rule.frame.maxY > heights.lowerBound && rule.frame.minY < heights.upperBound {
            rectangles.append(
                TextRectangle(
                    kind: .rule,
                    frame: Self.frame(of: rule, scale: scale),
                    color: colors[Int(rule.color)]
                )
            )
        }
        return rectangles
    }

    /// Returns where a rule of a formula draws on a display with `scale` pixels per point.
    ///
    /// Core Graphics moves each glyph down to a whole pixel. The bar of a radical moves down as far
    /// as its sign, so that the two meet. Core Graphics first moves the glyph up by a thousandth of
    /// a pixel, so a baseline that arithmetic leaves a hair below a pixel draws on that pixel (iOS
    /// 27.2 simulator, 2026-12-15).
    private static func frame(of rule: RmdFragmentRectangle, scale: CGFloat) -> CGRect {
        var frame = rule.frame
        if !rule.sign_baseline.isNaN, scale > 0 {
            let baseline = rule.sign_baseline
            let pixel = (baseline * scale - 0.001).rounded(.up)
            frame.origin.y += pixel / scale - baseline
        }
        return frame
    }
}
