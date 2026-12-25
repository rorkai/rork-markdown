import CoreText
import UIKit

/// The strikethroughs and underlines of one line, which ``rectangles(scale:)`` places where
/// TextKit draws them on a display with a given number of pixels per point.
struct TextDecorations {
    /// The part of a strikethrough or an underline over the glyphs of one Core Text run that
    /// share a color.
    private struct Segment {
        var isUnderline: Bool
        var font: UIFont
        var color: UIColor

        /// The pen position of the first glyph, in the block's coordinates, which is left of
        /// where a mark sits when the font moves the mark onto its base.
        var minX: CGFloat

        /// The sum of the glyphs' base advances, which runs from ``minX`` to the next pen position.
        var width: CGFloat

        /// Whether the segment is white space at the end of the line, whose font counts toward
        /// where a strikethrough or an underline sits but which neither covers.
        var isTrailingWhiteSpace: Bool

        /// The glyphs that reach below the baseline, which an underline can break around.
        var glyphs: [CGGlyph] = []

        /// Where those glyphs sit on the baseline, in the block's coordinates.
        var positions: [CGPoint] = []

        /// The smallest and the largest `index` of the glyphs that the segment covers.
        ///
        /// A glyph that draws several characters, such as a ligature, has the offset of the first
        /// of them, so the segment can cover characters after the largest offset.
        var characters: ClosedRange<Int>

        var maxX: CGFloat { minX + width }
    }

    /// A glyph of a line that a strikethrough or an underline can cover.
    struct Glyph {
        /// The UTF-16 offset in the line's string of the glyph's character, whose attributes say
        /// whether the glyph is struck or underlined and in which color.
        var index: Int

        var id: CGGlyph

        /// Where the glyph sits on the baseline, in the block's coordinates, with y growing
        /// downward.
        var position: CGPoint

        /// The pen position before the glyph, in the block's coordinates, which is left of
        /// ``position`` when the font moves a mark onto its base.
        var pen: CGFloat

        /// The glyph's base advance in points.
        var advance: CGFloat
    }

    /// The glyphs of a line that share a font, from left to right.
    struct Run {
        var font: UIFont
        var glyphs: [Glyph]
    }

    /// The struck and underlined text of an attributed string, which gives a glyph's decorations
    /// without reading the attributes at each glyph.
    struct Spans {
        /// A stretch of text whose decorations and color are the same.
        struct Span {
            /// The UTF-16 offsets of the text in the string.
            var range: Range<Int>
            var isStruck: Bool
            var isUnderlined: Bool
            var color: UIColor
        }

        /// The spans with a strikethrough or an underline, in the order of the text.
        private var spans: [Span] = []

        /// Whether the text has neither a strikethrough nor an underline.
        var isEmpty: Bool { spans.isEmpty }

        /// Finds the struck and underlined text in a range of UTF-16 offsets of a string.
        init(in string: NSAttributedString, range: Range<Int>) {
            string.enumerateAttributes(in: NSRange(range)) { attributes, range, _ in
                let isStruck = (attributes[.strikethroughStyle] as? Int ?? 0) != 0
                let isUnderlined = (attributes[.underlineStyle] as? Int ?? 0) != 0
                guard isStruck || isUnderlined else {
                    return
                }
                spans.append(
                    Span(
                        range: range.location..<NSMaxRange(range),
                        isStruck: isStruck,
                        isUnderlined: isUnderlined,
                        color: attributes[.foregroundColor] as? UIColor ?? .black
                    )
                )
            }
        }

        /// Returns whether a range of UTF-16 offsets holds struck or underlined text.
        func overlaps(_ range: Range<Int>) -> Bool {
            let next = spans.partitioningIndex { $0.range.upperBound > range.lowerBound }
            return next < spans.count && spans[next].range.lowerBound < range.upperBound
        }

