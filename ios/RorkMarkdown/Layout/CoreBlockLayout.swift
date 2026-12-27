import CRorkMarkdown
import CoreText
package import UIKit

/// One block or one table row laid out by the core at a fixed width, ready to draw, to select in
/// and to hit-test.
///
/// The core builds the text of the block, lays out its paragraphs and stacks them. A line keeps the
/// space that its paragraph's line spacing adds below it, and a paragraph's spacing before it lies
/// above its first line. The core picks the fonts of characters that the style's fonts cannot show.
///
/// The core keeps the ink of each line clear of the ink of the lines above it. A line whose ink
/// would reach into theirs grows by whole points above its glyphs. Only what box-drawing characters
/// and the like draw past their line to join the lines around them may overlap. Ink can still reach
/// past a line's box where it touches no other ink, and the layout draws it there.
///
/// The core places the glyphs, the backgrounds of text such as a code span's, the strikethroughs,
/// the underlines and the links. The layout adds the rules of quotes and thematic breaks, the task
/// boxes, the bullets and the images, and draws all of it. It draws each glyph in the color of its
/// first character. Carets, selections and hit tests come from the core's geometry of each
/// paragraph, and each is as tall as its line.
///
/// A font can join letters of different styles in one ligature. Where Core Text draws the letters
/// apart, as in `f[i](https://example.com)`, the core shapes them apart too. Both keep a ligature
/// that a script requires, such as that of an Arabic lam and alef, and draw it in the color of its
/// first letter (iOS 26.5 and 27.2 simulators, 2026-12-22). In a font with a `morx` table, the core
/// also keeps a ligature that Core Text splits if its letters would no longer join, as in
/// `ل[له](https://example.com)` in Geeza Pro (iOS 27.2 simulator, 2026-12-25).
///
/// A vertical tab, and each tab after the 256th of a paragraph, lays out as a space. ``text`` keeps
/// the original characters.
///
/// You can build a layout on any thread, but only one thread may use it at a time. Layouts that
/// share a font state can be built at the same time.
package final class CoreBlockLayout: LayoutFragment {
    /// The width in points of the area that the block fills.
    ///
    /// Lines wrap at this width when ``wrapsLines`` is true.
    package let width: CGFloat

    /// Whether lines wrap at ``width``.
    ///
    /// The lines of a code block at the root of the document do not wrap. A line wraps only past
    /// ``maximumUnwrappedWidth``.
    package let wrapsLines: Bool

    /// The height in points, which holds every line.
    ///
    /// It is the lowest bottom of a line rounded up to a whole point.
    package private(set) var height: CGFloat = 0

    /// The lines from top to bottom.
    package var lines: LineFragments { LineFragments(fragment.lines) }

    /// The heights of the highest and the lowest ink of the lines' glyphs, the rectangles that the
    /// lines paint and the rules, or of the lines' boxes when no line has ink, or `nil`
    /// without lines.
    ///
    /// The core lets the ink reach past the boxes of the lines, so it can lie above the top of the
    /// layout and below its ``height``.
    package private(set) var verticalInkExtent: ClosedRange<CGFloat>?

    package var clearInkExtent: ClosedRange<CGFloat>? {
        rootKind == .code || rootKind == .html ? glyphInkThatStaysClear : verticalInkExtent
    }

    /// The heights of the highest and the lowest ink of the lines' glyphs that the lines around
    /// stay clear of, as ``LineGroup/Line/clearInkTop`` tells, or `nil` when no glyph has such ink.
    ///
    /// Without any ink, the boxes of the lines count instead.
    private var glyphInkThatStaysClear: ClosedRange<CGFloat>?

    /// The space in points that belongs above the layout when it is one fragment of a block and
    /// follows another fragment, such as the gap before an item of a loose list.
    package private(set) var leadingSpacing: CGFloat = 0

    /// The distance in points from the top of the layout to where the next fragment of the same
    /// block starts, before that fragment's ``leadingSpacing``.
    package private(set) var advance: CGFloat = 0

    /// The text as the reader sees it, which VoiceOver reads.
    package let text: String

    /// The length of ``text`` in UTF-16 code units.
    package let textLength: Int

    /// The offsets in ``text`` where the paragraphs start that hold only a thematic break.
    package let thematicBreakParagraphs: Set<Int>

    package let tasks: [TaskBoxSpan]

    package private(set) var taskBoxes: [TaskBox] = []

    package let headings: [HeadingSpan]

    package let listItemStarts: [ListItemStart]

    package let quotedText: [QuotedText]

    package let inkCanLeaveItsLine = true

    /// The width in points of the widest line and the padding after it, which is at least
    /// ``width``.
    ///
    /// It is larger than ``width`` only when lines do not wrap and in a display formula at the root
    /// of the document that is wider than its line. A line that does not wrap counts the whitespace
    /// at its end as far as ``maximumUnwrappedWidth``, though ``lines`` leave it out of their
    /// bounds.
    package private(set) var contentWidth: CGFloat = 0

    /// The width in points at which a line that does not wrap at ``width`` wraps after all.
    ///
    /// Core Animation places layers in single precision, which is exact to a hundredth of a
    /// point up to this width. A line of any length then scrolls and draws in place.
    package nonisolated static let maximumUnwrappedWidth: CGFloat = 100_000

    /// The links in the order of the text.
    ///
    /// A link has a frame for each part of its text on one line that runs in one direction. The
    /// frame covers the heights that the line holds, which ``heights(ofLine:)`` gives, so the
    /// frames of different lines overlap only where their boxes do, as after a lone U+2028. A line
    /// that the ink of other lines covers holds no heights and gives no frame, because a point
    /// there finds the text of the line whose ink lies there.
    package private(set) var links: [LinkArea] = []

    /// The images that have boxes of their own, in the order of the text.
    ///
    /// The layout draws nothing in the boxes.
    package private(set) var images: [ImageAttachment] = []

    /// About how many bytes of memory the layout keeps.
    ///
    /// On an iOS 27.2 simulator (2026-12-25), the estimate lay between 18% below and 18% above
    /// the median of what the malloc statistics grew by over seven layouts of a block, before and
    /// after ``prepareForDrawing()``. The sample held up to 98 blocks from each of six documents
    /// in `fixtures/documents`. For the rows of five tables, whose cells take less memory than
    /// other paragraphs, it lay between 2% below and 7% above (2026-12-26).
    package private(set) var retainedBytes = 0

    package private(set) var formulas: [FormulaAttachment] = []

    /// The parts of formulas that scroll sideways on cards of their own, from the top.
    ///
    /// A display formula at the root of the document has none, because its whole block scrolls on
    /// one card, across ``contentWidth``.
    package var formulaCards: [FormulaCard] { blockDrawing.formulaCards }

    /// The formulas that show their source and have not closed, by the offsets of their opening
    /// delimiters in the source text.
    ///
    /// The core cannot typeset them, or `sourceFormulas` named them. A formula that grows past
    /// what the core typesets is one of them.
    package private(set) var openFormulasShownAsSource: [UInt32] = []

    /// The horizontal extent of the ink that ``glyphRuns(lines:)`` and
    /// ``rectangles(lines:scale:)`` draw for all lines, in the block's coordinates, or `nil` if
    /// none of its glyphs and rectangles has bounds.
    ///
    /// The extent reaches 2 points farther on each side and out to whole points, because
    /// antialiasing and placing bitmaps on whole pixels move the drawn pixels past the ink.
    package private(set) var horizontalInkExtent: ClosedRange<CGFloat>?

    /// The width of the widest ink among the glyphs that ``glyphRuns(lines:)`` draws for all lines,
    /// or 0 without glyphs.
    package var widestGlyphInk: CGFloat { fragment.contents.glyph_width }

    /// The rectangle that ``draw(lines:in:for:)`` may paint, in the block's coordinates.
    ///
    /// It spans ``contentWidth`` and ``horizontalInkExtent`` across, and the height and the ink of
    /// every line down, out to whole points.
    package private(set) lazy var drawingBounds = measureDrawingBounds()

    /// The grapheme clusters of the lines that ``clusters(ofLine:)`` has read, by the index of the
    /// line, or `nil` except while the layout finds the frames of ranges.
    private var readClusters: [Int: [CoreDisplayList.GraphemeEdges]]?

    /// How many times the layout has read the grapheme clusters of a line from the core.
    ///
    /// Each read walks the whole line. So the layout reads each line at most once while it finds
    /// the frames of several ranges, and one line for each hit test.
    package private(set) var clusterReadCount = 0

    /// The places between the grapheme clusters of ``text`` that the core keeps whole.
    private lazy var clusterBoundaries = GraphemeClusterBoundaries(of: text)

    /// Places the underlines and strikethroughs at 1, 2 and 3 pixels per point, so that the first
    /// draw on the main thread does not.
    ///
    /// It also settles ``drawingBounds``. Call it where the block is laid out, off the main thread.
    package func prepareForDrawing() {
        _ = drawingBounds
        blockDrawing.prepareDecorations()
        retainedBytes = estimateRetainedBytes()
    }

    /// The most in points that the ink of a line may reach into the ink of the lines above it
    /// before the line grows, which is the tolerance that the core uses.
    package static let inkTolerance: CGFloat = 1.0 / 64.0

    /// What the block draws, which the layout fills in while it lays out.
    private var blockDrawing = BlockDrawing()

    private var paragraphs: [BlockDrawing.Paragraph] { blockDrawing.paragraphs }
    private var fragment: CoreLayoutFragment { blockDrawing.fragment }
    private var shapes: BlockShapes { blockDrawing.shapes }

    /// How much of a block's look a layout gives up to show text that the core refuses otherwise.
    package enum Simplification: Sendable {
        /// The block keeps its look.
        case none

        /// System fonts replace the fonts of the text. Formulas show their source, and images
        /// their alternative text.
        case systemFonts

        /// The text also loses its paragraph styles, and shows a question mark for each character
        /// that starts outside ASCII.
        case plainText
    }

    /// Lays out a fragment that is not a table row.
    ///
    /// - Parameters:
    ///   - records: The records of the fragment.
    ///   - style: The fonts, colors and spacing of the block. The layout does not keep the style,
    ///     because the hundreds of layouts of a long document would each hold a copy.
    ///   - width: The width in points that the text wraps at. A width of 0 or less sets no limit.
    ///   - fonts: The font state that the core lays out the paragraphs with. The layout keeps the
    ///     fonts that it draws with, and not the state.
    ///   - inset: The space in points between the left edge of the document and a code block's
    ///     card.
    ///   - codeColors: The colors of the lines of a code block. Only a code block at the root
    ///     shows them.
    ///   - firstCodeLine: The index in the whole code block of the first line to lay out.
    ///   - sourceFormulas: The formulas that show their source without the core reading them, by
    ///     the offsets of their opening delimiters in the source text.
    ///   - imageRenderer: The renderer that gives the box of each image its size, or `nil` to show
    ///     the alternative text of every image.
    ///   - simplification: What the block gives up of its look.
    /// - Throws: ``CoreFontState/Failure`` if the core refuses a font or a paragraph.
    package convenience init(
        records: ElementRecords,
        style: CoreLayoutStyle,
        width: CGFloat,
        fonts: CoreFontState,
        inset: CGFloat = 0,
        codeColors: CodeColors = CodeColors(),
        firstCodeLine: Int = 0,
        sourceFormulas: Set<UInt32> = [],
        imageRenderer: ImageRenderer? = nil,
        simplification: Simplification = .none
    ) throws(CoreFontState.Failure) {
        let style = style.simplified(by: simplification)
        let kind = records.first?.kind
        let wrappingWidth =
            kind == .code ? Self.maximumUnwrappedWidth : width > 0 ? width : .infinity
        let text = try fonts.attributedText(
            of: records,
            style: style,
            width: width,
            wrappingWidth: wrappingWidth,
            inset: inset,
            codeColors: codeColors,
            firstCodeLine: firstCodeLine,
            sourceFormulas: sourceFormulas,
            imageRenderer: imageRenderer,
            simplification: simplification
        )
        let scrollsFormulas = kind != .code && kind != .math
        try self.init(
            text: text,
            fragment: fonts.layoutFragment(of: text, scrollsFormulas: scrollsFormulas),
            records: records,
            style: style,
            width: width,
            fonts: fonts,
            simplification: simplification
        )
    }

    /// Reads a fragment that the core laid out.
    ///
    /// - Parameters:
    ///   - text: The text of the fragment.
    ///   - fragment: The core's layout of the text.
    ///   - records: The records of the fragment.
    ///   - style: The style that the core built the text in.
    ///   - width: The width in points of the area that the block fills, or the distance from the
    ///     left edge of the document to the right edge of the table for a row.
    ///   - fonts: The font state that laid out the text.
    ///   - simplification: What the text gave up of its look.
    ///   - columns: Where the text of each cell of a table row can lie across the row, in points.
    /// - Throws: ``CoreFontState/Failure`` if the core does not give a paragraph.
    init(
        text: CoreAttributedText,
        fragment: CoreLayoutFragment,
        records: ElementRecords,
        style: CoreLayoutStyle,
        width: CGFloat,
        fonts: CoreFontState,
        simplification: Simplification,
        columns: [ClosedRange<CGFloat>] = []
    ) throws(CoreFontState.Failure) {
        self.width = width
        self.simplification = simplification
        let kind = records.first?.kind
        rootKind = kind
        wrapsLines = kind != .code
        trailingPadding =
            switch kind {
            case .code: style.style.codeBlockPadding.right
            case .math: style.style.mathBlockPadding.right
            default: 0
            }
        self.text = text.string
        textLength = text.contents.input.text_length
        thematicBreakParagraphs = text.thematicBreakParagraphs
        tasks = text.taskBoxes
        headings = text.headings
        listItemStarts = text.listItemStarts
        quotedText = text.quotedText
        leadingSpacing =
            text.contents.leading_spacing + (text.styledParagraphs.first?.style.line_spacing ?? 0)
        blockDrawing.fragment = fragment
        blockDrawing.paragraphs = try fragment.paragraphs()
        stacks = Self.stacks(of: text, in: fragment)
        placeFormulas(text.formulas)
        prepareDrawing(of: text, links: text.links(in: records.element), style: style, fonts: fonts)
        for index in stacks.indices {
            var stack = stacks[index]
            stack.columns = columns[safe: index] ?? 0...max(0, contentWidth)
            stack.readHeights(held: heights(ofLine:), drawn: drawingHeights(ofLine:))
            stacks[index] = stack
        }
        retainedBytes = estimateRetainedBytes()
    }

    /// Creates a layout without text, lines or height.
    ///
    /// - Parameter width: The width in points of the area that the block fills.
    package init(emptyWithWidth width: CGFloat) {
        self.width = width
        simplification = .plainText
        rootKind = nil
        wrapsLines = true
        trailingPadding = 0
        text = ""
        textLength = 0
        thematicBreakParagraphs = []
        tasks = []
        headings = []
        listItemStarts = []
        quotedText = []
        contentWidth = width
    }

    /// What the block gave up of its look.
    package let simplification: Simplification

    /// The kind of the block at the root of the document that the text comes from.
    private let rootKind: RecordKind?

    /// The space in points to the right of lines that do not wrap and of a wide display formula.
    private let trailingPadding: CGFloat

    /// The lines of each cell of a table row, or all lines of any other block.
    private(set) var stacks: [LineStack] = []

    /// All lines of a block that is not a table row.
    private var onlyStack: LineStack {
        stacks.first ?? LineStack(lines: 0..<0, text: 0..<0, heights: 0..<0)
    }

    /// Returns the lines of each cell of a table row, or all lines of any other fragment.
    private static func stacks(
        of text: CoreAttributedText,
        in fragment: CoreLayoutFragment
    ) -> [LineStack] {
        let lines = fragment.lines
        let cells = text.cellRanges
        guard !cells.isEmpty else {
            return [
                LineStack(
                    lines: lines.indices,
                    text: 0..<text.contents.input.text_length,
                    heights: 0..<max(0, fragment.contents.height)
                )
            ]
        }
        let starts = cells.map { cell in lines.partitioningIndex { $0.start >= cell.lowerBound } }
        let ends = starts.dropFirst() + [lines.count]
        return zip(cells, zip(starts, ends)).map { cell, ends in
            let indices = ends.0..<ends.1
            let boxes = lines[indices].map(\.bounds)
            let top = boxes.map(\.minY).min() ?? 0
            let bottom = boxes.map(\.maxY).max() ?? top
            return LineStack(lines: indices, text: cell, heights: top..<max(top, bottom))
        }
    }

    /// Returns the lines above and below a line, with the line itself.
    private func stack(ofLine line: Int) -> LineStack {
        let next = stacks.partitioningIndex { $0.lines.lowerBound > line }
        return next > 0 ? stacks[next - 1] : onlyStack
    }

    /// Returns whether a UTF-16 code unit ends a line, so that a paragraph that holds nothing but
    /// it is empty.
    ///
    /// These are the characters after which the core adds an empty line at the end of its text,
    /// which leaves out U+000B.
    private static func endsLine(_ unit: unichar) -> Bool {
        switch unit {
        case 0x0A, 0x0C, 0x0D, 0x85, 0x2028, 0x2029: true
        default: false
        }
    }

    /// Keeps the formulas of the text with whether they show their source.
    ///
    /// - Parameter formulas: The formulas in the order of the text, each with the offset of its
    ///   opening delimiter in the source text.
    private func placeFormulas(_ formulas: [(identity: UInt32, formula: FormulaAttachment)]) {
        guard !formulas.isEmpty else {
            return
        }
        let shownAsSource = Set(fragment.sourceFormulas)
        self.formulas = formulas.map { identity, formula in
            var formula = formula
            formula.showsSource = shownAsSource.contains(identity)
            return formula
        }
        openFormulasShownAsSource = formulas.lazy.filter { !$0.formula.isClosed }.map(\.identity)
            .filter(shownAsSource.contains)
    }

    /// Returns the UTF-16 offset in ``text`` of a line's first character.
    ///
    /// The line groups of a line split over several hold its parts in visual order, so the part
    /// that starts the text can come after the others.
    package func start(ofLine index: Int) -> Int {
        fragment.lines[index].start
    }

    /// Returns the UTF-16 range of ``text`` on the lines whose ``heights(ofLine:)`` overlap a band
    /// of heights.
    ///
    /// - Parameter heights: Distances in points from the top of the block.
    /// - Returns: The range from the start of the first line in the band to the end of the last,
    ///   or an empty range when no line overlaps the band. The last line of a paragraph holds the
    ///   separator that ends it.
    package func textRange(onLinesIn heights: Range<CGFloat>) -> Range<Int> {
        textRange(onLinesIn: heights, of: onlyStack)
    }

    /// Returns the UTF-16 range of ``text`` on the lines of a stack that overlap a band of heights,
    /// as ``textRange(onLinesIn:)`` does for a block.
    func textRange(onLinesIn heights: Range<CGFloat>, of stack: LineStack) -> Range<Int> {
        let band = lineIndices(in: heights, of: stack)
        func start(ofLineOrEnd line: Int) -> Int {
            line < stack.lines.upperBound ? self.start(ofLine: line) : stack.text.upperBound
        }
        return start(ofLineOrEnd: band.lowerBound)..<start(ofLineOrEnd: band.upperBound)
    }

    package func holdsCharacter(at offset: Int, onLinesIn heights: Range<CGFloat>) -> Bool {
        textRange(onLinesIn: heights).contains(offset)
    }

    /// Returns where some ranges of ``text`` lie on a line.
    ///
    /// The call reads the line from the core once, however many ranges there are.
    package func extents(
        of ranges: [Range<Int>],
        onLine line: Int
    ) -> [[ClosedRange<CGFloat>]] {
        let start = paragraphStart(ofLine: line)
        let clusters = clusters(ofLine: line)
        var next = 0
        return ranges.map { range in
            while next < clusters.count,
                clusters[next].textRange.upperBound + start <= range.lowerBound
            {
                next += 1
            }
            let first = next
            while next < clusters.count,
                clusters[next].textRange.lowerBound + start < range.upperBound
            {
                next += 1
            }
            return clusters[first..<next].map(\.extent)
        }
    }

    /// Returns the heights that the carets, the selection rectangles and the link frames of a line
    /// cover.
    ///
    /// These are the heights that the line holds, as ``offset(closestTo:)`` describes, or the
    /// line's box when the ink of other lines covers all of it.
    ///
    /// - Parameter line: An index in ``lines``.
    /// - Returns: Distances in points from the top of the block.
    package func heights(ofLine line: Int) -> Range<CGFloat> {
        let held = heldHeights(ofLine: line)
        let box = lines[line].bounds
        return held.isEmpty ? box.minY..<max(box.minY, box.maxY) : held
    }

    /// Returns the heights where a point finds a line, as ``offset(closestTo:)`` describes, which
    /// are empty when the ink of other lines covers the line.
    private func heldHeights(ofLine line: Int) -> Range<CGFloat> {
        let held = fragment.lines[line].held
        return held.start..<held.end
    }

    /// Returns the UTF-16 offset of the first character of a line, or ``textLength`` past the
    /// last line.
    private func start(ofLineOrEnd index: Int) -> Int {
        index < lines.count ? start(ofLine: index) : textLength
    }

    /// Reads the lines and what the core placed on them, and adds what the layout draws itself.
    ///
    /// - Parameters:
    ///   - text: The text that the core laid out.
    ///   - links: The links in the order of the text.
    ///   - style: The style of the block.
    ///   - fonts: The font state that laid out the paragraphs.
    private func prepareDrawing(
        of text: CoreAttributedText,
        links: [CoreAttributedText.Link],
        style: CoreLayoutStyle,
        fonts: CoreFontState
    ) {
        let colors = text.colors
        blockDrawing.textColors = text.runs.reduce(into: []) { textColors, run in
            let color = colors[Int(run.color)]
            if let last = textColors.last, last.color === color {
                textColors[textColors.count - 1].end = Int(run.end)
            } else {
                textColors.append((Int(run.end), color))
            }
        }
        for paragraph in paragraphs {
            for group in paragraph.displayList.lineGroups {
                for index in 0..<group.runCount {
                    let instance = group.fontInstance(ofRun: index)
                    if blockDrawing.font(at: instance) == nil, let font = fonts.font(at: instance) {
                        blockDrawing.instanceFonts.append((instance, font as UIFont))
                    }
                }
            }
        }
        height = fragment.contents.height
        advance = fragment.contents.advance
        if !text.attachments.isEmpty {
            images = placeImages(text.attachments)
        }
        placeQuoteRules(beside: text.quotes, style: style.style)
        placeShapes(of: text, style: style)
        blockDrawing.colors = colors
        if !self.shapes.colors.isEmpty {
            var objects = ColorObjects()
            objects.insert(contentsOf: colors)
            objects.insert(contentsOf: self.shapes.colors)
            blockDrawing.colors = objects.colors
        }
        measureInk()
        horizontalInkExtent = measureHorizontalInk()
        contentWidth = width
        if wrapsLines {
            let wideFormulas =
                formulas.isEmpty || rootKind == .table
                ? [] : lines.indices.compactMap { wideFormula(onLine: $0) }
            if rootKind == .math {
                if let formula = wideFormulas.first {
                    contentWidth = max(width, formula.content.upperBound + trailingPadding)
                }
            } else {
                blockDrawing.formulaCards = wideFormulas
            }
        } else {
            let limit = Self.maximumUnwrappedWidth - trailingPadding
            let widestLine =
                fragment.lines.map { max($0.bounds.maxX, min($0.reach, limit)) }.max() ?? 0
            if widestLine + trailingPadding > width {
                contentWidth = (widestLine + trailingPadding).rounded(.up)
            }
        }
        self.links = findLinks(links)
    }

    /// Finds the heights of what the lines draw.
    private func measureInk() {
        let ink = fragment.lines.compactMap(\.ink.range)
        if let top = ink.map(\.lowerBound).min(), let bottom = ink.map(\.upperBound).max() {
            verticalInkExtent = top...bottom
            glyphInkThatStaysClear = fragment.contents.clear_ink.range
        } else if let first = lines.first, let bottom = lines.map(\.bounds.maxY).max() {
            verticalInkExtent = first.bounds.minY...max(first.bounds.minY, bottom)
            glyphInkThatStaysClear = verticalInkExtent
        }
        let painted = fragment.lines.compactMap(\.painted.range)
        if let extent = verticalInkExtent,
            let top = (painted.map(\.lowerBound) + shapes.rules.map(\.frame.minY)).min(),
            let bottom = (painted.map(\.upperBound) + shapes.rules.map(\.frame.maxY)).max()
        {
            verticalInkExtent = min(extent.lowerBound, top)...max(extent.upperBound, bottom)
        }
    }

    /// Returns the heights from ``top(ofLines:)`` to ``bottom(ofLines:)`` of a line alone.
    private func drawingHeights(ofLine line: Int) -> Range<CGFloat> {
        let top = top(ofLines: line..<line + 1)
        return top..<max(top, bottom(ofLines: line..<line + 1))
    }

    /// Places the task boxes, the bullets and the rules of thematic breaks on the characters that
    /// hold them.
    ///
    /// A list item that starts with a thematic break draws its marker and the rule on one
    /// character.
    ///
    /// The quote rules draw before the thematic breaks, so call it after
    /// ``placeQuoteRules(beside:style:)``.
    private func placeShapes(of text: CoreAttributedText, style: CoreLayoutStyle) {
        guard !fragment.shapes.isEmpty else {
            return
        }
        let shapes = text.shapes
        for extent in fragment.shapes {
            let index = Int(extent.line)
            let line = fragment.lines[index]
            switch shapes[Int(extent.source)] {
            case let .listMarker(marker):
                let list = style.style.lists[
                    level: Int(marker.level),
                    isOrdered: marker.is_ordered
                ]
                let shape = list.shape(
                    of: marker,
                    font: style.fonts[Int(marker.font)],
                    at: extent.left...extent.right,
                    baseline: line.baseline,
                    line: index,
                    isRightToLeft: line.is_right_to_left
                )
                blockDrawing.shapes.listMarkers.append(shape)
                if marker.isTask {
                    taskBoxes.append(
                        TaskBox(
                            markerStart: Int(marker.source_start),
                            isChecked: marker.kind == RMD_LIST_MARKER_COMPLETED_TASK,
                            frame: shape.frame,
                            line: index,
                            textEdge: line.is_right_to_left ? extent.left : extent.right,
                            isRightToLeft: line.is_right_to_left
                        )
                    )
                }
            case let .thematicBreak(thematicBreak, ascent):
                let rule = style.style.rule(
                    of: thematicBreak,
                    ascent: ascent,
                    after: extent.left...extent.right,
                    baseline: line.baseline,
                    width: width,
                    isRightToLeft: line.is_right_to_left
                )
                blockDrawing.shapes.add(rule, onLines: index...index, of: lines.count)
            }
        }
    }

    /// Returns the images in the order of the text, at the places that the core gave their inline
    /// boxes.
    private func placeImages(_ spans: [AttachmentSpan]) -> [ImageAttachment] {
        var remaining = spans[...]
        var images: [ImageAttachment] = []
        for index in lines.indices {
            let start = paragraphStart(ofLine: index)
            let placed = inlineBoxes(onLine: index).filter(\.isAttachment)
            for inlineBox in placed.sorted(by: { $0.textRange.lowerBound < $1.textRange.lowerBound }
            ) {
                let offset = start + inlineBox.textRange.lowerBound
                remaining = remaining.drop { $0.location < offset }
                guard let span = remaining.first, span.location == offset else {
                    continue
                }
                let frame = CGRect(
                    x: CGFloat(inlineBox.left),
                    y: lines[index].baseline - CGFloat(inlineBox.height),
                    width: CGFloat(inlineBox.right - inlineBox.left),
                    height: CGFloat(inlineBox.height + inlineBox.depth)
                )
                images.append(
                    ImageAttachment(
                        offset: offset,
                        identity: span.identity,
                        image: span.image,
                        renderer: span.renderer,
                        frame: frame
                    )
                )
            }
        }
        return images
    }

    /// Returns about how many bytes of memory the layout keeps.
    private func estimateRetainedBytes() -> Int {
        var bytes = 1_000 + 2 * textLength + fragment.contents.byte_count
        bytes += stacks.reduce(0) { $0 + $1.byteCount }
        let paragraphBytes = rootKind == .table ? 350 : 1_000
        for paragraph in paragraphs {
            let groupBytes = paragraph.displayList.lineGroups.reduce(0) { $0 + $1.bytes.count }
            bytes += paragraphBytes + groupBytes * 3 / 2
        }
        bytes += blockDrawing.preparedDecorations.values.reduce(0) {
            $0 + MemoryLayout<RmdFragmentRectangle>.stride * $1.count
        }
        bytes += shapes.listMarkers.reduce(0) {
            $0 + MemoryLayout<ListMarker>.stride
                + MemoryLayout<TextRectangle>.stride * $1.rectangles.count
        }
        bytes += MemoryLayout<TaskBox>.stride * taskBoxes.count
        bytes += MemoryLayout<FormulaAttachment>.stride * formulas.count
        bytes += MemoryLayout<FormulaCard>.stride * formulaCards.count
        bytes += images.reduce(0) { $0 + $1.retainedBytes }
        return links.reduce(bytes) { $0 + 540 + $1.destination.utf8.count }
    }

    /// Returns the index of the line that holds a UTF-16 offset of ``text``.
    func line(containing offset: Int) -> Int? {
        guard offset >= 0, !lines.isEmpty else {
            return nil
        }
        let next = fragment.lines.partitioningIndex { $0.start > offset }
        return next > 0 ? next - 1 : nil
    }

    /// Returns the index of the line that a height in a paragraph's display list falls on.
    ///
    /// - Parameters:
    ///   - paragraph: The index in ``paragraphs`` of the paragraph that holds the display list.
    ///   - y: A distance in points from the top of the display list.
    /// - Returns: The last of the paragraph's lines whose box starts at or above `y`, its first
    ///   line when `y` lies above them all, or `nil` when no line of the block comes from it.
    private func lineIndex(paragraph: Int, coreY y: CGFloat) -> Int? {
        let lines = lineIndices(ofParagraph: paragraph)
        guard let first = lines.first else {
            return nil
        }
        var low = first + 1
        var high = lines.upperBound
        while low < high {
            let middle = (low + high) / 2
            if CGFloat(coreLine(at: middle).top) <= y {
                low = middle + 1
            } else {
                high = middle
            }
        }
        return low - 1
    }

    /// Returns the indices of the lines of a paragraph.
    private func lineIndices(ofParagraph paragraph: Int) -> Range<Int> {
        let lines = fragment.lines
        return lines.partitioningIndex {
            $0.paragraph >= paragraph
        }..<lines.partitioningIndex { $0.paragraph > paragraph }
    }

    /// Returns a line, or its first part, as the display list of its paragraph holds it.
    private func coreLine(at index: Int) -> LineGroup.Line {
        let line = fragment.lines[index]
        let paragraph = paragraphs[Int(line.paragraph)]
        return paragraph.displayList.lineGroups[Int(line.line_group)].line(at: Int(line.line))
    }

    /// Returns the UTF-16 offset in ``text`` where the paragraph of a line starts.
    private func paragraphStart(ofLine index: Int) -> Int {
        paragraphs[Int(fragment.lines[index].paragraph)].start
    }

    /// Returns the run of lines from the first to the last whose ``heights(ofLine:)`` overlap a
    /// band of heights from the top of the block.
    private func lineIndices(in heights: Range<CGFloat>, of stack: LineStack) -> Range<Int> {
        stack.lines(holding: heights, held: self.heights(ofLine:))
    }

    /// Returns the band of a line in the coordinates of its paragraph's display list, as wide as
    /// any line can reach.
    private func coreBand(ofLine index: Int) -> CGRect {
        let line = coreLine(at: index)
        let reach: CGFloat = 1_000_000
        return CGRect(
            x: -reach,
            y: CGFloat(line.top),
            width: 2 * reach,
            height: max(0, CGFloat(line.height))
        )
    }

    /// Returns the grapheme clusters of a line, with offsets from the start of its paragraph and
    /// edges in the coordinates of the block.
    ///
    /// While the layout finds the frames of several ranges, it reads the clusters of each line from
    /// the core once, however many ranges the line holds.
    private func clusters(ofLine index: Int) -> [CoreDisplayList.GraphemeEdges] {
        if let clusters = readClusters?[index] {
            return clusters
        }
        clusterReadCount += 1
        let line = fragment.lines[index]
        var clusters =
            (try? paragraphs[Int(line.paragraph)].displayList.graphemeEdges(
                ofLine: Int(line.line),
                inLineGroup: Int(line.line_group)
            )) ?? []
        if line.x_offset != 0 {
            for index in clusters.indices {
                clusters[index].start += line.x_offset
                clusters[index].end += line.x_offset
            }
        }
        readClusters?[index] = clusters
        return clusters
    }

    /// Returns the left and right edges of each part of a range of ``text`` on a line that lies
    /// side by side and runs in one direction, from left to right.
    ///
    /// A line break at the end of the range is left out, so that no part runs on to the end of the
    /// line, unless it belongs to an open formula, which the core typesets with it.
    private func horizontalExtents(
        of range: Range<Int>,
        onLine index: Int,
        characters: NSString
    ) -> [ClosedRange<CGFloat>] {
        var end = range.upperBound
        while end > range.lowerBound, Self.endsLine(characters.character(at: end - 1)),
            formulas(in: (end - 1)..<end).isEmpty
        {
            end -= 1
        }
        let start = paragraphStart(ofLine: index)
        return clusters(ofLine: index)
            .covered(by: (range.lowerBound - start)..<(end - start))
            .contiguousExtents()
    }

    /// Returns the indices of the lines that a range of ``text`` reaches.
    private func lineIndices(holding range: Range<Int>) -> ClosedRange<Int>? {
        guard !range.isEmpty, let first = line(containing: range.lowerBound),
            let last = line(containing: range.upperBound - 1)
        else {
            return nil
        }
        return first...max(first, last)
    }

    /// Returns the part of a range of ``text`` that lies on a line.
    private func range(_ range: Range<Int>, onLine index: Int) -> Range<Int> {
        range.clamped(to: start(ofLine: index)..<start(ofLineOrEnd: index + 1))
    }

    /// Places the rule beside each quote, from the top of its first line to the bottom of its
    /// last, or of the fragment when the quote goes on below it.
    ///
    /// A quote whose lines change direction gets a rule for each stretch of lines in one
    /// direction, on the side where those lines start.
    private func placeQuoteRules(
        beside quotes: CoreAttributedText.Values<RmdQuote>,
        style: LayoutStyle
    ) {
        for quote in quotes {
            guard let indices = lineIndices(holding: Int(quote.start)..<Int(quote.end)) else {
                continue
            }
            var start = indices.lowerBound
            for end in indices {
                let isRightToLeft = fragment.lines[start].is_right_to_left
                guard
                    end == indices.upperBound
                        || fragment.lines[end + 1].is_right_to_left != isRightToLeft
                else {
                    continue
                }
                let top = lines[start].bounds.minY
                let bottom =
                    quote.is_open && end == indices.upperBound ? height : lines[end].bounds.maxY
                let rule = CGRect(
                    x: isRightToLeft ? width - quote.inset - style.quoteRuleWidth : quote.inset,
                    y: top,
                    width: style.quoteRuleWidth,
                    height: bottom - top
                )
                blockDrawing.shapes.add(
                    TextRectangle(kind: .rule, frame: rule, color: style.quoteRuleColor),
                    onLines: start...end,
                    of: lines.count
                )
                start = end + 1
            }
        }
    }

    /// Returns the links with their frames, which cover the heights that their lines hold.
    ///
    /// The core gives no place to a link on a line that the ink of other lines covers, because a
    /// point there finds the line whose ink lies there.
    private func findLinks(_ links: [CoreAttributedText.Link]) -> [LinkArea] {
        var extents = fragment.links[...]
        return links.enumerated().map { index, link in
            let placed = extents.prefix { $0.source == index }
            extents = extents.dropFirst(placed.count)
            return LinkArea(
                destination: link.destination,
                text: copiedText(in: link.range) ?? "",
                range: link.range,
                frames: placed.map { extent in
                    let heights = heights(ofLine: Int(extent.line))
                    return CGRect(
                        x: extent.left,
                        y: heights.lowerBound,
                        width: extent.right - extent.left,
                        height: heights.upperBound - heights.lowerBound
                    )
                }
            )
        }
    }

    /// Returns the rectangles that a range of ``text`` covers on a line, across the heights that
    /// ``heights(ofLine:)`` gives for it.
    private func frames(
        of range: Range<Int>,
        onLine index: Int,
        characters: NSString
    ) -> [CGRect] {
        let heights = heights(ofLine: index)
        return horizontalExtents(
            of: self.range(range, onLine: index),
            onLine: index,
            characters: characters
        ).map { extent in
            CGRect(
                x: extent.lowerBound,
                y: heights.lowerBound,
                width: extent.upperBound - extent.lowerBound,
                height: heights.upperBound - heights.lowerBound
            )
        }
    }

    /// Returns the attachments and the parts of formulas on a line.
    private func inlineBoxes(onLine index: Int) -> [LineGroup.InlineBox] {
        let line = fragment.lines[index]
        let displayList = paragraphs[Int(line.paragraph)].displayList
        return line.parts.flatMap { part in
            let group = displayList.lineGroups[part.group]
            return group.line(at: part.line).inlineBoxIndices.map { group.inlineBox(at: $0) }
        }
    }

    /// Returns the part of a formula that is wider than a line and has the line to itself, or `nil`
    /// for any other line.
    ///
    /// The frame starts at a whole point left of the line, so that it holds the ink of glyphs that
    /// reach past the edge of the line, such as an italic f.
    private func wideFormula(onLine index: Int) -> FormulaCard? {
        guard let inlineBox = inlineBoxes(onLine: index).first(where: \.scrolls) else {
            return nil
        }
        let box = lines[index].bounds
        let drawn =
            fragment.lines[index].drawn.range.map(Self.drawingExtent) ?? box.minX...box.maxX
        let left = min(box.minX, drawn.lowerBound)
        let right = max(left, box.maxX)
        let heights = index..<index + 1
        let top = top(ofLines: heights)
        return FormulaCard(
            id: FormulaPieceID(
                formula: inlineBox.objectID,
                offset: inlineBox.textRange.lowerBound - inlineBox.objectTextRange.lowerBound
            ),
            line: index,
            frame: CGRect(
                x: left,
                y: top,
                width: right - left,
                height: bottom(ofLines: heights) - top
            ),
            content: left..<max(right, drawn.upperBound)
        )
    }

    /// Returns how far drawing reaches across for some ink, which is 2 points past it on each side
    /// and out to whole points.
    ///
    /// Antialiasing and placing bitmaps on whole pixels move the drawn pixels past the ink.
    private static func drawingExtent(of ink: ClosedRange<CGFloat>) -> ClosedRange<CGFloat> {
        (ink.lowerBound - 2).rounded(.down)...(ink.upperBound + 2).rounded(.up)
    }

    private func measureHorizontalInk() -> ClosedRange<CGFloat>? {
        let frames = shapes.rules.map(\.frame) + shapes.listMarkers.map(\.frame)
        let drawn = fragment.contents.drawn
        let left = frames.reduce(drawn.start) { min($0, $1.minX) }
        let right = frames.reduce(drawn.end) { max($0, $1.maxX) }
        return left <= right ? Self.drawingExtent(of: left...right) : nil
    }

    private func measureDrawingBounds() -> CGRect {
        let ink = horizontalInkExtent
        let areas = stacks.map(\.columns) + (ink.map { [$0] } ?? [])
        let minX = areas.map(\.lowerBound).min() ?? 0
        let maxX = areas.map(\.upperBound).max() ?? 0
        let minY = min(0, top(ofLines: lines.indices).rounded(.down))
        let maxY = max(height, bottom(ofLines: lines.indices).rounded(.up))
        return CGRect(x: minX, y: minY, width: maxX - minX, height: maxY - minY)
    }

    /// Returns where the boxes of a run of lines start, in points from the top of the block.
    private func boxTop(ofLines range: Range<Int>) -> CGFloat {
        guard range.lowerBound < lines.count else {
            return 0
        }
        let stack = stack(ofLine: range.lowerBound)
        return range.lowerBound <= stack.lines.lowerBound
            ? stack.heights.lowerBound : lines[range.lowerBound].bounds.minY
    }

    /// Returns where the boxes of a run of lines end, in points from the top of the block.
    private func boxBottom(ofLines range: Range<Int>) -> CGFloat {
        guard range.upperBound > 0 else {
            return height
        }
        let stack = stack(ofLine: range.upperBound - 1)
        return range.upperBound < stack.lines.upperBound
            ? lines[range.upperBound].bounds.minY : stack.heights.upperBound
    }

    /// Returns where ``draw(lines:in:for:)`` starts to draw a run of lines, in points from the top
    /// of the block.
    ///
    /// It is the top of the run's boxes, or a whole point at or above the top of a rectangle that
    /// a line of the run paints where that lies higher.
    /// It is also no lower than a whole point at least 2 points above the top of the run's ink,
    /// because antialiasing moves the drawn pixels past the ink.
    package func top(ofLines range: Range<Int>) -> CGFloat {
        var top = boxTop(ofLines: range)
        for line in fragment.lines[range.clamped(to: fragment.lines.indices)] {
            if let ink = line.ink.range {
                top = min(top, (ink.lowerBound - 2).rounded(.down))
            }
            if let painted = line.painted.range {
                top = min(top, painted.lowerBound.rounded(.down))
            }
        }
        return top
    }

    /// Returns where ``draw(lines:in:for:)`` stops drawing a run of lines, in points from the top
    /// of the block.
    ///
    /// It is the bottom of the run's boxes, or a whole point at or below the bottom of a
    /// rectangle that a line of the run paints or of a quote rule that ends in the run where that
    /// lies lower. It is also no higher than a whole point at least 2 points below the bottom of
    /// the run's ink, because antialiasing moves the drawn pixels past the ink.
    package func bottom(ofLines range: Range<Int>) -> CGFloat {
        var bottom = boxBottom(ofLines: range)
        let rulesByLine = shapes.rulesByLine
        if let last = range.clamped(to: rulesByLine.indices).last {
            let next = last + 1 < rulesByLine.count ? rulesByLine[last + 1] : []
            for rule in rulesByLine[last] where !next.contains(rule) {
                bottom = max(bottom, shapes.rules[rule].frame.maxY.rounded(.up))
            }
        }
        for line in fragment.lines[range.clamped(to: fragment.lines.indices)] {
            if let ink = line.ink.range {
                bottom = max(bottom, (ink.upperBound + 2).rounded(.up))
            }
            if let painted = line.painted.range {
                bottom = max(bottom, painted.upperBound.rounded(.up))
            }
        }
        return bottom
    }

    /// Returns the run of lines from the first to the last that draws into a band of heights,
    /// with the block's top at a height, or one such run for each cell of a table row.
    ///
    /// A line draws from ``top(ofLines:)`` to ``bottom(ofLines:)`` of the line alone, which hold
    /// the ink of its glyphs.
    ///
    /// - Parameters:
    ///   - heights: Distances in points in the coordinates that `top` is in.
    ///   - top: The height of the block's top.
    /// - Returns: The indices in ``lines``, or none when no line draws into the band.
    package func lineIndices(
        drawingIn heights: Range<CGFloat>,
        placedAt top: CGFloat
    ) -> RangeSet<Int> {
        var found = RangeSet<Int>()
        for stack in stacks {
            found.insert(contentsOf: lineIndices(of: stack, drawingIn: heights, placedAt: top))
        }
        return found
    }

    /// Returns the run of lines of a stack that draws into a band of heights, as
    /// ``lineIndices(drawingIn:placedAt:)`` finds them.
    func lineIndices(
        of stack: LineStack,
        drawingIn heights: Range<CGFloat>,
        placedAt top: CGFloat
    ) -> Range<Int> {
        stack.lines(drawingIn: heights, placedAt: top, drawn: drawingHeights(ofLine:))
    }

    /// Returns whether some lines draw between two horizontal places.
    func draws(lines range: Range<Int>, between left: CGFloat, and right: CGFloat) -> Bool {
        func reaches(_ ink: ClosedRange<CGFloat>) -> Bool {
            let extent = Self.drawingExtent(of: ink)
            return extent.lowerBound < right && extent.upperBound > left
        }
        return range.contains { line in
            fragment.lines[line].drawn.range.map(reaches) ?? false
                || fragment.backgrounds.onLine(line).contains { reaches($0.x...$0.x + $0.width) }
        }
    }

    /// Returns the glyphs of some of the block's lines where ``draw(lines:in:for:)`` draws them.
    ///
    /// A run of the core splits where the color of its text changes. A glyph takes the color of
    /// the first character of its cluster.
    ///
    /// - Parameter range: The indices in ``lines``. Indices outside ``lines`` and the lines of
    ///   ``formulaCards`` have no glyphs.
    /// - Returns: The runs in the order of the lines and of the core's runs on each line, with
    ///   origins in the block's coordinates.
    package func glyphRuns(lines range: Range<Int>) -> [GlyphRun] {
        blockDrawing.glyphRuns(
            lines: range,
            drawingIn: BlockDrawing.allHeights,
            origins: BlockDrawing.allOrigins
        )
    }

    /// Returns the backgrounds, strikethroughs and underlines of the text on some of the block's
    /// lines, the quote rules beside them, and their task boxes and bullets.
    ///
    /// Strikethroughs and underlines sit on whole pixels from the baseline on a display with
    /// `scale` pixels per point. An underline that joins fonts whose underlines differ in thickness
    /// can have its top and bottom on half pixels. iOS draws both the same way (iOS 27.2 simulator,
    /// 2026-12-25). A rule spans the lines of its quote, also outside `range`.
    ///
    /// - Parameters:
    ///   - range: The indices in ``lines``. Indices outside ``lines`` have no rectangles.
    ///   - scale: The pixels per point of the display that the rectangles draw on.
    /// - Returns: For each line in order, its backgrounds, then its strikethroughs, then its
    ///   underlines, then the rules of its formulas, but none of these for the lines of
    ///   ``formulaCards``. Then the thematic breaks and quote bars, then the task boxes and
    ///   bullets, with the check mark of a checked box after it. All are in the block's
    ///   coordinates.
    package func rectangles(lines range: Range<Int>, scale: CGFloat) -> [TextRectangle] {
        blockDrawing.rectangles(lines: range, scale: scale)
    }

    /// Draws some of the block's lines with Core Graphics, with the parts of quote rules beside
    /// them.
    ///
    /// The lines draw their glyph runs, backgrounds, strikethroughs, underlines, task boxes and
    /// bullets, also where their ink reaches past their boxes. Strikethroughs and underlines sit
    /// where ``rectangles(lines:scale:)`` puts them at the context's scale. Where a quote rule goes
    /// on past `range`, it draws only beside the boxes of the lines in `range`, so the rules of
    /// consecutive runs of lines meet without overlapping pixels. At its own ends it draws whole,
    /// even where a line's box reaches below the top of the next. A line of ``formulaCards`` draws
    /// only its quote rules.
    ///
    /// - Parameters:
    ///   - range: The indices in ``lines`` to draw. Indices outside ``lines`` draw nothing.
    ///   - context: The context to draw into, with its y axis pointing down.
    ///   - traits: The traits that dynamic colors resolve with.
    package func draw(lines range: Range<Int>, in context: CGContext, for traits: UITraitCollection)
    {
        let range = range.clamped(to: lines.indices)
        guard !range.isEmpty else {
            return
        }
        let heights = Self.heightsDrawn(in: context)
        var rectangles = blockDrawing.textRectangles(
            lines: range,
            drawingIn: heights,
            scale: Self.scale(of: context)
        )
        rectangles += ruleParts(besideLines: range).compactMap { part in
            part.rectangle { Self.pixelAligned($0, in: context) }
        }
        rectangles += shapes.listMarkerRectangles(lines: range)
        let runs = blockDrawing.glyphRuns(
            lines: range,
            drawingIn: heights,
            origins: glyphOrigins(drawnIn: context)
        )
        traits.performAsCurrent {
            GlyphRenderer.draw(runs, rectangles: rectangles, in: context)
        }
    }

    /// The part of a rule that a run of lines draws.
    private struct RulePart: Equatable {
        var x: CGFloat
        var width: CGFloat
        var color: UIColor

        /// Where the rule starts, or a point above the lines if it starts higher, which changes
        /// nothing that they draw.
        var top: CGFloat

        /// Where the rule ends, or a point below the lines if it ends lower.
        var bottom: CGFloat

        /// Where the lines start if the rule goes on above them.
        var topCut: CGFloat?

        /// Where the lines end if the rule goes on below them.
        var bottomCut: CGFloat?

        /// Returns the rectangle that draws the part.
        ///
        /// - Parameter pixelAligned: Moves a cut to the nearest edge of a pixel, which lies up to
        ///   half a point away.
        /// - Returns: The rectangle, or `nil` if it is empty.
        func rectangle(pixelAligned: (CGFloat) -> CGFloat) -> TextRectangle? {
            let top = max(top, topCut.map(pixelAligned) ?? top)
            let bottom = min(bottom, bottomCut.map(pixelAligned) ?? bottom)
            let frame = CGRect(x: x, y: top, width: width, height: max(0, bottom - top))
            return frame.isEmpty ? nil : TextRectangle(kind: .rule, frame: frame, color: color)
        }
    }

    /// Returns the parts of the block's rules that a run of lines draws, in the order of the rules.
    private func ruleParts(besideLines range: Range<Int>) -> [RulePart] {
        let rulesByLine = shapes.rulesByLine
        let linesTop = boxTop(ofLines: range)
        let linesBottom = boxBottom(ofLines: range)
        return shapes.ruleIndices(lines: range).map { index in
            let rule = shapes.rules[index]
            let continuesAbove =
                range.lowerBound > 0 && rulesByLine[range.lowerBound - 1].contains(index)
            let continuesBelow =
                range.upperBound < rulesByLine.count
                && rulesByLine[range.upperBound].contains(index)
            return RulePart(
                x: rule.frame.minX,
                width: rule.frame.width,
                color: rule.color,
                top: continuesAbove ? max(rule.frame.minY, linesTop - 1) : rule.frame.minY,
                bottom: continuesBelow ? min(rule.frame.maxY, linesBottom + 1) : rule.frame.maxY,
                topCut: continuesAbove ? linesTop : nil,
                bottomCut: continuesBelow ? linesBottom : nil
            )
        }
    }

    package var comparedColors: [UIColor] { blockDrawing.colors }

    package func draws(
        lines range: Range<Int>,
        like other: any LayoutFragment,
        scale: CGFloat
    ) -> Bool {
        guard let other = other as? CoreBlockLayout,
            lines.indices.contains(range), other.lines.indices.contains(range)
        else {
            return false
        }
        return blockDrawing.drawsText(onLines: range, like: other.blockDrawing, scale: scale)
            && ruleParts(besideLines: range) == other.ruleParts(besideLines: range)
            && shapes.listMarkerRectangles(lines: range)
                == other.shapes.listMarkerRectangles(lines: range)
    }

    /// Returns the glyphs that ``draw(_:in:for:)`` draws into a band of heights for a card.
    package func glyphRuns(
        on card: FormulaCard,
        drawingIn heights: Range<CGFloat>
    ) -> [GlyphRun] {
        blockDrawing.glyphRuns(onLine: card.line, drawingIn: heights)
    }

    /// Returns the rectangles that ``draw(_:in:for:)`` draws into a band of heights for a card.
    package func rectangles(
        on card: FormulaCard,
        drawingIn heights: Range<CGFloat>,
        scale: CGFloat
    ) -> [TextRectangle] {
        blockDrawing.textRectangles(onLine: card.line, drawingIn: heights, scale: scale)
    }

    /// Draws the formula of a card with Core Graphics where it lies before a scroll, with the
    /// strikethroughs and underlines of its line.
    ///
    /// - Parameters:
    ///   - card: One of ``formulaCards``.
    ///   - context: The context to draw into, with its y axis pointing down.
    ///   - traits: The traits that dynamic colors resolve with.
    package func draw(
        _ card: FormulaCard,
        in context: CGContext,
        for traits: UITraitCollection
    ) {
        let heights = Self.heightsDrawn(in: context)
        let rectangles = rectangles(
            on: card,
            drawingIn: heights,
            scale: Self.scale(of: context)
        )
        let runs = glyphRuns(on: card, drawingIn: heights)
        traits.performAsCurrent {
            GlyphRenderer.draw(runs, rectangles: rectangles, in: context)
        }
    }

    /// Returns the heights that a context draws, and ``DocumentLayout/lineReach`` more on either
    /// side.
    private static func heightsDrawn(in context: CGContext) -> Range<CGFloat> {
        let area = context.boundingBoxOfClipPath
        guard !area.isNull else {
            return 0..<0
        }
        return area.minY - DocumentLayout.lineReach..<area.maxY + DocumentLayout.lineReach
    }

    /// Returns the x coordinates that hold the origins of the glyphs that a context draws some of.
    ///
    /// The measured ink of the block's glyphs tells how far they reach from their origins. A context
    /// as wide as the block's content needs no measurement, because it draws every glyph.
    private func glyphOrigins(drawnIn context: CGContext) -> Range<CGFloat> {
        let area = context.boundingBoxOfClipPath
        guard !area.isNull else {
            return 0..<0
        }
        guard area.minX > 0 || area.maxX < contentWidth else {
            return BlockDrawing.allOrigins
        }
        let reach = fragment.contents.glyph_reach
        return area.minX - (reach.end + 2)..<area.maxX - (reach.start - 2)
    }

    /// Returns the pixels per point of a context.
    private static func scale(of context: CGContext) -> CGFloat {
        let transform = context.userSpaceToDeviceSpaceTransform
        return (transform.a * transform.a + transform.b * transform.b).squareRoot()
    }

    /// Returns a y coordinate moved to the nearest pixel boundary of a context.
    private static func pixelAligned(_ y: CGFloat, in context: CGContext) -> CGFloat {
        let device = context.convertToDeviceSpace(CGPoint(x: 0, y: y))
        return context.convertToUserSpace(CGPoint(x: device.x, y: device.y.rounded())).y
    }

    /// Returns the paragraph that holds the caret positions of a UTF-16 offset of ``text``, with
    /// the offset in the paragraph's text.
    ///
    /// The offset after a paragraph's separator belongs to the next paragraph, and the end of the
    /// text to the last paragraph.
    private func paragraphPosition(of offset: Int) -> (paragraph: Int, offset: Int)? {
        guard !paragraphs.isEmpty else {
            return nil
        }
        let index = max(0, paragraphs.partitioningIndex { $0.start > offset } - 1)
        return (index, min(offset, textLength) - paragraphs[index].start)
    }

    /// Returns the UTF-16 offset in ``text`` of the caret position nearest to a point.
    ///
    /// The point's height picks the line that holds it, or the nearest line. A line holds the
    /// heights of its ink and the rest of its box. Where the ink of a line reaches into the box of
    /// another line, the line whose ink it is holds those heights. Where the ink of two lines
    /// overlaps by more than ``inkTolerance``, as that of box-drawing characters does, each line
    /// holds its box there. The core then finds the caret on that line nearest the point's x, at a
    /// height that lies above the next line of the paragraph where the boxes of the two lines
    /// overlap.
    ///
    /// - Parameter point: A point in the block's coordinates.
    /// - Returns: An offset from 0 to ``textLength``.
    package func offset(closestTo point: CGPoint) -> Int {
        guard let line = heldLine(at: point.y, of: onlyStack) else {
            return 0
        }
        return offset(closestTo: point, foundOnLine: line)
    }

    /// Returns the offset of the caret position nearest to a point on the line that
    /// ``heldLine(at:of:)`` finds for its height.
    func offset(closestTo point: CGPoint, foundOnLine line: Int) -> Int {
        let text = stack(ofLine: line).text
        return coreOffset(closestTo: point.x, onLine: line)
            ?? (point.y < lines[line].bounds.minY ? text.lowerBound : text.upperBound)
    }

    /// Returns the offset whose caret lies nearest a horizontal place on a line.
    ///
    /// The core finds the caret as ``offset(closestTo:)`` does, on the line itself, so a move by
    /// lines counts every line whatever ink reaches into it. The offset's caret lies on the line,
    /// as ``offset(_:keptOnLine:startingAt:)`` keeps it, unless the line starts inside a
    /// character and holds nothing after it. The offset is then the character's end, whose caret
    /// lies at the start of the next line unless the text ends there.
    ///
    /// - Parameters:
    ///   - x: A distance in points from the left of the block.
    ///   - line: An index in ``lines``.
    /// - Returns: An offset from 0 to ``textLength``.
    package func offset(closestTo x: CGFloat, onLine line: Int) -> Int {
        guard lines.indices.contains(line) else {
            return line < 0 ? 0 : textLength
        }
        let start = start(ofLine: line)
        return offset(
            coreOffset(closestTo: x, onLine: line) ?? start,
            keptOnLine: line,
            startingAt: start
        )
    }

    /// Returns the character under a point, or the one nearest to it on the line that holds the
    /// point.
    ///
    /// The point's height picks the line as ``offset(closestTo:)`` describes. Of the characters
    /// on that line, the point finds the one whose selection spans its x. A point inside a run
    /// that goes against the direction of its paragraph thus finds the letter under it, which an
    /// offset's caret alone cannot tell, because an offset where the direction changes has a
    /// caret at each end of the run. A point beside the line's text finds the nearer of the two
    /// characters around the caret nearest to it.
    ///
    /// - Parameter point: A point in the block's coordinates.
    /// - Returns: The offsets of the character, or `nil` if ``text`` is empty.
    package func characterRange(at point: CGPoint) -> Range<Int>? {
        characterRange(at: point, in: onlyStack)
    }

    /// Returns the character on the lines of a stack that is under a point or nearest to it, as
    /// ``characterRange(at:)`` finds it, or `nil` if the stack has no text.
    func characterRange(at point: CGPoint, in stack: LineStack) -> Range<Int>? {
        guard !stack.text.isEmpty, let index = heldLine(at: point.y, of: stack) else {
            return nil
        }
        let characters = text as NSString
        let textStart = paragraphStart(ofLine: index)
        let clusters = clusters(ofLine: index).filter {
            let last = textStart + $0.textRange.upperBound - 1
            return !Self.endsLine(characters.character(at: last))
                || !formulas(in: last..<(last + 1)).isEmpty
        }
        if let spanning = clusters.first(where: { $0.extent.contains(point.x) }) {
            return characterRange(containing: textStart + spanning.textRange.lowerBound)
        }
        func distance(to range: Range<Int>) -> CGFloat {
            clusters.covered(by: (range.lowerBound - textStart)..<(range.upperBound - textStart))
                .map { max(0, $0.extent.lowerBound - point.x, point.x - $0.extent.upperBound) }
                .min() ?? .infinity
        }
        let caret = offset(closestTo: point.x, onLine: index)
        return [caret, caret - 1].filter(stack.text.contains)
            .map { characterRange(containing: $0) }
            .min { distance(to: $0) < distance(to: $1) }
    }

    /// Returns the card on the line that a height finds, as ``offset(closestTo:)`` describes, or
    /// `nil` when that line has none.
    package func formulaCard(at y: CGFloat) -> FormulaCard? {
        formulaCards.isEmpty ? nil : heldLine(at: y, of: onlyStack).flatMap(formulaCard(onLine:))
    }

    /// Returns the index of the line of a stack that holds a height, as ``offset(closestTo:)``
    /// describes, or `nil` without lines.
    func heldLine(at y: CGFloat, of stack: LineStack) -> Int? {
        guard let first = stack.lines.first, let last = stack.lines.last else {
            return nil
        }
        if let line = lineIndices(in: y..<y.nextUp, of: stack).first(where: {
            heldHeights(ofLine: $0).contains(y)
        }) {
            return line
        }
        let nearest = min(max(y, lines[first].bounds.minY), lines[last].bounds.maxY - 0.5)
        return min(stack.lines.partitioningIndex { lines[$0].bounds.maxY > nearest }, last)
    }

    /// Returns the offset whose caret the core puts nearest a horizontal place on a line, or
    /// `nil` if the core finds none.
    ///
    /// The core finds the edges of a formula that it typesets. An offset that it finds inside the
    /// source of another formula moves to the formula's nearer end, which the offsets tell for a
    /// formula that wraps.
    private func coreOffset(closestTo x: CGFloat, onLine index: Int) -> Int? {
        let paragraphIndex = fragment.lines[index].paragraph
        let paragraph = paragraphs[Int(paragraphIndex)]
        let line = coreLine(at: index)
        let coreTop = CGFloat(line.top)
        var coreBottom = coreTop + CGFloat(line.height)
        if index + 1 < lines.count, fragment.lines[index + 1].paragraph == paragraphIndex {
            coreBottom = min(coreBottom, CGFloat(coreLine(at: index + 1).top))
        }
        let coreY = (coreTop + max(coreTop, coreBottom)) / 2
        let point = CGPoint(x: x - fragment.lines[index].x_offset, y: coreY)
        guard let position = try? paragraph.displayList.closestPosition(to: point) else {
            return nil
        }
        let text = stack(ofLine: index).text
        let offset = min(
            max(text.lowerBound, paragraph.start + position.offset),
            text.upperBound
        )
        guard let formula = formulas(in: offset..<(offset + 1)).first?.range,
            formula.lowerBound < offset
        else {
            return offset
        }
        let isNearStart: Bool
        if lineIndices(holding: formula) == index...index,
            case let extents = horizontalExtents(
                of: formula,
                onLine: index,
                characters: self.text as NSString
            ),
            let left = extents.first?.lowerBound, let right = extents.last?.upperBound
        {
            let start = caretRect(at: formula.lowerBound).minX
            isNearStart = (x - left < right - x) == (start - left < right - start)
        } else {
            isNearStart = offset - formula.lowerBound < formula.upperBound - offset
        }
        return isNearStart ? formula.lowerBound : formula.upperBound
    }

    /// Returns the caret at a UTF-16 offset of ``text``, as tall as the heights that
    /// ``heights(ofLine:)`` gives for the line that holds it.
    ///
    /// The offset's caret comes from the core, at the start edge of the text after the offset, on
    /// the last line that starts at or before the offset.
    ///
    /// - Parameter offset: An offset from 0 to ``textLength``.
    /// - Returns: A rectangle 2 points wide in the block's coordinates.
    package func caretRect(at offset: Int) -> CGRect {
        guard let position = paragraphPosition(of: max(0, offset)),
            let caret = try? paragraphs[position.paragraph].displayList.caretRect(
                for: CoreDisplayList.TextPosition(offset: position.offset)
            ),
            let index = line(containing: min(max(0, offset), textLength))
        else {
            let line = lines.last?.bounds ?? .zero
            return CGRect(x: line.maxX, y: line.minY, width: 2, height: line.height)
        }
        let heights = heights(ofLine: index)
        return CGRect(
            x: caret.minX + fragment.lines[index].x_offset,
            y: heights.lowerBound,
            width: 2,
            height: heights.upperBound - heights.lowerBound
        )
    }

    /// Returns the rectangles that a selection of a range of ``text`` covers on the lines whose
    /// ``heights(ofLine:)`` overlap a band of heights.
    ///
    /// The work grows with the lines in the band, not with the range. Each rectangle is one that
    /// ``selectionRects(in:)`` returns for the whole range, in the same order.
    ///
    /// - Parameters:
    ///   - range: UTF-16 offsets of ``text``.
    ///   - heights: Distances in points from the top of the block.
    /// - Returns: The rectangles in the block's coordinates, with whether their paragraphs run
    ///   right to left.
    package func selectionRects(
        in range: Range<Int>,
        onLinesIn heights: Range<CGFloat>
    ) -> [FragmentSelectionRect] {
        selectionRects(in: range, onLinesIn: heights, of: onlyStack)
    }

    /// Returns the rectangles that a selection of a range of ``text`` covers on the lines of a
    /// stack whose ``heights(ofLine:)`` overlap a band of heights.
    ///
    /// - Parameters:
    ///   - range: UTF-16 offsets of ``text`` that lie on the lines of the stack.
    ///   - heights: Distances in points from the top of the block, or `nil` for all lines.
    ///   - stack: One of ``stacks``.
    /// - Returns: The rectangles, where one that runs to the end of a line stops at the right edge
    ///   of the stack's ``LineStack/columns``.
    func selectionRects(
        in range: Range<Int>,
        onLinesIn heights: Range<CGFloat>?,
        of stack: LineStack
    ) -> [FragmentSelectionRect] {
        let kept = heights.map { lineIndices(in: $0, of: stack) } ?? stack.lines
        return selectionRects(in: range, onLines: kept, of: stack)
    }

    /// Returns the rectangles that a selection of a range of ``text`` covers, as tall as the
    /// heights that ``heights(ofLine:)`` gives for their lines.
    ///
    /// A selection that holds a paragraph's separator runs on to the end of the paragraph's last
    /// line. A rectangle that runs to the end of a line stops at ``contentWidth``.
    ///
    /// The rectangles come line by line from the top. On a line they come from left to right,
    /// apart from the rectangles that hold the start and the end of the range. The first
    /// rectangle holds the start and the last one holds the end, so that the selection's handles
    /// sit at its ends where text of both directions shares a line.
    ///
    /// A line of ``formulaCards`` has one rectangle that scrolls with its card. The indent beside
    /// the card has a rectangle of its own, which comes first and stays in place.
    ///
    /// - Parameter range: UTF-16 offsets of ``text``.
    /// - Returns: One rectangle for each part of a line that the range covers, in the block's
    ///   coordinates, with whether its paragraph runs right to left.
    package func selectionRects(in range: Range<Int>) -> [FragmentSelectionRect] {
        selectionRects(in: range, onLinesIn: nil, of: onlyStack)
    }

    /// Returns the rectangles that each of some ranges of ``text`` covers.
    ///
    /// The layout reads each line from the core once, however many of the ranges lie on it.
    ///
    /// - Parameter ranges: UTF-16 offsets of ``text``.
    /// - Returns: The rectangles of each range, line by line from the top, in the block's
    ///   coordinates.
    package func frames(of ranges: [Range<Int>]) -> [[CGRect]] {
        readClusters = [:]
        defer {
            readClusters = nil
        }
        let characters = text as NSString
        return ranges.map { range in
            lineIndices(holding: range).map { indices in
                indices.flatMap { frames(of: range, onLine: $0, characters: characters) }
            } ?? []
        }
    }

    /// Returns the rectangles that a selection of a range of ``text`` covers on some of the lines
    /// of a stack.
    private func selectionRects(
        in range: Range<Int>,
        onLines kept: Range<Int>,
        of stack: LineStack
    ) -> [FragmentSelectionRect] {
        let range = range.clamped(to: stack.text)
        guard !range.isEmpty, !kept.isEmpty else {
            return []
        }
        var rects: [FragmentSelectionRect] = []
        let first = max(
            Int(fragment.lines[kept.lowerBound].paragraph),
            paragraphs.partitioningIndex { $0.start > range.lowerBound } - 1
        )
        let last = min(
            Int(fragment.lines[kept.upperBound - 1].paragraph),
            paragraphs.partitioningIndex { $0.start >= range.upperBound } - 1
        )
        for index in first..<max(first, last + 1) {
            let paragraph = paragraphs[index]
            let localStart = max(range.lowerBound, paragraph.start) - paragraph.start
            let localEnd =
                min(range.upperBound, paragraph.start + paragraph.length) - paragraph.start
            let local = localStart..<max(localStart, localEnd)
            let lines = lineIndices(ofParagraph: index)
            let shown = lines.clamped(to: kept)
            guard !local.isEmpty, !shown.isEmpty else {
                continue
            }
            let visible = coreBand(ofLine: shown.lowerBound).union(
                coreBand(ofLine: shown.upperBound - 1)
            )
            guard
                var parts = try? paragraph.displayList.selectionRects(for: local, in: visible)
            else {
                continue
            }
            if range.lowerBound < paragraph.start, shown.lowerBound == lines.lowerBound {
                coverIndent(beforeLine: lines.lowerBound, of: stack, in: &parts)
            }
            if range.lowerBound >= paragraph.start,
                let start = parts.firstIndex(where: \.containsStart)
            {
                parts.insert(parts.remove(at: start), at: 0)
            }
            if range.upperBound <= paragraph.start + paragraph.length,
                let end = parts.lastIndex(where: \.containsEnd)
            {
                parts.append(parts.remove(at: end))
            }
            var lastCard: FormulaCard?
            for part in parts {
                guard
                    let line = lineIndex(paragraph: index, coreY: part.rect.midY),
                    shown.contains(line)
                else {
                    continue
                }
                if let card = formulaCard(onLine: line) {
                    if card != lastCard {
                        rects += selectionRects(in: range, on: card)
                    }
                    lastCard = card
                    continue
                }
                let heights = heights(ofLine: line)
                let shift = fragment.lines[line].x_offset
                let left = part.rect.minX + shift
                let right = min(part.rect.maxX + shift, stack.columns.upperBound)
                rects.append(
                    FragmentSelectionRect(
                        rect: CGRect(
                            x: left,
                            y: heights.lowerBound,
                            width: max(0, right - left),
                            height: heights.upperBound - heights.lowerBound
                        ),
                        isRightToLeft: fragment.lines[line].is_right_to_left
                    )
                )
            }
        }
        return rects
    }

    /// Returns the rectangles that a selection of a range of ``text`` covers on the line of a card.
    ///
    /// The rectangle on the card runs to its content's edges where the selection goes on past the
    /// line. If the selection started above the line, a rectangle before it covers the indent
    /// between the edge of the width and the card, as on any other line.
    private func selectionRects(
        in range: Range<Int>,
        on card: FormulaCard
    ) -> [FragmentSelectionRect] {
        let formulas = formulas(in: range).map(\.range)
        let lower = min(range.lowerBound, formulas.first?.lowerBound ?? range.lowerBound)
        let upper = max(range.upperBound, formulas.last?.upperBound ?? range.upperBound)
        let range = lower..<upper
        let line = start(ofLine: card.line)..<start(ofLineOrEnd: card.line + 1)
        let isRightToLeft = fragment.lines[card.line].is_right_to_left
        let startsAbove = range.lowerBound < line.lowerBound
        let endsBelow = range.upperBound >= line.upperBound && card.line + 1 < lines.count
        let extents = horizontalExtents(
            of: range.clamped(to: line),
            onLine: card.line,
            characters: text as NSString
        )
        let first = extents.first?.lowerBound
        let last = extents.map(\.upperBound).max()
        let left: CGFloat
        let right: CGFloat
        if isRightToLeft {
            right = startsAbove ? card.content.upperBound : last ?? card.content.lowerBound
            left = endsBelow ? card.content.lowerBound : first ?? right
        } else {
            left = startsAbove ? card.content.lowerBound : first ?? card.content.upperBound
            right = endsBelow ? card.content.upperBound : last ?? left
        }
        let heights = heights(ofLine: card.line)
        func rect(from minX: CGFloat, to maxX: CGFloat) -> CGRect {
            CGRect(
                x: minX,
                y: heights.lowerBound,
                width: max(0, maxX - minX),
                height: heights.upperBound - heights.lowerBound
            )
        }
        var rects = [
            FragmentSelectionRect(
                rect: rect(from: left, to: right),
                isRightToLeft: isRightToLeft,
                formulaCard: card
            )
        ]
        let indent =
            isRightToLeft
            ? rect(from: card.frame.maxX, to: contentWidth) : rect(from: 0, to: card.frame.minX)
        if startsAbove, indent.width > 0 {
            rects.insert(FragmentSelectionRect(rect: indent, isRightToLeft: isRightToLeft), at: 0)
        }
        return rects
    }

    /// Runs the selection of a paragraph's first line over the indent before the line, from the
    /// line's start to the edge of the width, for a selection that started in an earlier paragraph.
    ///
    /// The core covers that indent before each later line of a paragraph, but it lays out each
    /// paragraph on its own and cannot tell that the selection started before the paragraph. A
    /// selection in a `UITextView` covers it before the first line too. As in the core, the
    /// rectangle at the line's start grows when its text runs in the paragraph's direction, and a
    /// rectangle of its own covers the indent otherwise.
    ///
    /// - Parameters:
    ///   - index: The index in ``lines`` of the paragraph's first line.
    ///   - stack: The stack that holds the line.
    ///   - parts: The rectangles of the paragraph's selection from its display list, line by line
    ///     and from left to right on each line.
    private func coverIndent(
        beforeLine index: Int,
        of stack: LineStack,
        in parts: inout [CoreDisplayList.SelectionRect]
    ) {
        let line = fragment.lines[index]
        let edges =
            (stack.columns.lowerBound - line.x_offset)...(stack.columns.upperBound - line.x_offset)
        let count = parts.prefix {
            lineIndex(paragraph: Int(line.paragraph), coreY: $0.rect.midY) == index
        }.count
        guard count > 0 else {
            return
        }
        let groups = paragraphs[Int(line.paragraph)].displayList.lineGroups
        let coreLines = line.parts.map { groups[$0.group].line(at: $0.line) }
        let tolerance: CGFloat = 0.001
        if line.is_right_to_left {
            let start = max(
                coreLines.map { CGFloat($0.right) }.max() ?? 0,
                parts[..<count].map(\.rect.maxX).max() ?? 0
            )
            guard start < edges.upperBound else {
                return
            }
            let last = parts[count - 1]
            if last.writingDirection == .rightToLeft, last.rect.maxX >= start - tolerance {
                parts[count - 1].rect.size.width = edges.upperBound - last.rect.minX
            } else {
                parts.insert(
                    CoreDisplayList.SelectionRect(
                        rect: CGRect(
                            x: start,
                            y: last.rect.minY,
                            width: edges.upperBound - start,
                            height: last.rect.height
                        ),
                        writingDirection: .rightToLeft,
                        containsStart: false,
                        containsEnd: false
                    ),
                    at: count
                )
            }
        } else {
            let start = min(
                coreLines.map { CGFloat($0.left) }.min() ?? 0,
                parts[..<count].map(\.rect.minX).min() ?? 0
            )
            guard start > edges.lowerBound else {
                return
            }
            let first = parts[0]
            if first.writingDirection == .leftToRight, first.rect.minX <= start + tolerance {
                parts[0].rect = CGRect(
                    x: edges.lowerBound,
                    y: first.rect.minY,
                    width: first.rect.maxX - edges.lowerBound,
                    height: first.rect.height
                )
            } else {
                parts.insert(
                    CoreDisplayList.SelectionRect(
                        rect: CGRect(
                            x: edges.lowerBound,
                            y: first.rect.minY,
                            width: start - edges.lowerBound,
                            height: first.rect.height
                        ),
                        writingDirection: .leftToRight,
                        containsStart: false,
                        containsEnd: false
                    ),
                    at: 0
                )
            }
        }
    }

    /// Returns the formula of ``text`` that holds a UTF-16 offset, or the grapheme cluster as the
    /// core keeps it whole.
    ///
    /// The first call asks the core for the boundaries of every cluster of ``text``, as
    /// ``GraphemeClusterBoundaries`` describes.
    ///
    /// - Parameter offset: A UTF-16 offset smaller than ``textLength``.
    /// - Returns: The range of the formula or the cluster in UTF-16 code units.
    package func characterRange(containing offset: Int) -> Range<Int> {
        formulas(in: offset..<(offset + 1)).first?.range
            ?? clusterBoundaries.cluster(containing: offset)
    }

    /// Returns whether the paragraph that holds a UTF-16 offset of ``text`` runs right to left.
    package func isRightToLeft(at offset: Int) -> Bool {
        line(containing: min(max(0, offset), max(0, textLength - 1)))
            .map(isRightToLeft(onLine:)) ?? false
    }

    /// Returns whether the paragraph of a line runs right to left.
    func isRightToLeft(onLine line: Int) -> Bool {
        fragment.lines[line].is_right_to_left
    }
}
