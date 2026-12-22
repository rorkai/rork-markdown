import CoreText
package import UIKit

/// One line of a laid-out block, in the block's coordinates.
package struct LaidOutLine: Equatable, Sendable {
    /// The line's box, with the space that its line height adds above and below the glyphs.
    ///
    /// The boxes of consecutive lines in one paragraph touch.
    package var bounds: CGRect

    /// The distance in points from the top of the block to the line's baseline.
    package var baseline: CGFloat
}

/// A link in a laid-out block.
package struct LinkArea: Equatable, Sendable {
    /// The destination, with its backslash escapes and character references resolved.
    package var destination: String

    /// The link's text as the reader sees it.
    package var text: String

    /// The UTF-16 offsets of the link in ``UnitLayout/text``.
    package var range: Range<Int>

    /// The rectangles that the link's text covers, one for each line, in the block's coordinates.
    package var frames: [CGRect]
}

/// The box that takes the place of a picture in a laid-out block.
package struct AttachmentArea: Equatable, Sendable {
    /// The offset of the picture's `!` in the reply's source, in UTF-16 code units.
    package var identity: UInt32

    /// The box in the block's coordinates.
    package var frame: CGRect
}

/// One block laid out by TextKit 2 at a fixed width, ready to draw.
///
/// You can build and draw a layout on any thread, but only one thread may use it at a time. Each
/// layout owns its TextKit objects and shares nothing with other layouts, so many layouts can be
/// built at once. The time to build one grows with the length of the block's text.
///
/// TextKit sizes a line only from the fonts in its text. Before layout, each character that the
/// style's font cannot show gets the font that the system draws it with. Glyphs from those fonts,
/// and combining marks, can still reach beyond their line, so the layout measures the ink of each
/// paragraph that holds them. If the ink reaches past a line, the paragraph gets taller lines. No
/// ink then reaches into the next line or above or below the block.
///
/// Nested quotes and lists stop indenting at half the width, so deeply nested text stays inside
/// the block.
package final class BlockLayout: UnitLayout {
    /// The width in points of the area that the block fills.
    ///
    /// Lines wrap at this width when ``wrapsLines`` is true.
    package let width: CGFloat

    /// Whether lines wrap at ``width``.
    ///
    /// The lines of a code block at the root of the reply do not wrap, and neither do those of a
    /// table cell while the table measures them. A line wraps only past ``maximumUnwrappedWidth``.
    package let wrapsLines: Bool

    /// The width in points of the widest line and the padding after it, which is at least
    /// ``width``.
    ///
    /// It is larger than ``width`` only when lines do not wrap.
    package private(set) var contentWidth: CGFloat = 0

    /// The width in points at which a line that does not wrap at ``width`` wraps after all.
    ///
    /// Core Animation places layers in single precision, which is exact to a hundredth of a
    /// point up to this width. A line of any length then scrolls and draws in place.
    package nonisolated static let maximumUnwrappedWidth: CGFloat = 100_000

    /// The height in points, which holds every line and its ink.
    package private(set) var height: CGFloat = 0

    /// The lines from top to bottom.
    package private(set) var lines: [LaidOutLine] = []

    /// The space in points that belongs above the layout when it is one unit of a block and
    /// follows another unit, such as the gap before an item of a loose list.
    ///
    /// It includes the line spacing of the first paragraph, which TextKit leaves out above the
    /// first line of a layout.
    package private(set) var leadingSpacing: CGFloat = 0

    /// The distance in points from the top of the layout to where the next unit of the same block
    /// starts, before that unit's ``leadingSpacing``.
    ///
    /// TextKit puts a paragraph's line spacing above its lines, so this distance leaves out the
    /// line spacing below the last line that ``height`` keeps.
    package private(set) var advance: CGFloat = 0

    private var firstParagraphLineSpacing: CGFloat = 0

    /// The space in points to the right of lines that do not wrap.
    private let trailingPadding: CGFloat

    /// The top of the first line's box and the lowest bottom of a line's glyphs or of a quote's
    /// rule, or `nil` without lines.
    ///
    /// The glyphs of the style's fonts stay within their lines, so the spacing that a line height
    /// adds below a line holds no ink. A paragraph with a combining mark or a character in another
    /// font counts the spacing below each of its lines, because the layout grows a line and the
    /// spacing below it to hold tall marks. At the standard text size on the iOS 27.2 simulator
    /// (2026-12-20), a g with twelve U+0316 below it took a line of 71 points, where the core gives
    /// the line 22 points and lets the marks reach below it. A quote's rule runs through the
    /// spacing.
    package private(set) var verticalInkExtent: ClosedRange<CGFloat>?

    /// The links in the order of the text.
    package private(set) var links: [LinkArea] = []

    /// The text as the reader sees it, which VoiceOver reads.
    package let text: String

    /// The length of ``text`` in UTF-16 code units.
    package let textLength: Int

    /// The offsets in ``text`` where the paragraphs start that hold only a thematic break.
    package let thematicBreakParagraphs: Set<Int>

    package let inkCanLeaveItsLine = false

    /// About how many bytes of memory the layout keeps.
    ///
    /// A layout keeps its TextKit objects whatever the length of its text. On an iOS 27.2
    /// simulator (2026-12-15), a layout of one character took 6.2 KB, and each further UTF-16 code
    /// unit of text took about 49 bytes. The estimate also counts the link destinations.
    package private(set) var retainedBytes = 0

    /// The rectangle that drawing the block with TextKit may paint, in the block's coordinates.
    ///
    /// It spans the block's height and the rendering surface that TextKit gives each line. A
    /// surface can reach well past the ink, the more so the larger the text.
    package private(set) var drawingBounds: CGRect = .zero

    /// The horizontal extent of the ink that ``glyphRuns(lines:)`` and
    /// ``rectangles(lines:scale:)`` draw for all lines, in the block's coordinates, or `nil` if
    /// none of its glyphs and rectangles has bounds.
    ///
    /// Each glyph counts with ``GlyphRasterizer/inkBounds(of:in:)`` at its position. A
    /// strikethrough or an underline counts with the edges that it stays within at any scale. The
    /// extent reaches 2 points farther on each side and out to whole points, because antialiasing
    /// and placing bitmaps on whole pixels move the drawn pixels past those bounds. Across the
    /// layout samples they reached up to 1.77 pixels past them at 2x and 3x (iOS 27.2 simulator,
    /// 2026-12-20). Rounding out to whole points holds whole pixels at 1x, where a pixel is a point.
    ///
    /// ``prepareGlyphRuns()`` measures the extent where the block is laid out. Otherwise the first
    /// read lays out each line again with Core Text.
    package var horizontalInkExtent: ClosedRange<CGFloat>? { ink.extent }

    /// The sizes of the largest ink among the glyphs that ``glyphRuns(lines:)`` draws for all
    /// lines, or `nil` until the block measures its ink.
    ///
    /// ``prepareGlyphRuns()`` measures the ink where the block is laid out, and so does the first
    /// read of ``horizontalInkExtent``.
    package var largestGlyphInk: LargestGlyphInk? { measuredInk?.largestGlyphs }

    private var measuredInk: (extent: ClosedRange<CGFloat>?, largestGlyphs: LargestGlyphInk)?

    private var ink: (extent: ClosedRange<CGFloat>?, largestGlyphs: LargestGlyphInk) {
        if let measuredInk {
            return measuredInk
        }
        let ink = measureInk()
        measuredInk = ink
        return ink
    }

    private let style: LayoutStyle
    private let contentStorage = NSTextContentStorage()
    private let layoutManager = NSTextLayoutManager()
    private var lineFragments: [(fragment: NSTextLayoutFragment, index: Int)] = []

    /// The horizontal extent in points of the area that each line's paragraph draws, by line.
    private var lineDrawingExtents: [(minX: CGFloat, maxX: CGFloat)] = []
    private var lineParagraphs: [LineParagraph] = []

    /// The rules beside quotes and those that draw thematic breaks.
    private var placedRules: [TextRectangle] = []

    /// The indices in ``placedRules`` of the rules on each line, or no entries without any rule.
    private var rulesByLine: [[Int]] = []
    private var taskBoxes: [(frame: CGRect, isChecked: Bool, line: Int)] = []

    /// The glyph runs, text backgrounds, strikethroughs and underlines of each line, by line,
    /// after ``prepareGlyphRuns()`` found that the block draws from runs.
    private var preparedLines: [LineDrawing]?

    /// The glyph runs, text backgrounds, strikethroughs and underlines of one line, in the block's
    /// coordinates.
    private struct LineDrawing {
        var runs: [GlyphRun]
        var backgrounds: [TextRectangle]
        var decorations: TextDecorations?
    }

    /// Whether ``glyphRuns(lines:)`` and ``rectangles(lines:scale:)`` hold everything that
    /// ``draw(lines:in:for:)`` draws, so that a glyph atlas can draw the block as TextKit does.
    ///
    /// It is false when TextKit ends a line with a glyph that the text does not hold, such as the
    /// hyphen at a break after a soft hyphen. It is also false when Core Text draws an outline
    /// glyph from a font with color glyphs, such as the lone regional indicator of a flag that is
    /// still streaming in. Core Graphics puts such a glyph on whole pixels by a rule of its own,
    /// which moved a lone regional indicator a pixel away from its bitmap's place in most lines
    /// (iOS 27.2 simulator, 2026-12-19).
    ///
    /// It is false for a block with struck text in a font whose x-height is not positive, because
    /// a strikethrough sits at half the x-height. On Mac Catalyst, Tibetan falls back to Kokonor,
    /// whose x-height is −6.695 points at 17 points, and TextKit still drew the strikethrough
    /// above the baseline (macOS 27.0.1, 2026-12-20).
    ///
    /// It is false for a block with a background, such as a code span's, and a default-ignorable
    /// character, such as a zero-width space or a right-to-left mark. TextKit counted the font of
    /// a right-to-left mark after a code span in the background's height in a heading, and left
    /// it out in a heading inside a quote (iOS 27.2 simulator, 2026-12-16).
    ///
    /// It is false when Core Text orders the characters of a line differently from TextKit,
    /// because the glyphs would then draw outside the link areas that TextKit gives. It is also
    /// false for a block with a directional embedding, override or isolate. TextKit put the text
    /// of an isolate in a quote on the other side of the right-to-left text before it than
    /// Core Text did (iOS 27.2 simulator, 2026-12-16), and an override can reorder text that has
    /// no right-to-left letters.
    ///
    /// If ``prepareGlyphRuns()`` has not run, it is also false for a block longer than
    /// ``maximumLengthDrawnFromRuns``, because the first read and the first runs both lay out its
    /// paragraphs again with Core Text on the main thread. The first read checks the text's
    /// attributes and lays out again each line that ends inside a word, and every line of a block
    /// with right-to-left text, with struck text or with a character that can draw as emoji. A
    /// layout that never draws from runs does none of that work.
    package private(set) lazy var isDrawableFromRuns =
        textLength <= Self.maximumLengthDrawnFromRuns && !hasTextThatRunsMiss()
        && !hasLinesThatCoreTextLaysOutDifferently()

    /// The most UTF-16 code units that a block can hold to draw from runs without
    /// ``prepareGlyphRuns()``.
    ///
    /// For a Japanese paragraph of this length, the first read of ``isDrawableFromRuns`` and the
    /// runs and rectangles of 50 lines took 3.7 ms together, and the time grows with the length.
    /// Right-to-left text costs more, because the first read lays out every line. For an Arabic
    /// paragraph of 2,000 characters, the first read took 6.0 ms and the runs of its 45 lines
    /// 5.0 ms (Debug build on the iOS 27.2 simulator, 2026-12-16).
    package static let maximumLengthDrawnFromRuns = 2_048

    /// Sets ``isDrawableFromRuns`` and, if the block draws from runs, keeps the glyph runs, text
    /// backgrounds, strikethroughs and underlines of every line for ``glyphRuns(lines:)`` and
    /// ``rectangles(lines:scale:)``.
    ///
    /// Core Text lays out each line once, and the same line serves the checks behind
    /// ``isDrawableFromRuns`` and the runs. Without this call, the first read of
    /// ``isDrawableFromRuns``, ``glyphRuns(lines:)`` and ``rectangles(lines:scale:)`` each lay out
    /// the lines again. Call it where the block is laid out, off the main thread, so that drawing
    /// the block on the main thread only copies the runs. A block of any length can then draw
    /// from runs, because no part of the work is left for the main thread. The underlines break
    /// around the ink of the glyphs here too, at 1, 2 and 3 pixels per point.
    ///
    /// ``retainedBytes`` counts the runs as 18 bytes for each glyph and 320 for each run. On an
    /// iOS 27.2 simulator (2026-12-17), the malloc statistics grew by 26 bytes for each glyph of
    /// a Latin paragraph, with 40 glyphs to a run, and by 56 bytes for each glyph of the text
    /// correctness samples, with 8.5 glyphs to a run. It counts each part of a strikethrough or
    /// an underline as a run, and each glyph that an underline keeps to break around as a glyph.
    /// It also counts the size in memory of each underline rectangle at each of the three scales.
    package func prepareGlyphRuns() {
        guard preparedLines == nil else {
            return
        }
        guard !hasTextThatRunsMiss() else {
            isDrawableFromRuns = false
            return
        }
        let hasRightToLeftText = hasRightToLeftText
        var typesetters = CoreTextTypesetters()
        var drawings: [LineDrawing] = []
        drawings.reserveCapacity(lineFragments.count)
        var glyphCount = 0
        var runCount = 0
        var rectangleCount = 0
        var inkExtents = TextDecorations.InkExtents()
        for position in lineFragments.indices {
            guard let (coreTextLine, origin) = coreTextLine(at: position, using: &typesetters)
            else {
                drawings.append(LineDrawing(runs: [], backgrounds: []))
                continue
            }
            let (fragment, index) = lineFragments[position]
            let string = fragment.textLineFragments[index].attributedString
            var decorations =
                hasStruckText || hasUnderlinedText
                ? TextDecorations(line: coreTextLine, origin: origin, string: string) : nil
            if coreTextLaysOut(
                coreTextLine,
                unlikeLineAt: position,
                hasRightToLeftText: hasRightToLeftText
            ) || Self.drawsOutlineFromColorFont(coreTextLine)
                || decorations?.strikesThroughFontWithoutXHeight == true
            {
                isDrawableFromRuns = false
                return
            }
            decorations?.prepareUnderlines(using: &inkExtents)
            let runs = Self.glyphRuns(of: coreTextLine, at: origin)
            glyphCount += runs.reduce(0) { $0 + $1.glyphs.count } + (decorations?.glyphCount ?? 0)
            runCount += runs.count + (decorations?.segmentCount ?? 0)
            rectangleCount += decorations?.preparedRectangleCount ?? 0
            drawings.append(
                LineDrawing(
                    runs: runs,
                    backgrounds: Self.backgrounds(of: coreTextLine, at: origin, in: string),
                    decorations: decorations
                )
            )
        }
        isDrawableFromRuns = true
        preparedLines = drawings
        measuredInk = measureInk()
        retainedBytes +=
            18 * glyphCount + 320 * runCount + MemoryLayout<TextRectangle>.stride * rectangleCount
    }

    private func measureInk() -> (extent: ClosedRange<CGFloat>?, largestGlyphs: LargestGlyphInk) {
        var ink = HorizontalInk(glyphInkBounds: style.glyphInkBounds)
        if let preparedLines {
            for drawing in preparedLines {
                Self.add(drawing, to: &ink)
            }
        } else {
            let hasStruckOrUnderlinedText = hasStruckText || hasUnderlinedText
            forEachCoreTextLine(lines: lineFragments.indices) { line, origin, string in
                Self.add(
                    LineDrawing(
                        runs: Self.glyphRuns(of: line, at: origin),
                        backgrounds: Self.backgrounds(of: line, at: origin, in: string),
                        decorations: hasStruckOrUnderlinedText
                            ? TextDecorations(line: line, origin: origin, string: string) : nil
                    ),
                    to: &ink
                )
            }
        }
        for rule in placedRules {
            ink.add(rule.frame.minX...rule.frame.maxX)
        }
        for box in taskBoxes {
            ink.add(box.frame.minX...box.frame.maxX)
        }
        return (ink.drawnExtent, ink.largestGlyphs)
    }

    /// Adds the glyphs, backgrounds and decorations of a line to an extent of ink.
    private static func add(_ drawing: LineDrawing, to ink: inout HorizontalInk) {
        ink.add(drawing.runs)
        for background in drawing.backgrounds {
            ink.add(background.frame.minX...background.frame.maxX)
        }
        if let decorations = drawing.decorations?.horizontalExtent {
            ink.add(decorations)
        }
    }

    /// Where the paragraph that holds a line starts.
    private struct LineParagraph {
        /// The UTF-16 offset of the paragraph's first character in the block's text.
        var start: Int

        /// The UTF-16 offset of the line's first character in the block's text.
        var lineStart: Int

        var location: any NSTextLocation
        var isRightToLeft: Bool
    }

    /// Lays out a block.
    ///
    /// - Parameters:
    ///   - block: The block. Its ranges count UTF-16 code units of `source`.
    ///   - source: The reply's source as UTF-16 code units.
    ///   - style: The fonts, colors and spacing of the block.
    ///   - width: The width in points that the text wraps at.
    ///   - children: The positions among the root's children to lay out, as ``LayoutUnits`` splits
    ///     them, or `nil` for the whole block.
    ///   - codeColors: The colors of the lines of a code block. Only a code block at the root
    ///     shows them.
    ///   - firstCodeLine: The index in the whole code block of the first line to lay out.
    ///   - gutterFonts: The core's font state that measures, together with Core Text, how far
    ///     ordered lists indent their items. Pass the state that the reply's other units use
    ///     whenever the reply lays out its text with the core, even if the core has turned down
    ///     every unit so far, so that all items of a list are measured alike. Pass `nil` when the
    ///     reply lays out all of its text with TextKit 2.
    ///   - wrapsLines: Whether lines wrap at `width`. The lines of a code block at the root never
    ///     do.
    package init(
        block: PatchBlock,
        source: SourceSpan,
        style: LayoutStyle,
        width: CGFloat,
        children: UnitChildren? = nil,
        codeColors: CodeColors = CodeColors(),
        firstCodeLine: Int = 0,
        gutterFonts: CoreFontState? = nil,
        wrapsLines: Bool = true
    ) {
        self.width = width
        self.style = style
        let kind = block.records.first?.kind
        self.wrapsLines = wrapsLines && kind != .code
        trailingPadding = kind == .code ? style.codeBlockPadding.right : 0
        let text = BlockText(
            block: block,
            source: source,
            style: style,
            width: width,
            children: children,
            codeColors: codeColors,
            firstCodeLine: firstCodeLine,
            gutterFonts: gutterFonts
        )
        let string = text.string
        self.text = string.string
        thematicBreakParagraphs = text.thematicBreakParagraphs
        textLength = string.length
        let fullRange = NSRange(location: 0, length: string.length)
        var styleFonts: Set<String> = []
        string.enumerateAttribute(.font, in: fullRange) { font, _, _ in
            if let font = font as? UIFont {
                styleFonts.insert(font.fontName)
            }
        }
        string.fixAttributes(in: fullRange)
        let inkChecked = Self.paragraphsToCheckForInk(in: string, styleFonts: styleFonts)
        let container = NSTextContainer(
            size: CGSize(width: self.wrapsLines ? width : Self.maximumUnwrappedWidth, height: 0)
        )
        container.lineFragmentPadding = 0
        contentStorage.addTextLayoutManager(layoutManager)
        layoutManager.textContainer = container
        contentStorage.attributedString = string
        if setRightToLeftParagraphs(in: string, text: text) {
            contentStorage.attributedString = string
        }
        layoutManager.ensureLayout(for: layoutManager.documentRange)
        for _ in 0..<2 where !inkChecked.isEmpty {
            guard raiseLinesToHoldInk(of: string, in: inkChecked) else {
                break
            }
            contentStorage.attributedString = string
            layoutManager.ensureLayout(for: layoutManager.documentRange)
        }
        measure(inkChecked: inkChecked)
        leadingSpacing = text.leadingSpacing + firstParagraphLineSpacing
        placeDecorations(text)
        if let ink = verticalInkExtent, let rules = placedRules.map(\.frame.maxY).max() {
            verticalInkExtent = ink.lowerBound...max(ink.upperBound, rules)
        }
        links = findLinks(in: string)
        retainedBytes = links.reduce(6_200 + 49 * textLength) { $0 + $1.destination.utf8.count }
    }

    /// Returns where ``draw(lines:in:for:)`` starts to draw a run of lines, in points from the top
    /// of the block.
    package func top(ofLines range: Range<Int>) -> CGFloat {
        range.lowerBound <= 0 || range.lowerBound >= lines.count
            ? 0 : lines[range.lowerBound].bounds.minY
    }

    /// Returns where ``draw(lines:in:for:)`` stops drawing a run of lines, in points from the top
    /// of the block.
    package func bottom(ofLines range: Range<Int>) -> CGFloat {
        range.upperBound < lines.count && range.upperBound > 0
            ? lines[range.upperBound].bounds.minY : height
    }

    /// Returns the run of lines from the first to the last that draws into a band of heights,
    /// with the block's top at a height.
    ///
    /// A line draws over its box, from ``top(ofLines:)`` to ``bottom(ofLines:)`` of the line
    /// alone. The boxes follow each other down the block, so two binary searches find the lines.
    ///
    /// - Parameters:
    ///   - heights: Distances in points in the coordinates that `top` is in.
    ///   - top: The height of the block's top.
    /// - Returns: The run of line indices, which is empty when no line draws into the band.
    package func lineIndices(drawingIn heights: Range<CGFloat>, placedAt top: CGFloat) -> Range<Int>
    {
        let first = lines.indices.partitioningIndex {
            top + bottom(ofLines: $0..<$0 + 1) > heights.lowerBound
        }
        let end = lines.indices.partitioningIndex {
            top + self.top(ofLines: $0..<$0 + 1) >= heights.upperBound
        }
        return first..<max(first, end)
    }

    /// Returns the UTF-16 offset in ``text`` of the caret position nearest to a point.
    ///
    /// - Parameter point: A point in the block's coordinates. A point above or below the lines
    ///   finds a position on the nearest line.
    /// - Returns: An offset from 0 to ``textLength``.
    package func offset(closestTo point: CGPoint) -> Int {
        guard let first = lines.first, let last = lines.last else {
            return 0
        }
        let documentRange = layoutManager.documentRange
        let y = min(max(point.y, first.bounds.minY), last.bounds.maxY - 0.5)
        let selections = layoutManager.textSelectionNavigation.textSelections(
            interactingAt: CGPoint(x: point.x, y: y),
            inContainerAt: documentRange.location,
            anchors: [],
            modifiers: [],
            selecting: false,
            bounds: CGRect(x: 0, y: 0, width: contentWidth, height: height)
        )
        guard let location = selections.first?.textRanges.first?.location else {
            return point.y < first.bounds.minY ? 0 : textLength
        }
        let offset = contentStorage.offset(from: documentRange.location, to: location)
        return min(max(0, offset), textLength)
    }

    /// Returns the offset of the caret position on a line nearest to a horizontal place, from
    /// the caret nearest to the middle of the line.
    ///
    /// The offset never splits a character, and ``offset(_:keptOnLine:startingAt:)`` moves it back
    /// onto the line where the line wraps. It comes from the hit test of TextKit 2, though, whose
    /// offsets and carets near the start of a line can lie on an earlier line, as on a line that
    /// starts with a combining mark or below a line separator that ends the text. On a line that
    /// starts inside a character and holds nothing after it, the offset can also be that
    /// character's end, whose caret lies at the start of the next line unless the text ends
    /// there.
    ///
    /// - Parameters:
    ///   - x: A distance in points from the left of the block.
    ///   - line: An index in ``lines``.
    /// - Returns: An offset from 0 to ``textLength``.
    package func offset(closestTo x: CGFloat, onLine line: Int) -> Int {
        guard lines.indices.contains(line) else {
            return line < 0 ? 0 : textLength
        }
        return offset(
            offset(closestTo: CGPoint(x: x, y: lines[line].bounds.midY)),
            keptOnLine: line,
            startingAt: start(ofLine: line)
        )
    }

    /// Returns the caret at a UTF-16 offset of ``text``, as tall as the line that holds it.
    ///
    /// - Parameter offset: An offset from 0 to ``textLength``.
    /// - Returns: A rectangle 2 points wide in the block's coordinates.
    package func caretRect(at offset: Int) -> CGRect {
        let documentStart = layoutManager.documentRange.location
        let offset = min(max(0, offset), textLength)
        var caret: CGRect?
        if let location = contentStorage.location(documentStart, offsetBy: offset) {
            layoutManager.enumerateTextSegments(
                in: NSTextRange(location: location),
                type: .standard,
                options: [.rangeNotRequired]
            ) { _, frame, _, _ in
                caret = frame
                return false
            }
        }
        guard let caret, let index = lineIndex(around: caret.midY) else {
            let line = lines.last?.bounds ?? .zero
            return CGRect(x: line.maxX, y: line.minY, width: 2, height: line.height)
        }
        let line = lines[index].bounds
        return CGRect(x: caret.minX, y: line.minY, width: 2, height: line.height)
    }

    /// Returns the heights of a line's box, which the carets and selections of TextKit 2 cover.
    ///
    /// - Parameter line: An index in ``lines``.
    /// - Returns: Distances in points from the top of the block.
    package func heights(ofLine line: Int) -> Range<CGFloat> {
        let bounds = lines[line].bounds
        return bounds.minY..<bounds.maxY
    }

    /// Returns the UTF-16 range of ``text`` on the lines that overlap a band of heights.
    ///
    /// - Parameter heights: Distances in points from the top of the block.
    /// - Returns: The range from the start of the first line in the band to the end of the last,
    ///   or an empty range when no line overlaps the band.
    package func textRange(onLinesIn heights: Range<CGFloat>) -> Range<Int> {
        let band = lineIndices(in: heights)
        return start(ofLine: band.lowerBound)..<start(ofLine: band.upperBound)
    }

    package func holdsCharacter(at offset: Int, onLinesIn heights: Range<CGFloat>) -> Bool {
        textRange(onLinesIn: heights).contains(offset)
    }

    /// Returns where some ranges of ``text`` lie on a line.
    ///
    /// In text that runs only left to right, the line itself knows where a range starts and ends.
    /// Other text needs a query of the text layout manager for each range, which takes longer the
    /// further the line is from the start of its paragraph.
    package func extents(
        of ranges: [Range<Int>],
        onLine line: Int
    ) -> [[ClosedRange<CGFloat>]] {
        let paragraph = lineParagraphs[line]
        guard !hasRightToLeftText, !paragraph.isRightToLeft else {
            return ranges.map { range in
                selectionRects(in: range, onLines: line..<line + 1).map {
                    $0.rect.minX...$0.rect.maxX
                }
            }
        }
        let (fragment, index) = lineFragments[line]
        let textLine = fragment.textLineFragments[index]
        let left = fragment.layoutFragmentFrame.minX + textLine.typographicBounds.minX
        return ranges.map { range in
            let start = textLine.locationForCharacter(at: range.lowerBound - paragraph.start).x
            let end = textLine.locationForCharacter(at: range.upperBound - paragraph.start).x
            return [left + start...max(left + start, min(left + end, contentWidth))]
        }
    }

    /// Returns the rectangles that a selection of a range of ``text`` covers on the lines that
    /// overlap a band of heights.
    ///
    /// The work grows with the lines in the band, not with the range. Each rectangle is one that
    /// ``selectionRects(in:)`` returns for the whole range.
    ///
    /// - Parameters:
    ///   - range: UTF-16 offsets of ``text``.
    ///   - heights: Distances in points from the top of the block.
    /// - Returns: The rectangles in the block's coordinates and in the order of the text, with
    ///   whether their paragraphs run right to left.
    package func selectionRects(
        in range: Range<Int>,
        onLinesIn heights: Range<CGFloat>
    ) -> [(rect: CGRect, isRightToLeft: Bool)] {
        let band = lineIndices(in: heights)
        guard !band.isEmpty else {
            return []
        }
        let around = start(ofLine: max(0, band.lowerBound - 2))..<start(ofLine: band.upperBound + 2)
        return selectionRects(in: range.clamped(to: around), onLines: band)
    }

    /// Returns the rectangles that a selection of a range of ``text`` covers, as tall as their
    /// lines.
    ///
    /// A rectangle that runs to the end of a line stops at ``contentWidth``.
    ///
    /// - Parameter range: UTF-16 offsets of ``text``.
    /// - Returns: One rectangle for each part of a line that the range covers, in the block's
    ///   coordinates and in the order of the text, with whether its paragraph runs right to left.
    package func selectionRects(in range: Range<Int>) -> [(rect: CGRect, isRightToLeft: Bool)] {
        selectionRects(in: range, onLines: lines.indices)
    }

    /// Returns the rectangles that a selection of a range of ``text`` covers on some of the lines.
    ///
    /// TextKit runs the rectangle of a line to the end of the line only when the range goes on
    /// past it. When a line breaks inside a Burmese syllable, the range has to go past the next
    /// line as well, so a caller that keeps only some lines passes a range that reaches two lines
    /// beyond them.
    private func selectionRects(
        in range: Range<Int>,
        onLines kept: Range<Int>
    ) -> [(rect: CGRect, isRightToLeft: Bool)] {
        let range = range.clamped(to: 0..<textLength)
        let documentStart = layoutManager.documentRange.location
        guard !range.isEmpty,
            let start = contentStorage.location(documentStart, offsetBy: range.lowerBound),
            let end = contentStorage.location(start, offsetBy: range.count),
            let textRange = NSTextRange(location: start, end: end)
        else {
            return []
        }
        var rects: [(rect: CGRect, isRightToLeft: Bool)] = []
        layoutManager.enumerateTextSegments(
            in: textRange,
            type: .selection,
            options: [.rangeNotRequired]
        ) { _, frame, _, _ in
            guard let index = lineIndex(around: frame.midY), kept.contains(index) else {
                return true
            }
            let line = lines[index].bounds
            let width = max(0, min(frame.maxX, contentWidth) - frame.minX)
            rects.append(
                (
                    CGRect(x: frame.minX, y: line.minY, width: width, height: line.height),
                    lineParagraphs[index].isRightToLeft
                )
            )
            return true
        }
        return rects
    }

    /// Returns whether the paragraph that holds a UTF-16 offset of ``text`` runs right to left.
    package func isRightToLeft(at offset: Int) -> Bool {
        guard let line = line(containing: min(max(0, offset), max(0, textLength - 1))) else {
            return false
        }
        return lineParagraphs[line].isRightToLeft
    }

    /// Returns the indices of the lines that overlap a band of heights from the top of the block.
    private func lineIndices(in heights: Range<CGFloat>) -> Range<Int> {
        let first = lines.partitioningIndex { $0.bounds.maxY > heights.lowerBound }
        let end = lines.partitioningIndex { $0.bounds.minY >= heights.upperBound }
        return first..<max(first, end)
    }

    /// Returns the UTF-16 offset of the first character of a line, or ``textLength`` past the
    /// last line.
    package func start(ofLine line: Int) -> Int {
        line < lineParagraphs.count ? lineParagraphs[line].lineStart : textLength
    }

    /// Returns the index of the line at a height, or of the nearest line when no line holds it.
    private func lineIndex(around y: CGFloat) -> Int? {
        guard !lines.isEmpty else {
            return nil
        }
        return min(lines.partitioningIndex { $0.bounds.maxY > y }, lines.count - 1)
    }

    private func findLinks(in string: NSAttributedString) -> [LinkArea] {
        var links: [LinkArea] = []
        let documentStart = contentStorage.documentRange.location
        string.enumerateAttribute(
            .markdownLinkDestination,
            in: NSRange(location: 0, length: string.length)
        ) { value, range, _ in
            guard let destination = value as? String,
                let start = contentStorage.location(documentStart, offsetBy: range.location),
                let end = contentStorage.location(start, offsetBy: range.length),
                let textRange = NSTextRange(location: start, end: end)
            else {
                return
            }
            var frames: [CGRect] = []
            layoutManager.enumerateTextSegments(
                in: textRange,
                type: .standard,
                options: [.rangeNotRequired]
            ) { _, frame, _, _ in
                frames.append(frame)
                return true
            }
            links.append(
                LinkArea(
                    destination: destination,
                    text: string.attributedSubstring(from: range).string,
                    range: range.lowerBound..<range.upperBound,
                    frames: frames
                )
            )
        }
        return links
    }

    /// Draws the block with its top-left corner at the origin of a context.
    ///
    /// The context's y axis points down, as in a UIKit drawing context. Dynamic colors resolve
    /// with `traits`, so the same layout draws in light and dark appearance.
    ///
    /// - Parameters:
    ///   - context: The context to draw into.
    ///   - traits: The traits that dynamic colors resolve with.
    package func draw(in context: CGContext, for traits: UITraitCollection) {
        traits.performAsCurrent {
            layoutManager.enumerateTextLayoutFragments(
                from: layoutManager.documentRange.location,
                options: []
            ) { fragment in
                fragment.draw(at: fragment.layoutFragmentFrame.origin, in: context)
                return true
            }
        }
        drawDecorations(
            in: context,
            for: traits,
            rules: Array(placedRules.indices),
            boxes: taskBoxes.indices,
            between: 0,
            and: height
        )
    }

    /// Draws some of the block's lines, with the parts of quote rules and task boxes beside them.
    ///
    /// Each line draws where ``draw(in:for:)`` draws it, so a tall block can draw only the lines
    /// that are on screen. A line whose paragraph draws nothing inside the context's clip rectangle
    /// is skipped, so a tile that covers one column of a wide code block records only the lines
    /// that reach that column.
    ///
    /// - Parameters:
    ///   - range: The indices in ``lines`` to draw. Indices outside ``lines`` draw nothing.
    ///   - context: The context to draw into, with its y axis pointing down.
    ///   - traits: The traits that dynamic colors resolve with.
    package func draw(lines range: Range<Int>, in context: CGContext, for traits: UITraitCollection)
    {
        let range = range.clamped(to: lineFragments.indices)
        guard let first = range.first, let last = range.last else {
            return
        }
        let clip = context.boundingBoxOfClipPath
        let clipsHorizontally = !clip.isNull && !clip.isInfinite
        traits.performAsCurrent {
            for position in range {
                let (fragment, index) = lineFragments[position]
                let line = fragment.textLineFragments[index]
                let frame = fragment.layoutFragmentFrame
                let bounds = line.typographicBounds
                let origin = CGPoint(x: frame.minX + bounds.minX, y: frame.minY + bounds.minY)
                if clipsHorizontally {
                    let extent = lineDrawingExtents[position]
                    guard extent.minX < clip.maxX, extent.maxX > clip.minX else {
                        continue
                    }
                }
                line.draw(at: origin, in: context)
            }
        }
        let top = Self.pixelAligned(top(ofLines: range), in: context)
        let bottom = Self.pixelAligned(bottom(ofLines: range), in: context)
        var rules: Set<Int> = []
        for line in range where line < rulesByLine.count {
            rules.formUnion(rulesByLine[line])
        }
        drawDecorations(
            in: context,
            for: traits,
            rules: rules.sorted(),
            boxes: taskBoxIndices(lines: first..<last + 1),
            between: top,
            and: bottom
        )
    }

    /// Returns the glyphs of some of the block's lines where ``draw(lines:in:for:)`` draws them.
    ///
    /// Core Text lays out each line again at the line breaks that TextKit chose, with an offset
    /// that puts tab stops where TextKit puts them. A line that runs left to right passes its
    /// distance from the left edge. TextKit measures the tab stops of a paragraph that runs right
    /// to left from where each line starts, plus the paragraph's tail indent, so such a line
    /// passes the tail indent with its sign flipped. The colors are the text's colors, which can
    /// be dynamic, so resolve them with the traits to draw with.
    ///
    /// - Parameter range: The indices in ``lines``. Indices outside ``lines`` have no glyphs.
    /// - Returns: The runs in the order of the lines and of Core Text's runs on each line, with
    ///   origins in the block's coordinates.
    package func glyphRuns(lines range: Range<Int>) -> [GlyphRun] {
        if let preparedLines {
            return range.clamped(to: preparedLines.indices).flatMap { preparedLines[$0].runs }
        }
        var runs: [GlyphRun] = []
        forEachCoreTextLine(lines: range) { line, origin, _ in
            runs += Self.glyphRuns(of: line, at: origin)
        }
        return runs
    }

    /// Returns the glyphs of a Core Text line in the order of its runs.
    ///
    /// - Parameters:
    ///   - line: The line.
    ///   - origin: Where the line starts on its baseline, in the block's coordinates.
    /// - Returns: The runs that have glyphs, with origins in the block's coordinates.
    private static func glyphRuns(of line: CTLine, at origin: CGPoint) -> [GlyphRun] {
        var runs: [GlyphRun] = []
        for (run, attributes) in runsWithGlyphs(of: line) {
            guard let font = attributes[.font] as? UIFont else {
                continue
            }
            let count = CTRunGetGlyphCount(run)
            var glyphs = [CGGlyph](repeating: 0, count: count)
            var positions = [CGPoint](repeating: .zero, count: count)
            CTRunGetGlyphs(run, CFRange(), &glyphs)
            CTRunGetPositions(run, CFRange(), &positions)
            var glyphRun = GlyphRun(
                font: font,
                glyphs: [],
                positions: [],
                lineOrigin: origin,
                color: attributes[.foregroundColor] as? UIColor ?? .black
            )
            glyphRun.glyphs.reserveCapacity(count)
            glyphRun.positions.reserveCapacity(count)
            for (glyph, position) in zip(glyphs, positions) where glyph != 0xFFFF {
                glyphRun.glyphs.append(glyph)
                glyphRun.positions.append(
                    CGPoint(x: origin.x + position.x, y: origin.y - position.y)
                )
            }
            if !glyphRun.glyphs.isEmpty {
                runs.append(glyphRun)
            }
        }
        return runs
    }

    /// Returns the backgrounds, strikethroughs and underlines of the text on some of the block's
    /// lines, the quote rules beside them and their task boxes.
    ///
    /// A background spans its run's advance, and from the ascent of the tallest font on the line
    /// above the baseline to the descent of the deepest one below it, as TextKit draws it. A line
    /// break's font does not count, and the font of a character without a glyph does. The
    /// advance starts at the pen position of the run's first glyph, which can differ from where
    /// the glyph sits when it is a combining mark that the font offsets. Strikethroughs and
    /// underlines sit on whole pixels from the baseline, as TextKit draws them on a display with
    /// `scale` pixels per point. A rule spans the lines of its quote, also outside `range`.
    ///
    /// - Parameters:
    ///   - range: The indices in ``lines``. Indices outside ``lines`` have no rectangles.
    ///   - scale: The pixels per point of the display that the rectangles draw on.
    /// - Returns: For each line in order, its backgrounds, then its strikethroughs, then its
    ///   underlines. Then the rules, then the task boxes, with the check mark of a checked box
    ///   after it. All are in the block's coordinates.
    package func rectangles(lines range: Range<Int>, scale: CGFloat) -> [TextRectangle] {
        var rectangles: [TextRectangle] = []
        if let preparedLines {
            for line in range.clamped(to: preparedLines.indices) {
                rectangles += preparedLines[line].backgrounds
                rectangles += preparedLines[line].decorations?.rectangles(scale: scale) ?? []
            }
        } else {
            let hasStruckOrUnderlinedText = hasStruckText || hasUnderlinedText
            forEachCoreTextLine(lines: range) { line, origin, string in
                rectangles += Self.backgrounds(of: line, at: origin, in: string)
                if hasStruckOrUnderlinedText {
                    rectangles +=
                        TextDecorations(line: line, origin: origin, string: string)?
                        .rectangles(scale: scale) ?? []
                }
            }
        }
        var rules: Set<Int> = []
        for line in range.clamped(to: rulesByLine.indices) {
            rules.formUnion(rulesByLine[line])
        }
        for index in rules.sorted() {
            rectangles.append(placedRules[index])
        }
        for index in taskBoxIndices(lines: range) {
            rectangles += taskBoxRectangles(index)
        }
        return rectangles
    }

    /// Returns the indices in ``taskBoxes`` of the boxes on some of the block's lines.
    private func taskBoxIndices(lines range: Range<Int>) -> Range<Int> {
        let start = taskBoxes.partitioningIndex { $0.line >= range.lowerBound }
        let end = taskBoxes.partitioningIndex { $0.line >= range.upperBound }
        return start..<end
    }

    /// Returns the rectangles that draw a task box, which are its box and, if it is checked, its
    /// check mark.
    private func taskBoxRectangles(_ index: Int) -> [TextRectangle] {
        style.taskBox.rectangles(in: taskBoxes[index].frame, isChecked: taskBoxes[index].isChecked)
    }

    /// Returns the backgrounds of the text on a Core Text line.
    ///
    /// - Parameters:
    ///   - line: The line.
    ///   - origin: Where the line starts on its baseline, in the block's coordinates.
    ///   - string: The attributed string of the line's paragraph, which the line's string range
    ///     indexes.
    /// - Returns: One background for each run with a background color, in the order of the runs.
    private static func backgrounds(
        of line: CTLine,
        at origin: CGPoint,
        in string: NSAttributedString
    ) -> [TextRectangle] {
        var backgrounds: [TextRectangle] = []
        var metrics: (ascent: CGFloat, descent: CGFloat)?
        for (run, attributes) in runsWithGlyphs(of: line) {
            guard let color = attributes[.backgroundColor] as? UIColor else {
                continue
            }
            let first = CFRange(location: 0, length: 1)
            var position = CGPoint.zero
            var offset = CGPoint.zero
            CTRunGetPositions(run, first, &position)
            CTRunGetBaseAdvancesAndOrigins(run, first, nil, &offset)
            let start = position.x - offset.x
            let width = CTRunGetTypographicBounds(run, CFRange(), nil, nil, nil)
            let (ascent, descent) = metrics ?? ascentAndDescent(of: line, in: string)
            metrics = (ascent, descent)
            backgrounds.append(
                TextRectangle(
                    kind: .background,
                    frame: CGRect(
                        x: origin.x + start,
                        y: origin.y - ascent,
                        width: width,
                        height: ascent + descent
                    ),
                    color: color
                )
            )
        }
        return backgrounds
    }

    /// Calls a closure with Core Text's layout of each of some lines, the origin of the line on
    /// the baseline in the block's coordinates and the attributed string of its paragraph, which
    /// the line's string range indexes.
    private func forEachCoreTextLine(
        lines range: Range<Int>,
        _ body: (CTLine, CGPoint, NSAttributedString) -> Void
    ) {
        var typesetters = CoreTextTypesetters()
        for position in range.clamped(to: lineFragments.indices) {
            guard let (coreTextLine, origin) = coreTextLine(at: position, using: &typesetters)
            else {
                continue
            }
            let (fragment, index) = lineFragments[position]
            body(coreTextLine, origin, fragment.textLineFragments[index].attributedString)
        }
    }

    /// Returns the runs of a Core Text line that have glyphs, each with its attributes.
    private static func runsWithGlyphs(
        of line: CTLine
    ) -> [(run: CTRun, attributes: [NSAttributedString.Key: Any])] {
        (CTLineGetGlyphRuns(line) as? [CTRun] ?? []).compactMap { run in
            guard CTRunGetGlyphCount(run) > 0 else {
                return nil
            }
            return (run, CTRunGetAttributes(run) as? [NSAttributedString.Key: Any] ?? [:])
        }
    }

    /// Returns the ascent of the tallest font and the descent of the deepest one on a line, as
    /// TextKit sizes a background.
    ///
    /// TextKit counts the font of every character on the line apart from line breaks. Core Text
    /// can put a character without a glyph into the run of another font, so the fonts come from
    /// the attributed string as well as from the runs.
    private static func ascentAndDescent(
        of line: CTLine,
        in string: NSAttributedString
    ) -> (CGFloat, CGFloat) {
        let text = string.string as NSString
        let holdsOnlyLineBreaks = { (range: NSRange) in
            (range.location..<range.location + range.length).allSatisfy {
                Self.lineTerminators.contains(text.character(at: $0))
            }
        }
        var ascent: CGFloat = 0
        var descent: CGFloat = 0
        for run in CTLineGetGlyphRuns(line) as? [CTRun] ?? [] {
            let range = CTRunGetStringRange(run)
            guard !holdsOnlyLineBreaks(NSRange(location: range.location, length: range.length))
            else {
                continue
            }
            var runAscent: CGFloat = 0
            var runDescent: CGFloat = 0
            CTRunGetTypographicBounds(run, CFRange(), &runAscent, &runDescent, nil)
            ascent = max(ascent, runAscent)
            descent = max(descent, runDescent)
        }
        let lineRange = CTLineGetStringRange(line)
        string.enumerateAttribute(
            .font,
            in: NSRange(location: lineRange.location, length: lineRange.length)
        ) { value, range, _ in
            guard let font = value as? UIFont, !holdsOnlyLineBreaks(range) else {
                return
            }
            ascent = max(ascent, CTFontGetAscent(font as CTFont))
            descent = max(descent, CTFontGetDescent(font as CTFont))
        }
        return (ascent, descent)
    }

    /// The UTF-16 code units whose font TextKit leaves out of a line's height.
    ///
    /// A vertical tab stays on its line in TextKit, and its font counts.
    private static let lineTerminators: Set<unichar> = [0x0A, 0x0C, 0x0D, 0x85, 0x2028, 0x2029]

    /// The typesetter of each paragraph's attributed string, so that the lines of a paragraph
    /// share one.
    private typealias CoreTextTypesetters = [ObjectIdentifier: (NSAttributedString, CTTypesetter)]

    /// Returns a typesetter that shapes a paragraph of any length as TextKit does.
    ///
    /// Without the option for unbounded layout, a typesetter of a string longer than 10,240
    /// UTF-16 code units lays out its lines without kerning, so a run of `"To "` drew wider than
    /// TextKit's line (macOS 27.0 and the iOS 27.2 simulator, 2026-12-19).
    private static func typesetter(for string: NSAttributedString) -> CTTypesetter {
        let options = [kCTTypesetterOptionAllowUnboundedLayout: kCFBooleanTrue] as CFDictionary
        return CTTypesetterCreateWithAttributedStringAndOptions(string, options)
            ?? CTTypesetterCreateWithAttributedString(string)
    }

    /// Returns Core Text's layout of one of the block's lines at the line break that TextKit
    /// chose, with the origin of the line on the baseline in the block's coordinates.
    ///
    /// - Parameters:
    ///   - position: The index in ``lines``.
    ///   - typesetters: The typesetters made so far, which this method adds to.
    /// - Returns: The line and its origin, or `nil` for a line without characters.
    private func coreTextLine(
        at position: Int,
        using typesetters: inout CoreTextTypesetters
    ) -> (CTLine, CGPoint)? {
        let (fragment, index) = lineFragments[position]
        let line = fragment.textLineFragments[index]
        let characters = line.characterRange
        guard characters.length > 0 else {
            return nil
        }
        let string = line.attributedString
        let typesetter: CTTypesetter
        if let known = typesetters[ObjectIdentifier(string)], known.0 === string {
            typesetter = known.1
        } else {
            typesetter = Self.typesetter(for: string)
            typesetters[ObjectIdentifier(string)] = (string, typesetter)
        }
        let frame = fragment.layoutFragmentFrame
        let lineBox = line.typographicBounds.offsetBy(dx: frame.minX, dy: frame.minY)
        let origin = CGPoint(
            x: lineBox.minX + line.glyphOrigin.x,
            y: lineBox.minY + line.glyphOrigin.y
        )
        let isRightToLeft =
            position < lineParagraphs.count && lineParagraphs[position].isRightToLeft
        let tailIndent =
            (string.attribute(.paragraphStyle, at: characters.location, effectiveRange: nil)
            as? NSParagraphStyle)?.tailIndent ?? 0
        let coreTextLine = CTTypesetterCreateLineWithOffset(
            typesetter,
            CFRange(location: characters.location, length: characters.length),
            Double(isRightToLeft ? -tailIndent : origin.x)
        )
        return (coreTextLine, origin)
    }

    /// Whether some of the text has a strikethrough.
    private lazy var hasStruckText = hasText(with: .strikethroughStyle)

    /// Whether some of the text has an underline.
    private lazy var hasUnderlinedText = hasText(with: .underlineStyle)

    /// Returns whether some of the text has a line style other than none for a key.
    private func hasText(with key: NSAttributedString.Key) -> Bool {
        guard let string = contentStorage.attributedString else {
            return false
        }
        var found = false
        string.enumerateAttribute(key, in: NSRange(location: 0, length: string.length)) {
            value,
            _,
            stop in
            if (value as? Int ?? 0) != 0 {
                found = true
                stop.pointee = true
            }
        }
        return found
    }

    /// Returns whether the text has a directional formatting character, or a background together
    /// with a default-ignorable character.
    private func hasTextThatRunsMiss() -> Bool {
        guard let string = contentStorage.attributedString else {
            return true
        }
        var hasDefaultIgnorableCharacter = false
        for scalar in string.string.unicodeScalars {
            switch scalar.value {
            case 0x202A...0x202E, 0x2066...0x2069:
                return true
            default:
                if scalar.properties.isDefaultIgnorableCodePoint {
                    hasDefaultIgnorableCharacter = true
                }
            }
        }
        guard hasDefaultIgnorableCharacter else {
            return false
        }
        var found = false
        string.enumerateAttribute(
            .backgroundColor,
            in: NSRange(location: 0, length: string.length)
        ) { value, _, stop in
            if value != nil {
                found = true
                stop.pointee = true
            }
        }
        return found
    }

    /// Returns whether Core Text lays out one of the block's lines differently from TextKit in a
    /// way that the runs would show.
    ///
    /// TextKit can end a line with a glyph that the text does not hold, such as a hyphen. Only a
    /// line that ends without white space before the end of its paragraph can get one, and
    /// Core Text then gives the line another width than TextKit does.
    ///
    /// Core Text can also order the characters of a line with right-to-left text differently
    /// from TextKit, as it did for a link after digits and a right-to-left mark (iOS 27.2
    /// simulator, 2026-12-16). Without right-to-left characters, a paragraph keeps its characters
    /// in order, so only a block that has them compares the order of each line.
    ///
    /// Core Text can also draw an outline glyph from a font with color glyphs, and only a
    /// character that can draw as emoji takes such a font, so only a block that has one looks at
    /// the fonts of each line.
    ///
    /// Core Text can also pick a font without a positive x-height for struck text, so a block
    /// with struck text looks at the x-heights of the fonts that it strikes through.
    private func hasLinesThatCoreTextLaysOutDifferently() -> Bool {
        let hasRightToLeftText = hasRightToLeftText
        let hasEmojiCharacters = hasEmojiCharacters
        let hasStruckText = hasStruckText
        var typesetters = CoreTextTypesetters()
        for position in lineFragments.indices
        where hasRightToLeftText || hasEmojiCharacters || hasStruckText
            || mayEndWithInsertedGlyph(lineAt: position)
        {
            guard let (coreTextLine, origin) = coreTextLine(at: position, using: &typesetters)
            else {
                continue
            }
            if coreTextLaysOut(
                coreTextLine,
                unlikeLineAt: position,
                hasRightToLeftText: hasRightToLeftText
            ) || Self.drawsOutlineFromColorFont(coreTextLine) {
                return true
            }
            if hasStruckText {
                let (fragment, index) = lineFragments[position]
                let string = fragment.textLineFragments[index].attributedString
                if TextDecorations(line: coreTextLine, origin: origin, string: string)?
                    .strikesThroughFontWithoutXHeight == true
                {
                    return true
                }
            }
        }
        return false
    }

    /// Whether the text holds a letter of a right-to-left script or a character that makes text
    /// run right to left.
    private lazy var hasRightToLeftText =
        contentStorage.attributedString.map { Self.hasRightToLeftCharacters($0.string) } ?? true

    /// Whether the text holds a character outside ASCII that Unicode marks as emoji, the emoji
    /// presentation selector U+FE0F, the keycap mark U+20E3 or a tag character.
    ///
    /// Core Text can pick a font with color glyphs for each of them, also for a character that is
    /// text by default, such as U+2640 before a zero-width joiner. The digits, `#` and `*` that
    /// Unicode also marks as emoji take such a font only before U+FE0F or U+20E3.
    private var hasEmojiCharacters: Bool {
        guard let string = contentStorage.attributedString?.string else {
            return true
        }
        return string.unicodeScalars.contains { scalar in
            switch scalar.value {
            case 0xFE0F, 0x20E3, 0xE0020...0xE007F:
                true
            default:
                scalar.value > 0x7F && scalar.properties.isEmoji
            }
        }
    }

    /// Returns whether a Core Text line draws an outline glyph from a font with color glyphs.
    private static func drawsOutlineFromColorFont(_ line: CTLine) -> Bool {
        runsWithGlyphs(of: line).contains { run, attributes in
            guard let font = (attributes[.font] as? UIFont).map({ $0 as CTFont }),
                CTFontGetSymbolicTraits(font).contains(.traitColorGlyphs)
            else {
                return false
            }
            var glyphs = [CGGlyph](repeating: 0, count: CTRunGetGlyphCount(run))
            CTRunGetGlyphs(run, CFRange(), &glyphs)
            return glyphs.contains { glyph in
                glyph != 0xFFFF
                    && CTFontCreatePathForGlyph(font, glyph, nil).map { !$0.isEmpty } ?? false
            }
        }
    }

    /// Returns whether TextKit can end a line with a glyph that the text does not hold.
    ///
    /// - Parameter position: The index in ``lines``.
    /// - Returns: `true` if the line has characters, ends without white space and is not the
    ///   last line of its paragraph.
    private func mayEndWithInsertedGlyph(lineAt position: Int) -> Bool {
        let (fragment, index) = lineFragments[position]
        let line = fragment.textLineFragments[index]
        let characters = line.characterRange
        guard characters.length > 0, index < fragment.textLineFragments.count - 1 else {
            return false
        }
        let text = line.attributedString.string as NSString
        let last = Unicode.Scalar(text.character(at: characters.upperBound - 1))
        return !(last.map(CharacterSet.whitespacesAndNewlines.contains) ?? false)
    }

    /// Returns whether Core Text's layout of one of the block's lines differs from TextKit's in
    /// a way that the runs would show.
    ///
    /// - Parameters:
    ///   - coreTextLine: Core Text's layout of the line.
    ///   - position: The index in ``lines``.
    ///   - hasRightToLeftText: Whether the block's text has right-to-left characters.
    /// - Returns: `true` if the line may end with an inserted glyph and Core Text gives it another
    ///   width, or if the text has right-to-left characters and Core Text orders the line's
    ///   characters differently.
    private func coreTextLaysOut(
        _ coreTextLine: CTLine,
        unlikeLineAt position: Int,
        hasRightToLeftText: Bool
    ) -> Bool {
        let (fragment, index) = lineFragments[position]
        let line = fragment.textLineFragments[index]
        let width = CTLineGetTypographicBounds(coreTextLine, nil, nil, nil)
        let widthDifference = abs(width - line.typographicBounds.width)
        if mayEndWithInsertedGlyph(lineAt: position), widthDifference > 0.01 {
            return true
        }
        return hasRightToLeftText && Self.ordersCharacters(of: coreTextLine, unlike: line)
    }

    /// Returns whether a Core Text line puts the first or last character of one of its runs
    /// elsewhere than TextKit's line of the same characters.
    ///
    /// TextKit gives a character's location from the start of its line fragment, which lies the
    /// glyph origin before where Core Text's offsets start. A location matches if it is within
    /// half a point of either of Core Text's two caret offsets for the character.
    private static func ordersCharacters(
        of coreTextLine: CTLine,
        unlike line: NSTextLineFragment
    ) -> Bool {
        for run in CTLineGetGlyphRuns(coreTextLine) as? [CTRun] ?? [] {
            let range = CTRunGetStringRange(run)
            for character in [range.location, range.location + range.length - 1] {
                var secondary: CGFloat = 0
                let primary = CTLineGetOffsetForStringIndex(coreTextLine, character, &secondary)
                let location = line.locationForCharacter(at: character).x - line.glyphOrigin.x
                if abs(location - primary) > 0.5, abs(location - secondary) > 0.5 {
                    return true
                }
            }
        }
        return false
    }

    /// Returns whether a string holds a letter of a right-to-left script, a right-to-left mark or
    /// the start of a right-to-left embedding, override or isolate.
    private static func hasRightToLeftCharacters(_ string: String) -> Bool {
        string.unicodeScalars.contains { scalar in
            switch scalar.value {
            case 0x0590...0x08FF, 0x200F, 0x202B, 0x202E, 0x2067, 0xFB1D...0xFDFF, 0xFE70...0xFEFF,
                0x10800...0x10FFF,
                0x1E800...0x1EFFF:
                true
            default:
                false
            }
        }
    }

    /// Returns a y coordinate moved to the nearest pixel boundary of a context, so that the
    /// decorations of consecutive line ranges meet without overlapping pixels.
    private static func pixelAligned(_ y: CGFloat, in context: CGContext) -> CGFloat {
        let device = context.convertToDeviceSpace(CGPoint(x: 0, y: y))
        return context.convertToUserSpace(CGPoint(x: device.x, y: device.y.rounded())).y
    }

    private func drawDecorations(
        in context: CGContext,
        for traits: UITraitCollection,
        rules: [Int],
        boxes: Range<Int>,
        between top: CGFloat,
        and bottom: CGFloat
    ) {
        for index in rules {
            let rule = placedRules[index].frame
            let visible = rule.intersection(
                CGRect(x: rule.minX, y: top, width: rule.width, height: bottom - top)
            )
            if !visible.isEmpty {
                context.setFillColor(
                    placedRules[index].color.resolvedColor(with: traits).cgColor
                )
                context.fill(visible)
            }
        }
        for index in boxes {
            for rectangle in taskBoxRectangles(index) {
                rectangle.kind.drawTaskBox(
                    in: rectangle.frame,
                    color: rectangle.color.resolvedColor(with: traits).cgColor,
                    context: context
                )
            }
        }
    }

    /// Gives each indented paragraph that runs right to left an explicit direction, with its
    /// indents and tab stops on the right.
    ///
    /// TextKit picks the direction of a paragraph with natural direction from its first strong
    /// character, before any layout. Only a block with a character of a right-to-left script can
    /// hold a paragraph that runs right to left, so other blocks skip the pass. A paragraph without
    /// indents lays out the same with either direction and keeps its natural one.
    ///
    /// - Parameters:
    ///   - string: The text that the content storage holds, which the pass changes.
    ///   - text: The built text whose styles `string` holds.
    /// - Returns: Whether any paragraph changed, so that the content storage needs `string` again.
    private func setRightToLeftParagraphs(
        in string: NSMutableAttributedString,
        text: BlockText
    ) -> Bool {
        let characters = self.text as NSString
        guard characters.rangeOfCharacter(from: Self.rightToLeftCharacters).location != NSNotFound
        else {
            return false
        }
        var hasChanged = false
        var start = 0
        contentStorage.enumerateTextElements(from: contentStorage.documentRange.location) {
            element in
            guard let paragraph = element as? NSTextParagraph,
                let location = paragraph.elementRange?.location
            else {
                return true
            }
            let length = paragraph.attributedString.length
            defer { start += length }
            guard length > 0,
                let style = string.attribute(.paragraphStyle, at: start, effectiveRange: nil)
                    as? NSParagraphStyle,
                style.baseWritingDirection == .natural,
                style.firstLineHeadIndent != 0 || style.headIndent != 0 || style.tailIndent != 0,
                layoutManager.baseWritingDirection(at: location) == .rightToLeft
            else {
                return true
            }
            string.addAttribute(
                .paragraphStyle,
                value: text.rightToLeftStyle(of: style),
                range: NSRange(location: start, length: length)
            )
            hasChanged = true
            return true
        }
        return hasChanged
    }

    /// The letters of right-to-left scripts, with the right-to-left mark.
    ///
    /// The set holds the blocks of these scripts in the Basic Multilingual Plane and beyond it.
    /// It also holds their digits and marks, which only cost a needless check of a paragraph.
    static let rightToLeftCharacters = CharacterSet(charactersIn: "\u{0590}"..."\u{08FF}")
        .union(CharacterSet(charactersIn: "\u{200F}"))
        .union(CharacterSet(charactersIn: "\u{FB1D}"..."\u{FDFF}"))
        .union(CharacterSet(charactersIn: "\u{FE70}"..."\u{FEFC}"))
        .union(CharacterSet(charactersIn: "\u{10800}"..."\u{10FFF}"))
        .union(CharacterSet(charactersIn: "\u{1E800}"..."\u{1EFFF}"))

    /// Reads the lines and the height from TextKit.
    ///
    /// TextKit leaves line spacing out of a line's bounds. It puts a paragraph's line spacing above
    /// each of its lines except the first line of the layout, and its paragraph spacing below its
    /// last line. Each line's box here reaches down by its paragraph's line spacing, and a
    /// paragraph's last line also by the paragraph spacing, up to the next line. The block's last
    /// line therefore keeps the space that its line height asks for.
    ///
    /// - Parameter inkChecked: The UTF-16 ranges of the paragraphs with a combining mark or a
    ///   character in another font, whose ink can reach into the spacing below their lines.
    private func measure(inkChecked: [NSRange]) {
        var typographic: [(bounds: CGRect, baseline: CGFloat, spacing: CGFloat)] = []
        var lineFragments: [(fragment: NSTextLayoutFragment, index: Int)] = []
        var lineDrawingExtents: [(minX: CGFloat, maxX: CGFloat)] = []
        var surface = CGRect(x: 0, y: 0, width: width, height: 0)
        var widestLine: CGFloat = 0
        var tabbedParagraphs: [NSTextRange] = []
        var lineParagraphs: [LineParagraph] = []
        var paragraphStart = 0
        var lastParagraphSpacing: CGFloat = 0
        var spacingHoldsInk: [Bool] = []
        var nextChecked = 0
        layoutManager.enumerateTextLayoutFragments(
            from: layoutManager.documentRange.location,
            options: [.ensuresLayout]
        ) { fragment in
            let paragraphLength =
                (fragment.textElement as? NSTextParagraph)?.attributedString.length ?? 0
            let isChecked = Self.advance(
                &nextChecked,
                in: inkChecked,
                toOverlap: NSRange(location: paragraphStart, length: max(1, paragraphLength))
            )
            let frame = fragment.layoutFragmentFrame
            let fragmentSurface = fragment.renderingSurfaceBounds.offsetBy(
                dx: frame.minX,
                dy: frame.minY
            )
            surface = surface.union(fragmentSurface)
            let paragraphStyle = Self.paragraphStyle(of: fragment)
            let lineSpacing = paragraphStyle?.lineSpacing ?? 0
            let paragraphSpacing = paragraphStyle?.paragraphSpacing ?? 0
            let location = fragment.rangeInElement.location
            let isRightToLeft = layoutManager.baseWritingDirection(at: location) == .rightToLeft
            let tabbedText = wrapsLines ? nil : tabbedTextRange(of: fragment)
            if let tabbedText {
                tabbedParagraphs.append(tabbedText)
            }
            let lastIndex = fragment.textLineFragments.count - 1
            for (index, line) in fragment.textLineFragments.enumerated() {
                lineFragments.append((fragment, index))
                lineDrawingExtents.append((fragmentSurface.minX, fragmentSurface.maxX))
                lineParagraphs.append(
                    LineParagraph(
                        start: paragraphStart,
                        lineStart: paragraphStart + line.characterRange.location,
                        location: location,
                        isRightToLeft: isRightToLeft
                    )
                )
                let bounds = line.typographicBounds.offsetBy(dx: frame.minX, dy: frame.minY)
                if tabbedText == nil {
                    widestLine = max(widestLine, bounds.maxX)
                }
                let spacing = index == lastIndex ? lineSpacing + paragraphSpacing : lineSpacing
                typographic.append((bounds, bounds.minY + line.glyphOrigin.y, spacing))
                spacingHoldsInk.append(isChecked)
            }
            if typographic.count == fragment.textLineFragments.count {
                firstParagraphLineSpacing = lineSpacing
            }
            lastParagraphSpacing = paragraphSpacing
            paragraphStart += paragraphLength
            return true
        }
        for range in tabbedParagraphs {
            layoutManager.enumerateTextSegments(
                in: range,
                type: .standard,
                options: [.rangeNotRequired]
            ) { _, segment, _, _ in
                widestLine = max(widestLine, segment.maxX)
                return true
            }
        }
        lines = typographic.indices.map { index in
            var bounds = typographic[index].bounds
            var bottom = bounds.maxY + typographic[index].spacing
            if index + 1 < typographic.count {
                bottom = min(bottom, typographic[index + 1].bounds.minY)
            }
            bounds.size.height = max(bounds.height, bottom - bounds.minY)
            return LaidOutLine(bounds: bounds, baseline: typographic[index].baseline)
        }
        self.lineFragments = lineFragments
        self.lineDrawingExtents = lineDrawingExtents
        self.lineParagraphs = lineParagraphs
        height = (lines.last?.bounds.maxY ?? 0).rounded(.up)
        advance = (typographic.last?.bounds.maxY ?? 0) + lastParagraphSpacing
        let bottoms = lines.indices.map {
            spacingHoldsInk[$0] ? lines[$0].bounds.maxY : typographic[$0].bounds.maxY
        }
        if let first = lines.first, let bottom = bottoms.max() {
            verticalInkExtent = first.bounds.minY...max(first.bounds.minY, bottom)
        }
        contentWidth = width
        if !wrapsLines, widestLine + trailingPadding > width {
            contentWidth = (widestLine + trailingPadding).rounded(.up)
        }
        drawingBounds = CGRect(
            x: min(0, surface.minX),
            y: 0,
            width: max(contentWidth, surface.maxX) - min(0, surface.minX),
            height: height
        )
    }

    /// Returns the range of a paragraph's text without its line break if the paragraph holds a
    /// tab, or `nil` for a paragraph without one.
    ///
    /// The typographic bounds of a line with a tab can end before the tab's stop, before a
    /// right-to-left run after it, or past the text by the line's indent. The selection segments
    /// of the text end where the text ends.
    private func tabbedTextRange(of fragment: NSTextLayoutFragment) -> NSTextRange? {
        guard let paragraph = fragment.textElement as? NSTextParagraph else {
            return nil
        }
        let text = paragraph.attributedString.string as NSString
        guard text.range(of: "\t").location != NSNotFound else {
            return nil
        }
        var end = text.length
        while end > 0,
            CharacterSet.newlines.contains(Unicode.Scalar(text.character(at: end - 1)) ?? " ")
        {
            end -= 1
        }
        let start = fragment.rangeInElement.location
        guard let finish = contentStorage.location(start, offsetBy: end) else {
            return nil
        }
        return NSTextRange(location: start, end: finish)
    }

    private static func paragraphStyle(of fragment: NSTextLayoutFragment) -> NSParagraphStyle? {
        guard let paragraph = fragment.textElement as? NSTextParagraph,
            paragraph.attributedString.length > 0
        else {
            return nil
        }
        return paragraph.attributedString.attribute(.paragraphStyle, at: 0, effectiveRange: nil)
            as? NSParagraphStyle
    }

    /// Returns the UTF-16 ranges of the paragraphs that hold a combining mark or a character
    /// drawn in a font that the style did not ask for.
    private static func paragraphsToCheckForInk(
        in string: NSAttributedString,
        styleFonts: Set<String>
    ) -> [NSRange] {
        var fallbackRuns: [NSRange] = []
        string.enumerateAttribute(
            .font,
            in: NSRange(location: 0, length: string.length)
        ) { font, range, _ in
            if let font = font as? UIFont, !styleFonts.contains(font.fontName) {
                fallbackRuns.append(range)
            }
        }
        var paragraphs: [NSRange] = []
        var nextRun = 0
        let text = string.string as NSString
        text.enumerateSubstrings(
            in: NSRange(location: 0, length: text.length),
            options: [.byParagraphs, .substringNotRequired]
        ) { _, range, _, _ in
            let hasFallback = Self.advance(&nextRun, in: fallbackRuns, toOverlap: range)
            if hasFallback || hasMarks(text.substring(with: range)) {
                paragraphs.append(range)
            }
        }
        return paragraphs
    }

    /// How far in points antialiasing can paint beyond a glyph's outline, which is one pixel at
    /// a scale of 2.
    private static let antialiasing: CGFloat = 0.5

    /// Moves an index past the ranges that end before `range` starts and returns whether the
    /// range at the index then overlaps `range`.
    ///
    /// The ranges are sorted and do not overlap, and the calls come in order of `range`, so a
    /// whole pass costs time in proportion to the number of ranges.
    private static func advance(
        _ index: inout Int,
        in ranges: [NSRange],
        toOverlap range: NSRange
    ) -> Bool {
        while index < ranges.count, NSMaxRange(ranges[index]) <= range.location {
            index += 1
        }
        return index < ranges.count && NSIntersectionRange(ranges[index], range).length > 0
    }

    private static func hasMarks(_ text: String) -> Bool {
        text.unicodeScalars.contains { scalar in
            switch scalar.properties.generalCategory {
            case .nonspacingMark, .enclosingMark:
                true
            default:
                false
            }
        }
    }

    /// Gives each checked paragraph whose ink reaches past its lines enough space above and below
    /// its glyphs to hold the ink.
    ///
    /// Ink below a paragraph's last line gets paragraph spacing rather than line spacing, because
    /// TextKit puts a paragraph's line spacing above its lines, never below its last one.
    ///
    /// The ink comes from Core Text, which TextKit shapes lines with. The measuring tests compare
    /// the result with what TextKit draws.
    ///
    /// - Parameters:
    ///   - string: The block's text, whose paragraph styles change.
    ///   - paragraphs: The UTF-16 ranges of the paragraphs to check.
    /// - Returns: Whether any paragraph changed, in which case the text needs a new layout.
    private func raiseLinesToHoldInk(
        of string: NSMutableAttributedString,
        in paragraphs: [NSRange]
    ) -> Bool {
        guard
            let measuring = CGContext(
                data: nil,
                width: 1,
                height: 1,
                bitsPerComponent: 8,
                bytesPerRow: 4,
                space: CGColorSpaceCreateDeviceRGB(),
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
            )
        else {
            return false
        }
        var changes:
            [(range: NSRange, minimum: CGFloat, belowLine: CGFloat, belowParagraph: CGFloat)] = []
        var nextParagraph = 0
        let documentStart = layoutManager.documentRange.location
        layoutManager.enumerateTextLayoutFragments(from: documentStart, options: [.ensuresLayout]) {
            fragment in
            guard let elementRange = fragment.textElement?.elementRange else {
                return true
            }
            let range = NSRange(
                location: contentStorage.offset(from: documentStart, to: elementRange.location),
                length: contentStorage.offset(
                    from: elementRange.location,
                    to: elementRange.endLocation
                )
            )
            guard Self.advance(&nextParagraph, in: paragraphs, toOverlap: range) else {
                return true
            }
            let paragraphStyle = Self.paragraphStyle(of: fragment)
            let lineSpacing = paragraphStyle?.lineSpacing ?? 0
            let paragraphSpacing = paragraphStyle?.paragraphSpacing ?? 0
            let isLastParagraph =
                elementRange.endLocation.compare(layoutManager.documentRange.endLocation)
                != .orderedAscending
            let lastIndex = fragment.textLineFragments.count - 1
            var minimum: CGFloat = 0
            var belowLine: CGFloat = 0
            var belowParagraph: CGFloat = 0
            for (index, line) in fragment.textLineFragments.enumerated() {
                let text = line.attributedString.attributedSubstring(from: line.characterRange)
                let ctLine = CTLineCreateWithAttributedString(text as CFAttributedString)
                let outline = CTLineGetImageBounds(ctLine, measuring)
                guard !outline.isNull else {
                    continue
                }
                let ink = outline.insetBy(dx: 0, dy: -Self.antialiasing)
                var ascent: CGFloat = 0
                var descent: CGFloat = 0
                var leading: CGFloat = 0
                CTLineGetTypographicBounds(ctLine, &ascent, &descent, &leading)
                let origin = line.glyphOrigin.y
                if ink.maxY > origin {
                    minimum = max(minimum, ink.maxY + descent)
                }
                let belowBaseline = line.typographicBounds.height - origin
                if index < lastIndex {
                    belowLine = max(belowLine, -ink.minY - belowBaseline - lineSpacing)
                } else {
                    let space = paragraphSpacing + (isLastParagraph ? lineSpacing : 0)
                    belowParagraph = max(belowParagraph, -ink.minY - belowBaseline - space)
                }
            }
            if minimum > 0 || belowLine > 0 || belowParagraph > 0 {
                changes.append((range, minimum, max(0, belowLine), max(0, belowParagraph)))
            }
            return true
        }
        var hasChanged = false
        for change in changes {
            guard
                let current = string.attribute(
                    .paragraphStyle,
                    at: change.range.location,
                    effectiveRange: nil
                ) as? NSParagraphStyle,
                let paragraph = current.mutableCopy() as? NSMutableParagraphStyle
            else {
                continue
            }
            paragraph.minimumLineHeight = max(
                paragraph.minimumLineHeight,
                change.minimum.rounded(.up)
            )
            if change.belowLine > 0 {
                paragraph.lineSpacing = (paragraph.lineSpacing + change.belowLine).rounded(.up)
            }
            if change.belowParagraph > 0 {
                paragraph.paragraphSpacing = (paragraph.paragraphSpacing + change.belowParagraph)
                    .rounded(.up)
            }
            guard paragraph != current else {
                continue
            }
            hasChanged = true
            string.addAttribute(.paragraphStyle, value: paragraph, range: change.range)
        }
        return hasChanged
    }

    /// Places quote rules, the rules of thematic breaks and task boxes, finding the lines of each
    /// one with a binary search.
    ///
    /// Each paragraph keeps its indents on the side where its lines start, so a quote whose
    /// paragraphs run in both directions draws its rule in parts, one beside each run of lines
    /// that share a direction.
    private func placeDecorations(_ text: BlockText) {
        placedRules = []
        rulesByLine = []
        for quote in text.quotes {
            guard quote.range.length > 0,
                let first = line(containing: quote.range.location),
                let last = line(containing: NSMaxRange(quote.range) - 1)
            else {
                continue
            }
            if rulesByLine.isEmpty {
                rulesByLine = Array(repeating: [], count: lines.count)
            }
            var start = first
            for end in first...last {
                let isRightToLeft = lineParagraphs[start].isRightToLeft
                guard end == last || lineParagraphs[end + 1].isRightToLeft != isRightToLeft else {
                    continue
                }
                let top = lines[start].bounds.minY
                let rule = CGRect(
                    x: isRightToLeft ? width - quote.inset - style.quoteRuleWidth : quote.inset,
                    y: top,
                    width: style.quoteRuleWidth,
                    height: lines[end].bounds.maxY - top
                )
                for index in start...end {
                    rulesByLine[index].append(placedRules.count)
                }
                placedRules.append(
                    TextRectangle(kind: .rule, frame: rule, color: style.quoteRuleColor)
                )
                start = end + 1
            }
        }
        for thematicBreak in text.thematicBreaks {
            guard let index = line(containing: thematicBreak.location),
                let segment = segmentFrame(of: thematicBreak.location, onLine: index)
            else {
                continue
            }
            if rulesByLine.isEmpty {
                rulesByLine = Array(repeating: [], count: lines.count)
            }
            rulesByLine[index].append(placedRules.count)
            placedRules.append(
                style.rule(
                    of: thematicBreak,
                    after: segment.minX...segment.maxX,
                    baseline: lines[index].baseline,
                    width: width,
                    isRightToLeft: lineParagraphs[index].isRightToLeft
                )
            )
        }
        taskBoxes = text.taskBoxes.compactMap { task in
            guard let index = line(containing: task.location),
                let segment = segmentFrame(of: task.location, onLine: index)
            else {
                return nil
            }
            let font =
                contentStorage.attributedString?.attribute(
                    .font,
                    at: task.location,
                    effectiveRange: nil
                ) as? UIFont
            let frame = style.taskBox.frame(
                onTab: segment.minX...segment.maxX,
                baseline: lines[index].baseline,
                font: font,
                isRightToLeft: lineParagraphs[index].isRightToLeft
            )
            return (frame, task.isChecked, index)
        }
    }

    /// Returns the index of the line that holds a UTF-16 offset of the block's text.
    private func line(containing offset: Int) -> Int? {
        guard offset >= 0, !lineParagraphs.isEmpty else {
            return nil
        }
        let next = lineParagraphs.partitioningIndex { $0.lineStart > offset }
        return next > 0 ? next - 1 : nil
    }

    /// Returns the frame of one character on a line, in the block's coordinates.
    private func segmentFrame(of offset: Int, onLine line: Int) -> CGRect? {
        let paragraph = lineParagraphs[line]
        guard
            let start = contentStorage.location(
                paragraph.location,
                offsetBy: offset - paragraph.start
            ),
            let end = contentStorage.location(start, offsetBy: 1),
            let range = NSTextRange(location: start, end: end)
        else {
            return nil
        }
        var frame: CGRect?
        layoutManager.enumerateTextSegments(
            in: range,
            type: .standard,
            options: []
        ) { _, segment, _, _ in
            frame = frame.map { $0.union(segment) } ?? segment
            return true
        }
        return frame
    }
}

extension RandomAccessCollection where Index == Int {
    /// Returns the index of the first element for which a predicate holds, in a collection where
    /// the predicate is false for a prefix and true for the rest.
    func partitioningIndex(where belongsInSecondPartition: (Element) -> Bool) -> Int {
        var low = startIndex
        var high = endIndex
        while low < high {
            let middle = index(low, offsetBy: distance(from: low, to: high) / 2)
            if belongsInSecondPartition(self[middle]) {
                high = middle
            } else {
                low = index(after: middle)
            }
        }
        return low
    }
}

extension Array {
    /// Returns the element at an index, or `nil` if the index is outside the array.
    subscript(safe index: Int) -> Element? {
        indices.contains(index) ? self[index] : nil
    }
}