        /// Returns the span that holds a UTF-16 offset, or `nil` with the offsets around it that
        /// no span holds.
        func span(at index: Int) -> (range: Range<Int>, span: Span?) {
            let next = spans.partitioningIndex { $0.range.upperBound > index }
            if next < spans.count, spans[next].range.contains(index) {
                return (spans[next].range, spans[next])
            }
            let start = next > 0 ? spans[next - 1].range.upperBound : .min
            let end = next < spans.count ? spans[next].range.lowerBound : .max
            return (start..<end, nil)
        }
    }

    /// The baseline in the block's coordinates.
    private let baseline: CGFloat

    /// The segments from left to right.
    private let segments: [Segment]

    /// The rectangles of the underlines at each scale in ``preparedScales``, after
    /// ``prepareUnderlines(using:)``.
    private var preparedUnderlines: [(scale: CGFloat, rectangles: [TextRectangle])] = []

    /// Whether a strikethrough crosses text in a font whose x-height is not positive, which
    /// gives no height to place the strikethrough at.
    var strikesThroughFontWithoutXHeight: Bool {
        segments.contains { !$0.isUnderline && $0.font.xHeight <= 0 }
    }

    /// The left and right edges that the rectangles stay within at any scale, in the block's
    /// coordinates, or `nil` if the decorations cover nothing.
    ///
    /// A rectangle runs between edges of the segments that are not white space at the end of the
    /// line, except that rounding its width up to whole points can move its end less than a point
    /// to the right. A font whose matrix mirrors its glyphs gives segments negative widths.
    var horizontalExtent: ClosedRange<CGFloat>? {
        let edges = segments.filter { !$0.isTrailingWhiteSpace }.flatMap { [$0.minX, $0.maxX] }
        guard let minX = edges.min(), let maxX = edges.max() else {
            return nil
        }
        return minX...(maxX + 1)
    }

    /// The top and bottom that the rectangles stay within at each scale in ``preparedScales``, in
    /// the block's coordinates, or `nil` if the decorations cover nothing.
    ///
    /// An underline counts with its whole band, before it breaks around the ink of glyphs.
    var verticalExtent: ClosedRange<CGFloat>? {
        var top = CGFloat.infinity
        var bottom = -CGFloat.infinity
        for scale in Self.preparedScales {
            for frame in strikethroughs(scale: scale).map(\.frame) {
                top = min(top, frame.minY)
                bottom = max(bottom, frame.maxY)
            }
            for band in underlineBands(scale: scale) {
                top = min(top, band.top)
                bottom = max(bottom, band.bottom)
            }
        }
        return top <= bottom ? top...bottom : nil
    }

    /// The number of segments, which ``BlockLayout/retainedBytes`` counts like runs.
    var segmentCount: Int { segments.count }

    /// The colors of the strikethroughs and underlines, from left to right.
    var colors: [UIColor] { segments.map(\.color) }

    /// The number of glyphs that the segments keep, which ``BlockLayout/retainedBytes`` counts
    /// like the glyphs of runs.
    var glyphCount: Int { segments.reduce(0) { $0 + $1.glyphs.count } }

    /// The number of rectangles that ``prepareUnderlines(using:)`` keeps, which
    /// ``BlockLayout/retainedBytes`` counts.
    var preparedRectangleCount: Int {
        preparedUnderlines.reduce(0) { $0 + $1.rectangles.count }
    }

    /// The pixels per point that ``prepareUnderlines(using:)`` places underlines at.
    ///
    /// iPhone and iPad displays have 2 or 3 pixels per point, and Mac displays have 1 or 2.
    static let preparedScales: [CGFloat] = [1, 2, 3]

    /// Finds the struck and underlined text of a Core Text line, or returns `nil` if it has none.
    ///
    /// - Parameters:
    ///   - line: The line.
    ///   - origin: Where the line starts on its baseline, in the block's coordinates.
    ///   - string: The attributed string of the line's paragraph, which the line's string range
    ///     indexes.
    init?(line: CTLine, origin: CGPoint, string: NSAttributedString) {
        let lineRange = CTLineGetStringRange(line)
        let characters = lineRange.location..<(lineRange.location + lineRange.length)
        let spans = Spans(in: string, range: characters)
        guard !spans.isEmpty else {
            return nil
        }
        var runs: [Run] = []
        for run in CTLineGetGlyphRuns(line) as? [CTRun] ?? [] {
            let count = CTRunGetGlyphCount(run)
            let runAttributes = CTRunGetAttributes(run) as? [NSAttributedString.Key: Any]
            guard count > 0, let font = runAttributes?[.font] as? UIFont else {
                continue
            }
            var glyphs = [CGGlyph](repeating: 0, count: count)
            var positions = [CGPoint](repeating: .zero, count: count)
            var advances = [CGSize](repeating: .zero, count: count)
            var offsets = [CGPoint](repeating: .zero, count: count)
            var indices = [CFIndex](repeating: 0, count: count)
            CTRunGetGlyphs(run, CFRange(), &glyphs)
            CTRunGetPositions(run, CFRange(), &positions)
            CTRunGetBaseAdvancesAndOrigins(run, CFRange(), &advances, &offsets)
            CTRunGetStringIndices(run, CFRange(), &indices)
            runs.append(
                Run(
                    font: font,
                    glyphs: (0..<count).map { glyph in
                        let x = origin.x + positions[glyph].x
                        return Glyph(
                            index: indices[glyph],
                            id: glyphs[glyph],
                            position: CGPoint(x: x, y: origin.y - positions[glyph].y),
                            pen: x - offsets[glyph].x,
                            advance: advances[glyph].width
                        )
                    }
                )
            )
        }
        self.init(
            runs: runs,
            baseline: origin.y,
            characters: characters,
            text: string.string as NSString,
            spans: spans
        )
    }

    /// Finds the struck and underlined text of a line from its runs, or returns `nil` if it has
    /// none.
    ///
    /// A strikethrough or an underline over glyphs of one run that share a color starts at the
    /// pen position of the first glyph and spans their advances, unless `extent` gives where it
    /// lies.
    ///
    /// - Parameters:
    ///   - runs: The line's runs, without those that hold neither struck nor underlined text if
    ///     the caller leaves them out.
    ///   - baseline: The line's baseline, in the block's coordinates.
    ///   - characters: The UTF-16 offsets of the line's characters in `text`, with the line
    ///     break that ends it.
    ///   - text: The text that the glyphs' offsets index.
    ///   - spans: The struck and underlined text among the line's characters, which may hold that
    ///     of other lines too.
    ///   - extent: Returns the left edge and the width in points of a segment's glyphs, which it
    ///     finds from the smallest and the largest `index` among them, or `nil` to use the glyphs'
    ///     pen positions and advances. Its second argument holds the offsets that earlier segments
    ///     of the same kind claimed, and `extent` adds the ones that it claims, so that two runs
    ///     over one character can draw it once.
    init?(
        runs: [Run],
        baseline: CGFloat,
        characters: Range<Int>,
        text: NSString,
        spans: Spans,
        extent: ((ClosedRange<Int>, inout Set<Int>) -> (minX: CGFloat, width: CGFloat)?)? = nil
    ) {
        var end = characters.upperBound
        while end > characters.lowerBound,
            let scalar = Unicode.Scalar(text.character(at: end - 1)),
            scalar.properties.isWhitespace
        {
            end -= 1
        }
        var found: (range: Range<Int>, span: Spans.Span?) = (0..<0, nil)
        var segments: [Segment] = []
        for run in runs where !run.glyphs.isEmpty {
            var bounds: [CGRect] = []
            for isUnderline in [false, true] {
                var segment: Segment?
                for (glyph, place) in run.glyphs.enumerated() {
                    let index = place.index
                    if !found.range.contains(index) {
                        found = spans.span(at: index)
                    }
                    guard let span = found.span, isUnderline ? span.isUnderlined : span.isStruck
                    else {
                        segment.map { segments.append($0) }
                        segment = nil
                        continue
                    }
                    let color = span.color
                    let isTrailingWhiteSpace = index >= end
                    if let current = segment,
                        !current.color.isEqual(color)
                            || current.isTrailingWhiteSpace != isTrailingWhiteSpace
                    {
                        segments.append(current)
                        segment = nil
                    }
                    var current =
                        segment.take()
                        ?? Segment(
                            isUnderline: isUnderline,
                            font: run.font,
                            color: color,
                            minX: place.pen,
                            width: 0,
                            isTrailingWhiteSpace: isTrailingWhiteSpace,
                            characters: index...index
                        )
                    current.width += place.advance
                    let first = min(current.characters.lowerBound, index)
                    let last = max(current.characters.upperBound, index)
                    current.characters = first...last
                    if isUnderline, bounds.isEmpty {
                        bounds = Self.bounds(of: run)
                    }
                    if isUnderline, bounds[glyph].minY < 0, !bounds[glyph].isEmpty,
                        !Self.underlineCrossesInk(at: index, in: text)
                    {
                        current.glyphs.append(place.id)
                        current.positions.append(place.position)
                    }
                    segment = current
                }
                segment.map { segments.append($0) }
            }
        }
        guard !segments.isEmpty else {
            return nil
        }
        if let extent {
            var claimed: [Bool: Set<Int>] = [:]
            for index in segments.indices {
                let segment = segments[index]
                if let (minX, width) = extent(
                    segment.characters,
                    &claimed[segment.isUnderline, default: []]
                ) {
                    segments[index].minX = minX
                    segments[index].width = width
                }
            }
        }
        self.baseline = baseline
        self.segments = segments.sorted { $0.minX < $1.minX }
    }

    /// Returns the bounds of each glyph of a run, in points from where the glyph sits, with y
    /// growing upward.
    private static func bounds(of run: Run) -> [CGRect] {
        var bounds = [CGRect](repeating: .zero, count: run.glyphs.count)
        CTFontGetBoundingRectsForGlyphs(
            run.font as CTFont,
            .horizontal,
            run.glyphs.map(\.id),
            &bounds,
            run.glyphs.count
        )
        return bounds
    }

    /// Places the underlines at each scale in ``preparedScales`` and keeps their rectangles for
    /// ``rectangles(scale:)``.
    ///
    /// An underline breaks around the ink of the glyphs that reach below the baseline, and finding
    /// that ink walks the outline of each glyph. Call this where the line is laid out, off the
    /// main thread, so that drawing the line at one of those scales walks no outline.
    ///
    /// - Parameter inkExtents: The ink that the other lines of the block found, which this call
    ///   reads and adds to.
    mutating func prepareUnderlines(using inkExtents: inout InkExtents) {
        guard segments.contains(where: \.isUnderline) else {
            return
        }
        var prepared: [(scale: CGFloat, rectangles: [TextRectangle])] = []
        for scale in Self.preparedScales {
            prepared.append((scale, underlines(scale: scale, using: &inkExtents)))
        }
        preparedUnderlines = prepared
    }

    /// Returns the rectangles that draw the strikethroughs and then the underlines.
    ///
    /// If ``prepareUnderlines(using:)`` placed the underlines at `scale`, the underlines are its
    /// rectangles. Otherwise this call places them, which walks the outlines of the glyphs that
    /// they break around.
    ///
    /// - Parameter scale: The pixels per point of the display that the rectangles draw on.
    /// - Returns: The rectangles in the block's coordinates.
    func rectangles(scale: CGFloat) -> [TextRectangle] {
        if let prepared = preparedUnderlines.first(where: { $0.scale == scale }) {
            return strikethroughs(scale: scale) + prepared.rectangles
        }
        var inkExtents = InkExtents()
        return strikethroughs(scale: scale) + underlines(scale: scale, using: &inkExtents)
    }

    /// Returns the rectangles of the strikethroughs.
    ///
    /// Each segment strikes through its font's x-height at half height. The x-height counts as half
    /// an em in a font that gives none. Segments that touch, share a color and center on the same
    /// pixel row draw as one rectangle, as thick as the thickest of them.
    private func strikethroughs(scale: CGFloat) -> [TextRectangle] {
        var rectangles: [TextRectangle] = []
        var pieces: [(segments: [Segment], center: CGFloat, thickness: CGFloat)] = []
        for segment in segments where !segment.isUnderline {
            let thickness = Self.thickness(of: segment.font, scale: scale)
            let xHeight =
                segment.font.xHeight > 0 ? segment.font.xHeight : segment.font.pointSize / 2
            let top = (-xHeight / 2 * scale - thickness / 2).rounded()
            let center = top + thickness / 2
            if let last = pieces.indices.last, pieces[last].center == center,
                Self.continues(pieces[last].segments, with: segment)
            {
                pieces[last].segments.append(segment)
                pieces[last].thickness = max(pieces[last].thickness, thickness)
            } else {
                pieces.append(([segment], center, thickness))
            }
        }
        for piece in pieces {
            guard let extent = Self.extent(of: piece.segments) else {
                continue
            }
            rectangles.append(
                TextRectangle(
                    kind: .strikethrough,
                    frame: CGRect(
                        x: extent.minX,
                        y: baseline + (piece.center - piece.thickness / 2) / scale,
                        width: extent.maxX - extent.minX,
                        height: piece.thickness / scale
                    ),
                    color: piece.segments[0].color
                )
            )
        }
        return rectangles
    }

    /// Returns the underlines before they break around the ink of glyphs, each with the segments
    /// that it spans, its left and right edges, the top and bottom of its band in the block's
    /// coordinates and its thickness in points.
    ///
    /// Underlined segments that touch and share a color share one underline. It is as thick as
    /// the thickest underline of their fonts, and centered where the lowest of those underlines
    /// would be centered.
    private func underlineBands(
        scale: CGFloat
    ) -> [(
        piece: [Segment], minX: CGFloat, maxX: CGFloat, top: CGFloat, bottom: CGFloat,
        thickness: CGFloat
    )] {
        var pieces: [[Segment]] = []
        for segment in segments where segment.isUnderline {
            if let last = pieces.indices.last, Self.continues(pieces[last], with: segment) {
                pieces[last].append(segment)
            } else {
                pieces.append([segment])
            }
        }
        return pieces.compactMap { piece in
            guard let extent = Self.extent(of: piece) else {
                return nil
            }
            var thickness: CGFloat = 0
            var center = -CGFloat.infinity
            for segment in piece {
                let ownThickness = Self.thickness(of: segment.font, scale: scale)
                let position = -CTFontGetUnderlinePosition(segment.font) * scale
                let ownTop = max(ownThickness, (position - ownThickness / 2).rounded())
                thickness = max(thickness, ownThickness)
                center = max(center, ownTop + ownThickness / 2)
            }
            return (
                piece,
                extent.minX,
                extent.maxX,
                baseline + (center - thickness / 2) / scale,
                baseline + (center + thickness / 2) / scale,
                thickness / scale
            )
        }
    }

    /// Returns the rectangles of the underlines, which break around the ink of the glyphs.
    private func underlines(scale: CGFloat, using inkExtents: inout InkExtents) -> [TextRectangle] {
        var rectangles: [TextRectangle] = []
        for (piece, minX, maxX, top, bottom, gap) in underlineBands(scale: scale) {
            let band = (top: top, bottom: bottom)
            var inked: [(minX: CGFloat, maxX: CGFloat)] = []
            for segment in piece {
                for (glyph, position) in zip(segment.glyphs, segment.positions) {
                    guard
                        let ink = inkExtents.extent(
                            of: glyph,
                            in: segment.font,
                            from: position.y - band.bottom,
                            to: position.y - band.top
                        )
                    else {
                        continue
                    }
                    inked.append((position.x + ink.minX - gap, position.x + ink.maxX + gap))
                }
            }
            inked.sort { $0.minX < $1.minX }
            var start = minX
            let end = maxX
            func draw(to stop: CGFloat) {
                guard stop - start >= gap * 0.75 else {
                    return
                }
                rectangles.append(
                    TextRectangle(
                        kind: .underline,
                        frame: CGRect(
                            x: start,
                            y: band.top,
                            width: stop - start,
                            height: band.bottom - band.top
                        ),
                        color: piece[0].color
                    )
                )
            }
            for ink in inked where ink.maxX > start && ink.minX < end {
                if ink.minX > start {
                    draw(to: ink.minX)
                }
                start = max(start, ink.maxX)
            }
            if start < end {
                draw(to: end)
            }
        }
        return rectangles
    }

    /// Returns where a strikethrough or an underline over some touching segments starts and ends,
    /// or `nil` if they are all white space at the end of the line or have no width.
    ///
    /// It starts where the first segment that is not such white space starts, and is as wide as
    /// those segments rounded up to whole points.
    private static func extent(of segments: [Segment]) -> (minX: CGFloat, maxX: CGFloat)? {
        let covered = segments.filter { !$0.isTrailingWhiteSpace }
        guard let first = covered.first, let last = covered.last else {
            return nil
        }
        let width = wholePoints(last.maxX - first.minX)
        return width == 0 ? nil : (first.minX, first.minX + width)
    }

    /// Returns whether a segment touches the last of some segments and shares its color.
    private static func continues(_ segments: [Segment], with segment: Segment) -> Bool {
        guard let last = segments.last else {
            return false
        }
        return last.color.isEqual(segment.color)
            && abs(last.maxX - segment.minX) < touchingDistance
    }

    /// How close two segments can be and still count as touching, in points.
    private static let touchingDistance: CGFloat = 0.01

    /// Returns a width rounded up to whole points, as TextKit sizes a strikethrough or an
    /// underline, without rounding up a width that is whole up to the error of adding advances.
    private static func wholePoints(_ width: CGFloat) -> CGFloat {
        (width - 0.0001).rounded(.up)
    }

    /// Returns a font's underline thickness rounded up to whole pixels, in pixels.
    private static func thickness(of font: UIFont, scale: CGFloat) -> CGFloat {
        max(1, (CTFontGetUnderlineThickness(font) * scale).rounded(.up))
    }

    /// Returns whether TextKit draws an underline through the ink of the character at an index
    /// rather than breaking the underline around it.
    ///
    /// TextKit drew underlines through Han, kana and Hangul, and broke them around Chinese and
    /// Japanese punctuation, fullwidth Latin letters and symbols such as ㈱ (iOS 27.2 simulator,
    /// 2026-12-20).
    private static func underlineCrossesInk(at index: Int, in text: NSString) -> Bool {
        let cluster = text.rangeOfComposedCharacterSequence(at: index)
        guard let scalar = text.substring(with: cluster).unicodeScalars.first else {
            return false
        }
        if scalar.properties.isIdeographic {
            return true
        }
        switch scalar.value {
        case 0x1100...0x11FF, 0x3041...0x3096, 0x309D...0x309F, 0x30A1...0x30FA, 0x30FD...0x30FF,
            0x3131...0x318E, 0x31F0...0x31FF, 0x3200...0x321E, 0x3260...0x327E, 0x32D0...0x32FE,
            0x3300...0x3357, 0xA960...0xA97F, 0xAC00...0xD7A3, 0xD7B0...0xD7FB, 0xFF66...0xFF6F,
            0xFF71...0xFF9D, 0xFFA0...0xFFDC, 0x1B000...0x1B16F:
            return true
        default:
            return false
        }
    }

    /// Returns the leftmost and rightmost ink of a glyph between two heights, or `nil` if the
    /// glyph has no ink there.
    ///
    /// The heights and the result are in the glyph's coordinates, whose y axis points up from
    /// the glyph's origin.
    ///
    /// Curves split into ``curveSteps`` lines. Core Graphics intersects paths with curves
    /// flattened more coarsely, which put the ink of a 53-point glyph 0.01 points inside
    /// where TextKit breaks an underline (iOS 27.2 simulator, 2026-12-20).
    private static func inkExtent(
        of glyph: CGGlyph,
        in font: UIFont,
        from low: CGFloat,
        to high: CGFloat
    ) -> (minX: CGFloat, maxX: CGFloat)? {
        guard let path = CTFontCreatePathForGlyph(font as CTFont, glyph, nil) else {
            return nil
        }
        let bounds = path.boundingBoxOfPath
        guard bounds.minY <= high, bounds.maxY >= low else {
            return nil
        }
        var minX = CGFloat.infinity
        var maxX = -CGFloat.infinity
        var current = CGPoint.zero
        var start = CGPoint.zero
        func line(to point: CGPoint) {
            defer { current = point }
            guard current.y != point.y else {
                if current.y >= low, current.y <= high {
                    minX = min(minX, current.x, point.x)
                    maxX = max(maxX, current.x, point.x)
                }
                return
            }
            let first = (low - current.y) / (point.y - current.y)
            let second = (high - current.y) / (point.y - current.y)
            let entry = max(0, min(first, second))
            let exit = min(1, max(first, second))
            guard entry <= exit else {
                return
            }
            for t in [entry, exit] {
                let x = current.x + (point.x - current.x) * t
                minX = min(minX, x)
                maxX = max(maxX, x)
            }
        }
        path.applyWithBlock { element in
            let points = element.pointee.points
            switch element.pointee.type {
            case .moveToPoint:
                current = points[0]
                start = current
            case .addLineToPoint:
                line(to: points[0])
            case .addQuadCurveToPoint:
                let from = current
                for step in 1...curveSteps {
                    let t = CGFloat(step) / CGFloat(curveSteps)
                    let u = 1 - t
                    line(
                        to: CGPoint(
                            x: u * u * from.x + 2 * u * t * points[0].x + t * t * points[1].x,
                            y: u * u * from.y + 2 * u * t * points[0].y + t * t * points[1].y
                        )
                    )
                }
            case .addCurveToPoint:
                let from = current
                for step in 1...curveSteps {
                    let t = CGFloat(step) / CGFloat(curveSteps)
                    let u = 1 - t
                    let a = u * u * u
                    let b = 3 * u * u * t
                    let c = 3 * u * t * t
                    let d = t * t * t
                    line(
                        to: CGPoint(
                            x: a * from.x + b * points[0].x + c * points[1].x + d * points[2].x,
                            y: a * from.y + b * points[0].y + c * points[1].y + d * points[2].y
                        )
                    )
                }
            case .closeSubpath:
                line(to: start)
            @unknown default:
                break
            }
        }
        guard minX <= maxX else {
            return nil
        }
        return (minX, maxX)
    }

    /// The lines that ``inkExtent(of:in:from:to:)`` splits each curve into.
    private static let curveSteps = 32
}

extension TextDecorations {
    /// The leftmost and rightmost ink of glyphs between two heights, which a block finds once
    /// for each glyph, font and pair of heights.
    ///
    /// An underline often breaks around the same few glyphs many times, such as the g, p and y
    /// of a long link, so the lines of a block share one set.
    struct InkExtents {
        private struct Key: Hashable {
            var font: SharedFont
            var glyph: CGGlyph
            var low: CGFloat
            var high: CGFloat
        }

        private var extents: [Key: (minX: CGFloat, maxX: CGFloat)?] = [:]

        /// Returns ``TextDecorations/inkExtent(of:in:from:to:)`` for a glyph, and keeps the
        /// extent the first time.
        mutating func extent(
            of glyph: CGGlyph,
            in font: UIFont,
            from low: CGFloat,
            to high: CGFloat
        ) -> (minX: CGFloat, maxX: CGFloat)? {
            let key = Key(font: SharedFont(font), glyph: glyph, low: low, high: high)
            if let extent = extents[key] {
                return extent
            }
            let extent = TextDecorations.inkExtent(of: glyph, in: font, from: low, to: high)
            extents[key] = extent
            return extent
        }
    }
}
