import CoreText
package import UIKit

/// One block laid out by the core at a fixed width, ready to draw, to select in and to hit-test.
///
/// The layout builds the block's text as ``BlockLayout`` does and hands each paragraph of it to
/// the core with the paragraph's style. It then stacks the paragraphs as TextKit 2 does. A line
/// keeps the space that its paragraph's line spacing adds below it, and a paragraph's spacing
/// before it lies above its first line. The core picks the fonts of characters that the style's
/// fonts cannot show.
///
/// The core keeps the ink of each line of a paragraph clear of the ink of the lines above it, and
/// the layout keeps it clear of the ink of earlier paragraphs by the same rule. A line whose ink
/// would reach into theirs grows by whole points above its glyphs. Only what box-drawing characters
/// and the like draw past their line to join the lines around them may overlap. Ink can still reach
/// past a line's box where it touches no other ink, and the layout draws it there.
///
/// The layout draws the glyphs of the core's runs, the backgrounds of text such as a code span's,
/// the rules of quotes and thematic breaks, strikethroughs, underlines, task boxes and bullets as
/// ``BlockLayout`` draws them. It draws each glyph in the color of its first character. Carets,
/// selections and hit tests come from the core's geometry of each paragraph, and each is as tall
/// as its line, as in ``BlockLayout``.
///
/// A font can join letters of different styles in one ligature. Where Core Text draws the letters
/// apart, as in `f[i](https://example.com)`, the core shapes them apart too. Both keep a ligature
/// that a script requires, such as that of an Arabic lam and alef, and draw it in the color of its
/// first letter (iOS 26.5 and 27.2 simulators, 2026-12-22). In a font with a `morx` table, the core
/// also keeps a ligature that Core Text splits if its letters would no longer join, as in
/// `ل[له](https://example.com)` in Geeza Pro (iOS 27.2 simulator, 2026-12-25).
///
/// A vertical tab, and each tab after the 256th of a paragraph, lays out as a space. ``text`` keeps
/// the original characters. A mark that no font holds together with the letter before it draws as
/// the box that the letter's font has for a missing glyph.
///
/// You can build a layout on any thread, but only one thread may use it at a time. Layouts that
/// share a font state can be built at the same time.
package final class CoreBlockLayout: UnitLayout {
    /// The width in points of the area that the block fills.
    ///
    /// Lines wrap at this width when ``wrapsLines`` is true.
    package let width: CGFloat

    /// Whether lines wrap at ``width``.
    ///
    /// The lines of a code block at the root of the reply do not wrap. A line wraps only past
    /// ``BlockLayout/maximumUnwrappedWidth``. The lines of a table cell do not wrap at all while
    /// the table measures them.
    package let wrapsLines: Bool

    /// The height in points, which holds every line.
    ///
    /// It is the lowest bottom of a line rounded up to a whole point. A bottom that passes a whole
    /// point by no more than ``positionError`` of the bottom rounds down to it instead.
    package private(set) var height: CGFloat = 0

    /// The largest error of a position that the core gives, as a fraction of the position.
    ///
    /// The core rounds its positions to `Float` values, so lines that add up to 182 points can
    /// end at 182.0000038, and lines that add up to 41,100 points at 41,100.0016. A line whose
    /// box would end within that error of the top of the next line ends at that top, and a line
    /// whose box would pass the ``height`` by no more than that error ends at the height.
    package static let positionError = CGFloat(Float.ulpOfOne)

    /// The lines from top to bottom.
    package private(set) var lines: [LaidOutLine] = []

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

    /// The space in points that belongs above the layout when it is one unit of a block and
    /// follows another unit, as ``BlockLayout/leadingSpacing`` gives it.
    package private(set) var leadingSpacing: CGFloat = 0

    /// The distance in points from the top of the layout to where the next unit of the same block
    /// starts, before that unit's ``leadingSpacing``, as ``BlockLayout/advance`` gives it.
    package private(set) var advance: CGFloat = 0

    /// The text as the reader sees it, which VoiceOver reads.
    package let text: String

    /// The length of ``text`` in UTF-16 code units.
    package let textLength: Int

    /// The offsets in ``text`` where the paragraphs start that hold only a thematic break.
    package let thematicBreakParagraphs: Set<Int>

    package let tasks: [TaskBoxSpan]

    package let headings: [HeadingSpan]

    package let listItemStarts: [ListItemStart]

    package let quotedText: [QuotedText]

    package let inkCanLeaveItsLine = true

    /// The width in points of the widest line and the padding after it, which is at least
    /// ``width``.
    ///
    /// It is larger than ``width`` only when lines do not wrap and in a display formula at the root
    /// of the reply that is wider than its line. A line that does not wrap counts the whitespace at
    /// its end as far as ``BlockLayout/maximumUnwrappedWidth``, as in TextKit 2, though ``lines``
    /// leave it out of their bounds.
    package private(set) var contentWidth: CGFloat = 0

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
    package private(set) var images: [LaidOutImage] = []

    /// About how many bytes of memory the layout keeps.
    ///
    /// On an iOS 27.2 simulator (2026-12-21), the estimate lay between 25% below and 14% above
    /// the median of what the malloc statistics grew by over seven layouts of a block, for at
    /// least 90 of 95 sample blocks whether or not links were underlined, and up to 38% below for
    /// the rest. For the `math` document in `fixtures/documents`, it lay 3% above.
    package private(set) var retainedBytes = 0

    package private(set) var formulas: [LaidOutFormula] = []

    /// The parts of formulas that scroll sideways on cards of their own, from the top.
    ///
    /// A display formula at the root of the reply has none, because its whole block scrolls on one
    /// card, across ``contentWidth``.
    package var formulaCards: [FormulaCard] { blockDrawing.formulaCards }

    /// The formulas that show their source and have not closed, by the offsets of their opening
    /// delimiters in the reply's source.
    ///
    /// The core cannot typeset them, or `sourceFormulas` named them. A formula that grows past
    /// what the core typesets is one of them.
    package private(set) var openFormulasShownAsSource: [UInt32] = []

    /// Whether ``glyphRuns(lines:)`` and ``rectangles(lines:scale:)`` hold everything that
    /// ``draw(lines:in:for:)`` draws, where it draws it.
    ///
    /// It is false when a run draws an outline glyph from a font with color glyphs, such as the
    /// lone regional indicator of a flag that is still streaming in, because Core Graphics puts
    /// such a glyph on whole pixels by a rule of its own, as ``BlockLayout/isDrawableFromRuns``
    /// describes. The first read checks the glyphs of every such run.
    package private(set) lazy var isDrawableFromRuns = !drawsOutlineFromColorFont()

    /// The horizontal extent of the ink that ``glyphRuns(lines:)`` and
    /// ``rectangles(lines:scale:)`` draw for all lines, in the block's coordinates, or `nil` if
    /// none of its glyphs and rectangles has bounds.
    ///
    /// It counts the glyphs and rectangles as ``BlockLayout/horizontalInkExtent`` does, and
    /// reaches as far past them. The first read finds the bounds of each glyph that the style has
    /// not measured.
    package var horizontalInkExtent: ClosedRange<CGFloat>? { ink.extent }

    /// The sizes of the largest ink among the glyphs that ``glyphRuns(lines:)`` draws for all
    /// lines, or `nil` until the block measures its ink.
    ///
    /// The first read of ``horizontalInkExtent`` or ``drawingBounds`` measures the ink.
    package var largestGlyphInk: LargestGlyphInk? { measuredInk?.largestGlyphs }

    /// What ``measureInk()`` finds.
    ///
    /// The extent is measured from the left edge of the block, and the reach from the origin of a
    /// glyph.
    private typealias Ink = (
        extent: ClosedRange<CGFloat>?,
        largestGlyphs: LargestGlyphInk,
        glyphReach: ClosedRange<CGFloat>
    )

    private var measuredInk: Ink?

    private var ink: Ink {
        if let measuredInk {
            return measuredInk
        }
        let ink = measureInk()
        measuredInk = ink
        return ink
    }

    /// The rectangle that ``draw(lines:in:for:)`` may paint, in the block's coordinates.
    ///
    /// It spans ``contentWidth`` and ``horizontalInkExtent`` across, and the height and the ink of
    /// every line down, out to whole points.
    package private(set) lazy var drawingBounds = measureDrawingBounds()

    /// The grapheme clusters of the lines that ``clusters(ofLine:)`` has read, by the index of the
    /// line, or `nil` except while the layout prepares what it draws or finds the frames of ranges.
    private var preparedClusters: [Int: [CoreDisplayList.GraphemeEdges]]?

    /// How many times the layout has read the grapheme clusters of a line from the core.
    ///
    /// Each read walks the whole line. So the layout reads each line at most once while it prepares
    /// what it draws or finds the frames of several ranges, however many spans the line holds, and
    /// one line for each hit test.
    package private(set) var clusterReadCount = 0

    /// The places between the grapheme clusters of ``text`` that the core keeps whole.
    private lazy var clusterBoundaries = GraphemeClusterBoundaries(of: text)

    /// Measures what drawing the block first reads, so that the first draw on the main thread
    /// does not.
    ///
    /// It settles ``isDrawableFromRuns``, ``horizontalInkExtent`` and ``drawingBounds``, which
    /// find the bounds of every glyph. It also places the underlines at 1, 2 and 3 pixels per
    /// point, which walks the outlines of the glyphs that they break around. Call it where the
    /// block is laid out, off the main thread.
    package func prepareForDrawing() {
        _ = isDrawableFromRuns
        _ = drawingBounds
        var inkExtents = TextDecorations.InkExtents()
        var rectangleCount = 0
        for index in lineDecorations.indices {
            blockDrawing.lineDecorations[index]?.prepareUnderlines(using: &inkExtents)
            rectangleCount += lineDecorations[index]?.preparedRectangleCount ?? 0
        }
        retainedBytes =
            estimateRetainedBytes() + MemoryLayout<TextRectangle>.stride * rectangleCount
    }

    /// The most in points that the ink of a line may reach into the ink of the lines above it
    /// before the line grows, which is the tolerance that the core uses inside a paragraph.
    package static let inkTolerance: CGFloat = 1.0 / 64.0

    private let style: LayoutStyle

    /// What the block draws, which the layout fills in while it lays out and a strip reads later on
    /// another thread.
    private var blockDrawing = BlockDrawing()

    private var paragraphs: [BlockDrawing.Paragraph] { blockDrawing.paragraphs }
    private var lineParts: [[BlockDrawing.LinePart]] { blockDrawing.lineParts }
    private var placements: [BlockDrawing.LinePlacement] { blockDrawing.placements }
    private var instanceFonts: [UInt16: UIFont] { blockDrawing.instanceFonts }
    private var textColors: [(end: Int, color: UIColor)] { blockDrawing.textColors }
    private var lineBackgrounds: [[TextRectangle]] { blockDrawing.lineBackgrounds }
    private var lineDecorations: [TextDecorations?] { blockDrawing.lineDecorations }
    private var formulaRules: [Int: [FormulaRule]] { blockDrawing.formulaRules }
    private var shapes: BlockShapes { blockDrawing.shapes }

    /// The font of the text up to each UTF-16 offset of ``text``, in the order of the text.
    private var textFonts: [(end: Int, font: UIFont)] = []

    /// The heights that the rectangles of each line span, as ``paintedExtent(ofLine:)`` gives
    /// them, or no entries when no line paints any.
    private var paintedExtents: [ClosedRange<CGFloat>?] = []

    /// The rules that draw thematic breaks, by the index of the line.
    private var thematicBreakRules: [Int: TextRectangle] = [:]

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

    /// Lays out a block.
    ///
    /// - Parameters:
    ///   - block: The block. Its ranges count UTF-16 code units of `source`.
    ///   - source: The reply's source as UTF-16 code units.
    ///   - style: The fonts, colors and spacing of the block.
    ///   - width: The width in points that the text wraps at. A width of 0 or less sets no
    ///     limit, as it does for TextKit 2.
    ///   - fonts: The font state that the core lays out the paragraphs with. The layout keeps the
    ///     fonts that it draws with, and not the state.
    ///   - children: The positions among the root's children to lay out, as ``LayoutUnits`` splits
    ///     them, or `nil` for the whole block.
    ///   - cuts: What the block lacks of the lists, items and quotes that a card splits.
    ///   - inset: The space in points between the left edge of the reply and a code block's card.
    ///   - codeColors: The colors of the lines of a code block. Only a code block at the root
    ///     shows them.
    ///   - firstCodeLine: The index in the whole code block of the first line to lay out.
    ///   - sourceFormulas: The formulas that show their source without the core reading them, by
    ///     the offsets of their opening delimiters in the reply's source.
    ///   - wrapsLines: Whether lines wrap at `width`. The lines of a code block at the root never
    ///     do.
    ///   - imageRenderer: The renderer that gives the box of each image its size, or `nil` to show
    ///     the alternative text of every image.
    ///   - simplification: What the block gives up of its look.
    /// - Throws: ``CoreFontState/Failure`` if the core refuses a font or a paragraph.
    package init(
        block: PatchBlock,
        source: SourceSpan,
        style: LayoutStyle,
        width: CGFloat,
        fonts: CoreFontState,
        children: UnitChildren? = nil,
        cuts: UnitCuts = UnitCuts(),
        inset: CGFloat = 0,
        codeColors: CodeColors = CodeColors(),
        firstCodeLine: Int = 0,
        sourceFormulas: Set<UInt32> = [],
        wrapsLines: Bool = true,
        imageRenderer: ImageRenderer? = nil,
        simplification: Simplification = .none
    ) throws(CoreFontState.Failure) {
        let style = simplification == .none ? style : style.withSystemFonts()
        self.width = width
        self.style = style
        self.simplification = simplification
        let kind = block.records.first?.kind
        rootKind = kind
        self.wrapsLines = wrapsLines && kind != .code
        if kind == .code {
            wrappingWidth = BlockLayout.maximumUnwrappedWidth
        } else {
            wrappingWidth = wrapsLines && width > 0 ? width : .infinity
        }
        trailingPadding =
            switch kind {
            case .code: style.codeBlockPadding.right
            case .math: style.mathBlockPadding.right
            default: 0
            }
        let blockText = BlockText(
            block: block,
            source: source,
            style: style,
            width: width,
            children: children,
            cuts: cuts,
            inset: inset,
            codeColors: codeColors,
            firstCodeLine: firstCodeLine,
            fonts: fonts,
            gutterFonts: fonts,
            imageRenderer: simplification == .none ? imageRenderer : nil
        )
        let string = blockText.string
        if simplification == .plainText {
            string.removeAttribute(
                .paragraphStyle,
                range: NSRange(location: 0, length: string.length)
            )
        }
        text = string.string
        thematicBreakParagraphs = blockText.thematicBreakParagraphs
        tasks = blockText.taskBoxes
        headings = blockText.headings
        listItemStarts = blockText.listItemStarts
        quotedText = blockText.quotedText
        textLength = string.length
        let splitGlyphs = try layOutParagraphs(
            of: blockText,
            sourceFormulas: sourceFormulas,
            fonts: fonts
        )
        measure()
        leadingSpacing = blockText.leadingSpacing + (paragraphs.isEmpty ? 0 : firstLineSpacing)
        prepareDrawing(of: blockText, splitGlyphs: splitGlyphs, fonts: fonts)
    }

    /// Creates a layout without text, lines or height.
    ///
    /// - Parameters:
    ///   - width: The width in points of the area that the block fills.
    ///   - style: The fonts, colors and spacing of the block.
    package init(emptyWithWidth width: CGFloat, style: LayoutStyle) {
        self.width = width
        self.style = style
        simplification = .plainText
        rootKind = nil
        wrapsLines = true
        wrappingWidth = width > 0 ? width : .infinity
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

    private let simplification: Simplification

    /// Whether the block gave up part of its look, as ``Simplification`` describes.
    package var isSimplified: Bool { simplification != .none }

    /// The kind of the block at the root of the reply that the text comes from.
    private let rootKind: RecordKind?

    /// The space in points to the right of lines that do not wrap and of a wide display formula.
    private let trailingPadding: CGFloat

    /// The width in points that the core wraps lines at.
    ///
    /// It has no end when the lines of a table cell do not wrap, because right-to-left text then
    /// starts at the left edge instead of the right one.
    private let wrappingWidth: CGFloat

    private var firstLineSpacing: CGFloat = 0
    private var lastParagraphSpacing: CGFloat = 0
    private var lineSpacings: [CGFloat] = []

    /// The lowest bottom of ``heights(ofLine:)`` up to each line, which grows with the index even
    /// where the short line after a lone U+2028 ends above the line before it.
    private var heightsReach: [CGFloat] = []

    /// The highest top of ``heights(ofLine:)`` from each line on, which grows with the index even
    /// where a line starts above the line before it.
    private var heightsFloor: [CGFloat] = []

    /// The heights that each line holds, as ``offset(closestTo:)`` describes.
    private var heldHeights: [Range<CGFloat>] = []

    /// The heights that each line draws over, from ``top(ofLines:)`` to ``bottom(ofLines:)`` of
    /// the line alone.
    private var lineDrawingHeights = LineDrawingHeights(tops: [], bottoms: [])

    /// Returns whether a UTF-16 code unit ends a paragraph, as it does for TextKit 2.
    ///
    /// The block's text separates paragraphs with line feeds. A line of a code block or of raw
    /// HTML can also hold U+2029, the paragraph separator. Other line breaks inside a paragraph
    /// are U+2028, which does not end it.
    private static func endsParagraph(_ unit: unichar) -> Bool {
        unit == 0x0A || unit == 0x2029
    }

    /// The most tabs that the core places on one line, as ``CoreFontState/ParagraphStyle/tabStops``
    /// states.
    private static let maximumTabsOnLine = 256

    /// The most times that a paragraph looks for ligatures to divide, which bounds the work for a
    /// paragraph where each one divided joins letters in another.
    private static let maximumDivisionPasses = 4

    /// Returns whether a UTF-16 code unit ends a line, so that a paragraph that holds nothing but
    /// it is empty to TextKit 2.
    ///
    /// These are the characters after which the core adds an empty line at the end of its text,
    /// which leaves out U+000B.
    private static func endsLine(_ unit: unichar) -> Bool {
        switch unit {
        case 0x0A, 0x0C, 0x0D, 0x85, 0x2028, 0x2029: true
        default: false
        }
    }

    /// The most UTF-16 code units of a paragraph that several lines of code share.
    private static let longestSharedParagraph = 4_096

    /// Returns the UTF-16 ranges of the paragraphs of ``text``, each with the separator that ends
    /// it.
    ///
    /// Text that ends with a separator has no paragraph after it, because the core gives the empty
    /// line that TextKit 2 shows there. Empty text has no paragraphs.
    ///
    /// The lines of a code block at the root share paragraphs. They all have one style, one
    /// direction and no space between them, so the core places them alike either way, and one text
    /// for 32 lines takes about 600 bytes a line less than a text for each. A shared paragraph
    /// holds at most ``longestSharedParagraph`` code units, not counting empty lines at its end,
    /// because the core holds the glyphs of a whole text at once while it lays it out. A longer
    /// line has a paragraph of its own.
    private func paragraphRanges() -> [NSRange] {
        let characters = text as NSString
        var ranges: [NSRange] = []
        var start = 0
        func addLine(endingAt end: Int) {
            let length = end - start
            let isEmpty = Self.endsParagraph(characters.character(at: start))
            if rootKind == .code, let last = ranges.last,
                isEmpty || last.length + length <= Self.longestSharedParagraph
            {
                ranges[ranges.count - 1].length += length
            } else {
                ranges.append(NSRange(location: start, length: length))
            }
            start = end
        }
        for offset in 0..<textLength where Self.endsParagraph(characters.character(at: offset)) {
            addLine(endingAt: offset + 1)
        }
        if start < textLength {
            addLine(endingAt: textLength)
        }
        return ranges
    }

    /// Lays out each paragraph with the core and records where it starts.
    ///
    /// Each run of the core's text takes one font, whatever colors the text has, so that a change
    /// of color alone keeps the kerning and the ligatures across it. Only a ligature that Core Text
    /// splits at the change ends a run there.
    ///
    /// The core gets each paragraph with its separator, so that a line break right before the
    /// separator takes a whole line, as it does in TextKit 2. After a separator that ends its text,
    /// the core adds the empty line that TextKit 2 shows after the last paragraph, which only the
    /// last paragraph keeps. TextKit 2 gives that line a paragraph of its own, so it lies below
    /// the paragraph spacing, except after a paragraph that holds only its separator, where the
    /// core places it as TextKit 2 does.
    ///
    /// TextKit 2 starts an empty paragraph after another at the bottom of the line above, and puts
    /// the line spacing that would lie above it at the bottom of its line instead. A paragraph is
    /// empty when it holds nothing but one character that ends a line. The core places such a
    /// paragraph so only when it sees the paragraph before, so the layout does it here.
    ///
    /// Dividing one ligature can join letters in another, as in `Schif[f](https://example.com)fahrt`
    /// or where the line breaks move. A paragraph with a ligature to divide therefore also lays out
    /// without wrapping, which shows most of them at once, and the layout looks again until it
    /// finds no other or has looked ``maximumDivisionPasses`` times.
    ///
    /// - Parameters:
    ///   - blockText: The block's text.
    ///   - sourceFormulas: The formulas that show their source, as the initializer takes them.
    ///   - fonts: The font state that the core lays out the paragraphs with.
    /// - Returns: The glyphs whose characters differ in style, by the UTF-16 offsets in ``text``
    ///   where the style changes inside them.
    /// - Throws: ``CoreFontState/Failure`` if the core refuses the text or a font.
    private func layOutParagraphs(
        of blockText: BlockText,
        sourceFormulas: Set<UInt32>,
        fonts: CoreFontState
    ) throws(CoreFontState.Failure) -> [Int: SplitGlyph] {
        let string = blockText.string
        let styleChanges = Self.styleChanges(in: string)
        var allSplitGlyphs: [Int: SplitGlyph] = [:]
        var formulas = blockText.formulas[...]
        var attachments = blockText.attachments[...]
        let characters = text as NSString
        var previousBottom: CGFloat = 0
        var previousSpacing: CGFloat = 0
        let ranges = paragraphRanges()
        for (rangeIndex, range) in ranges.enumerated() {
            let start = range.location
            let paragraphStyle =
                string.attribute(.paragraphStyle, at: start, effectiveRange: nil)
                as? NSParagraphStyle ?? NSParagraphStyle.default
            let paragraphFormulas = formulas.prefix { $0.range.location < NSMaxRange(range) }
            formulas = formulas.dropFirst(paragraphFormulas.count)
            let paragraphAttachments = attachments.prefix { $0.location < NSMaxRange(range) }
            attachments = attachments.dropFirst(paragraphAttachments.count)
            var paragraphText = coreText(of: range, in: characters, formulas: paragraphFormulas)
            var coreStyle = Self.coreStyle(of: paragraphStyle, width: wrappingWidth)
            let coreAttachments = Self.coreAttachments(
                paragraphAttachments,
                in: paragraphText,
                of: range
            )
            var shownAsSource = sourceFormulas
            let (runs, coreFormulas, firstDisplayList) = try layOut(
                range,
                of: string,
                text: &paragraphText,
                style: coreStyle,
                formulas: paragraphFormulas,
                attachments: coreAttachments,
                shownAsSource: &shownAsSource,
                fonts: fonts
            )
            var divisions: Set<Int> = []
            func laidOut(
                in style: CoreFontState.ParagraphStyle
            ) throws(CoreFontState.Failure) -> CoreDisplayList {
                try fonts.displayList(
                    for: paragraphText,
                    runs: Self.divide(
                        runs,
                        at: divisions.map { $0 - start }.sorted(),
                        of: paragraphText
                    ),
                    style: style,
                    formulas: coreFormulas,
                    attachments: coreAttachments
                )
            }
            var displayList = firstDisplayList
            if Self.writingDirection(of: displayList) == .rightToLeft,
                paragraphStyle.baseWritingDirection == .natural,
                paragraphStyle.firstLineHeadIndent != 0 || paragraphStyle.headIndent != 0
                    || paragraphStyle.tailIndent != 0
            {
                coreStyle = Self.coreStyle(
                    of: blockText.rightToLeftStyle(of: paragraphStyle),
                    width: coreStyle.width
                )
                displayList = try laidOut(in: coreStyle)
            }
            var splitGlyphs = splitGlyphs(in: displayList, from: start, by: styleChanges)
            var unwrappedStyle = coreStyle
            unwrappedStyle.width = .infinity
            for _ in 0..<Self.maximumDivisionPasses {
                let found = self.divisions(of: splitGlyphs, in: string, fonts: fonts)
                guard !found.isSubset(of: divisions) else {
                    break
                }
                divisions.formUnion(found)
                let unwrapped = self.splitGlyphs(
                    in: try laidOut(in: unwrappedStyle),
                    from: start,
                    by: styleChanges
                )
                divisions.formUnion(self.divisions(of: unwrapped, in: string, fonts: fonts))
                displayList = try laidOut(in: coreStyle)
                splitGlyphs = self.splitGlyphs(in: displayList, from: start, by: styleChanges)
            }
            allSplitGlyphs.merge(splitGlyphs) { _, glyph in glyph }
            for formula in paragraphFormulas {
                let showsSource = coreFormulas == nil || shownAsSource.contains(formula.identity)
                if showsSource, !formula.isClosed {
                    openFormulasShownAsSource.append(formula.identity)
                }
                self.formulas.append(
                    LaidOutFormula(
                        range: formula.range.lowerBound..<formula.range.upperBound,
                        opening: formula.delimiters.opening,
                        closing: formula.delimiters.closing,
                        isDisplay: formula.isDisplay,
                        isIsolated: formula.isIsolated,
                        isClosed: formula.isClosed,
                        showsSource: showsSource
                    )
                )
            }
            let isFirst = paragraphs.isEmpty
            let isEmpty =
                !isFirst && range.length == 1 && Self.endsLine(characters.character(at: start))
            let spacingInFirstLine = isEmpty ? paragraphStyle.lineSpacing : 0
            let top =
                isFirst
                ? 0
                : previousBottom + previousSpacing + paragraphStyle.paragraphSpacingBefore
                    + paragraphStyle.lineSpacing - spacingInFirstLine
            if isFirst {
                firstLineSpacing = paragraphStyle.lineSpacing
            }
            let index = paragraphs.count
            blockDrawing.paragraphs.append(
                BlockDrawing.Paragraph(
                    displayList: displayList,
                    source: index,
                    start: start,
                    length: range.length,
                    top: top,
                    spacingInFirstLine: spacingInFirstLine
                )
            )
            var lastBottom = top
            let isLast = rangeIndex == ranges.count - 1
            let endsWithSeparator = Self.endsParagraph(
                characters.character(at: NSMaxRange(range) - 1)
            )
            let lastGroup = displayList.lineGroups.count - 1
            for (groupIndex, group) in displayList.lineGroups.enumerated() {
                for lineIndex in 0..<group.lineCount {
                    let line = group.line(at: lineIndex)
                    var part = BlockDrawing.LinePart(
                        paragraph: index,
                        group: groupIndex,
                        line: lineIndex
                    )
                    if endsWithSeparator, groupIndex == lastGroup, lineIndex == group.lineCount - 1,
                        line.textRange.isEmpty
                    {
                        guard isLast else {
                            continue
                        }
                        if range.length > 1 {
                            part.paragraph = paragraphs.count
                            blockDrawing.paragraphs.append(
                                BlockDrawing.Paragraph(
                                    displayList: displayList,
                                    source: index,
                                    start: start,
                                    length: range.length,
                                    top: top + paragraphStyle.paragraphSpacing
                                        + paragraphStyle.paragraphSpacingBefore,
                                    spacingInFirstLine: 0
                                )
                            )
                            lineSpacings[lineSpacings.count - 1] =
                                paragraphStyle.lineSpacing + paragraphStyle.paragraphSpacing
                        }
                    }
                    if lineIndex == 0, group.continuesFromPrevious, !lineParts.isEmpty {
                        blockDrawing.lineParts[lineParts.count - 1].append(part)
                    } else {
                        blockDrawing.lineParts.append([part])
                        lineSpacings.append(paragraphStyle.lineSpacing)
                    }
                    lastBottom = top + CGFloat(line.top) + CGFloat(line.height)
                    if groupIndex == 0, lineIndex == 0 {
                        lastBottom += spacingInFirstLine
                    }
                }
            }
            if !lineSpacings.isEmpty {
                lineSpacings[lineSpacings.count - 1] =
                    paragraphStyle.lineSpacing + paragraphStyle.paragraphSpacing
            }
            previousBottom = lastBottom
            previousSpacing = paragraphStyle.paragraphSpacing
            lastParagraphSpacing = paragraphStyle.paragraphSpacing
        }
        return allSplitGlyphs
    }

    /// Returns a paragraph's text as the core takes it, which has as many UTF-16 code units.
    ///
    /// A formula has a line feed for each U+2028, because TeX reads a line feed as the end of a
    /// line. A space takes the place of a vertical tab, where the core would end a line, and of
    /// each tab past ``maximumTabsOnLine``. In ``Simplification/plainText``, a question mark takes
    /// the place of a character that starts outside ASCII. U+200D takes the place of each code unit
    /// after the first of a character, so that the core keeps the character whole.
    private func coreText(
        of paragraph: NSRange,
        in characters: NSString,
        formulas: ArraySlice<FormulaSpan>
    ) -> String {
        let text = characters.substring(with: paragraph)
        var formulas = formulas
        var tabCount = 0
        var replacements: [(offset: Int, character: String)] = []
        for (offset, unit) in text.utf16.enumerated() {
            if Self.endsParagraph(unit) {
                tabCount = 0
            } else if unit == 0x09 {
                tabCount += 1
            }
            if unit == 0x2028 {
                let position = paragraph.location + offset
                formulas = formulas.drop { $0.range.upperBound <= position }
            }
            if unit == 0x0B || tabCount > Self.maximumTabsOnLine && unit == 0x09 {
                replacements.append((offset, " "))
            } else if unit == 0x2028, let formula = formulas.first,
                formula.range.contains(paragraph.location + offset)
            {
                replacements.append((offset, "\n"))
            } else if simplification == .plainText {
                if Self.endsLine(unit) {
                    replacements.append((offset, "\n"))
                } else if !clusterBoundaries.contains(paragraph.location + offset) {
                    replacements.append((offset, "\u{200D}"))
                } else if unit < 0x20 || unit > 0x7E, unit != 0x09 {
                    replacements.append((offset, "?"))
                }
            }
        }
        guard !replacements.isEmpty else {
            return text
        }
        let replaced = NSMutableString(string: text)
        for (offset, character) in replacements {
            replaced.replaceCharacters(in: NSRange(location: offset, length: 1), with: character)
        }
        return replaced as String
    }

    /// Lays out a paragraph, and again with the font of source text for the formulas that the core
    /// could not typeset.
    ///
    /// The font of a formula's text gives its line a height, so a typeset formula has the font of
    /// the text around it.
    ///
    /// - Parameters:
    ///   - paragraph: The UTF-16 range of the paragraph in `string`.
    ///   - string: The block's text, which changes only in the fonts of formulas.
    ///   - text: The text of the paragraph as the core takes it. When a display formula beside a
    ///     marker shows its source, the text gets its U+2028 back, so that the lines after the first
    ///     start where the item's text does.
    ///   - coreStyle: The style of the paragraph.
    ///   - formulas: The formulas of the paragraph.
    ///   - attachments: The attachments of the paragraph.
    ///   - shownAsSource: The formulas that show their source, which takes in those of the
    ///     paragraph that the core could not typeset.
    ///   - fonts: The font state that the core lays out the paragraph with.
    /// - Returns: The runs and the formulas of the paragraph, and the display list of them.
    /// - Throws: ``CoreFontState/Failure`` if the core refuses the text or a font.
    private func layOut(
        _ paragraph: NSRange,
        of string: NSMutableAttributedString,
        text: inout String,
        style coreStyle: CoreFontState.ParagraphStyle,
        formulas: ArraySlice<FormulaSpan>,
        attachments: [CoreFontState.Attachment],
        shownAsSource: inout Set<UInt32>,
        fonts: CoreFontState
    ) throws(CoreFontState.Failure) -> (
        [CoreFontState.StyleRun], CoreFontState.Formulas?, CoreDisplayList
    ) {
        while true {
            if let formula = formulas.first, formula.isDisplay, formula.isIsolated,
                isSimplified || shownAsSource.contains(formula.identity)
            {
                text = coreText(of: paragraph, in: string.mutableString, formulas: [])
            }
            let coreFormulas = try coreFormulas(
                formulas,
                in: text,
                of: paragraph,
                sourceFormulas: shownAsSource,
                fonts: fonts
            )
            for formula in formulas
            where coreFormulas == nil || shownAsSource.contains(formula.identity) {
                string.addAttribute(
                    .font,
                    value: formula.sourceFont,
                    range: formula.isIsolated ? formula.range : paragraph
                )
            }
            let runs = try styleRuns(of: paragraph, in: string, text: text, fonts: fonts)
            let displayList = try fonts.displayList(
                for: text,
                runs: runs,
                style: coreStyle,
                formulas: coreFormulas,
                attachments: attachments
            )
            let failed =
                coreFormulas == nil
                ? []
                : try displayList.formulasShownAsSource().filter { !shownAsSource.contains($0) }
            guard !failed.isEmpty else {
                return (runs, coreFormulas, displayList)
            }
            shownAsSource.formUnion(failed)
        }
    }

    /// Returns the runs of a paragraph that each have one font, by its index in a font state.
    private func styleRuns(
        of paragraph: NSRange,
        in string: NSAttributedString,
        text: String,
        fonts: CoreFontState
    ) throws(CoreFontState.Failure) -> [CoreFontState.StyleRun] {
        var fontRuns: [(font: UIFont, end: Int)] = []
        string.enumerateAttribute(.font, in: paragraph) { font, runRange, _ in
            fontRuns.append(
                (
                    font as? UIFont ?? style.body.font,
                    runRange.location + runRange.length - paragraph.location
                )
            )
        }
        var runs: [CoreFontState.StyleRun] = []
        var utf8Offset = 0
        var utf16Offset = 0
        var scalars = text.unicodeScalars.makeIterator()
        for run in fontRuns {
            let runStart = utf8Offset
            while utf16Offset < run.end, let scalar = scalars.next() {
                utf16Offset += scalar.utf16.count
                utf8Offset += scalar.utf8.count
            }
            runs.append(
                CoreFontState.StyleRun(
                    range: runStart..<utf8Offset,
                    fontInstance: try fonts.instance(of: run.font),
                    textStyle: 0
                )
            )
        }
        return runs
    }

    /// Divides the runs of a paragraph at some offsets, so that no ligature joins the letters
    /// around one.
    ///
    /// The core shapes two runs of one font apart when their text styles differ, so the text takes
    /// another style after each offset. An offset can also lie between two runs, whose letters a
    /// fallback font can join.
    ///
    /// - Parameters:
    ///   - runs: The runs, in order.
    ///   - offsets: UTF-16 offsets in `text` between two grapheme clusters, in order.
    ///   - text: The paragraph's text.
    /// - Returns: The parts of the runs, in order, which cover the same text.
    private static func divide(
        _ runs: [CoreFontState.StyleRun],
        at offsets: [Int],
        of text: String
    ) -> [CoreFontState.StyleRun] {
        var index = text.startIndex
        var length = 0
        var ends = offsets.map { offset in
            let next = String.Index(utf16Offset: offset, in: text)
            length += text.utf8.distance(from: index, to: next)
            index = next
            return length
        }[...]
        var parts: [CoreFontState.StyleRun] = []
        var textStyle: UInt16 = 0
        for run in runs {
            var start = run.range.lowerBound
            func add(upTo end: Int) {
                if start < end {
                    parts.append(
                        CoreFontState.StyleRun(
                            range: start..<end,
                            fontInstance: run.fontInstance,
                            textStyle: textStyle
                        )
                    )
                }
                start = end
            }
            while let end = ends.first, end < run.range.upperBound {
                ends.removeFirst()
                add(upTo: end)
                textStyle = 1 - textStyle
            }
            add(upTo: run.range.upperBound)
        }
        return parts
    }

    /// Returns the attachments of a paragraph as the core takes them.
    ///
    /// - Parameters:
    ///   - spans: The paragraph's attachments.
    ///   - text: The paragraph's text with the separator that ends it.
    ///   - paragraph: The UTF-16 range of the paragraph in the block's text.
    /// - Returns: The attachments, with their places in the paragraph's UTF-8 text.
    private static func coreAttachments(
        _ spans: ArraySlice<AttachmentSpan>,
        in text: String,
        of paragraph: NSRange
    ) -> [CoreFontState.Attachment] {
        var index = text.startIndex
        var offset = 0
        return spans.map { span in
            let next = String.Index(utf16Offset: span.location - paragraph.location, in: text)
            offset += text.utf8.distance(from: index, to: next)
            index = next
            return CoreFontState.Attachment(
                offset: offset,
                identity: span.identity,
                width: span.size.width,
                height: span.size.height - span.depth,
                depth: span.depth
            )
        }
    }

    /// Returns the formulas of a paragraph as the core takes them.
    ///
    /// The formulas of a paragraph share the fonts of the first one, because they lie in text of
    /// one style.
    ///
    /// - Parameters:
    ///   - spans: The paragraph's formulas.
    ///   - text: The paragraph's text with the separator that ends it.
    ///   - paragraph: The UTF-16 range of the paragraph in the block's text.
    ///   - sourceFormulas: The formulas that show their source, as the initializer takes them.
    ///   - fonts: The font state that the core lays out the paragraph with.
    /// - Returns: The formulas, or `nil` for a paragraph without formulas, in a simplified layout
    ///   and when the system has no math font.
    /// - Throws: ``CoreFontState/Failure`` if the core refuses a font.
    private func coreFormulas(
        _ spans: ArraySlice<FormulaSpan>,
        in text: String,
        of paragraph: NSRange,
        sourceFormulas: Set<UInt32>,
        fonts: CoreFontState
    ) throws(CoreFontState.Failure) -> CoreFontState.Formulas? {
        guard simplification == .none, let first = spans.first,
            let faces = style.formulaFonts.faces(beside: first.font, of: style.faces)
        else {
            return nil
        }
        var formulas: [CoreFontState.Formula] = []
        var index = text.startIndex
        var length = 0
        func utf8Offset(of offset: Int) -> Int {
            let next = String.Index(utf16Offset: offset, in: text)
            length += text.utf8.distance(from: index, to: next)
            index = next
            return length
        }
        for span in spans {
            let start = utf8Offset(of: span.range.lowerBound - paragraph.lowerBound)
            formulas.append(
                CoreFontState.Formula(
                    range: start..<utf8Offset(of: span.range.upperBound - paragraph.lowerBound),
                    identity: span.identity,
                    isClosed: span.isClosed,
                    isDisplay: span.isDisplay,
                    showsSource: sourceFormulas.contains(span.identity)
                )
            )
        }
        return CoreFontState.Formulas(
            formulas: formulas,
            mathFont: try fonts.instance(of: faces.math),
            textFonts: CoreFontState.FormulaTextFonts(
                regular: try fonts.instance(of: faces.regular),
                bold: try fonts.instance(of: faces.bold),
                italic: try fonts.instance(of: faces.italic),
                boldItalic: try fonts.instance(of: faces.boldItalic),
                sansSerif: try fonts.instance(of: faces.sansSerif),
                monospace: try fonts.instance(of: faces.monospaced)
            ),
            textStyle: 0,
            errorTextStyle: 0,
            ruleColorRole: 0
        )
    }

    /// Returns the core's style for a paragraph style that the block's text holds.
    private static func coreStyle(
        of paragraph: NSParagraphStyle,
        width: CGFloat
    ) -> CoreFontState.ParagraphStyle {
        CoreFontState.ParagraphStyle(
            width: width,
            baseWritingDirection: paragraph.baseWritingDirection,
            firstLineHeadIndent: paragraph.firstLineHeadIndent,
            headIndent: paragraph.headIndent,
            tailIndent: paragraph.tailIndent,
            tabStops: paragraph.tabStops.map { stop in
                CoreFontState.TabStop(location: stop.location, alignment: stop.alignment)
            },
            defaultTabInterval: paragraph.defaultTabInterval,
            minimumLineHeight: paragraph.minimumLineHeight,
            lineSpacing: paragraph.lineSpacing
        )
    }

    /// Returns the direction of a paragraph that the core laid out, from its first line.
    private static func writingDirection(of displayList: CoreDisplayList) -> NSWritingDirection {
        guard let group = displayList.lineGroups.first, group.lineCount > 0 else {
            return .leftToRight
        }
        return group.line(at: 0).writingDirection
    }

    private func line(of part: BlockDrawing.LinePart) -> LineGroup.Line {
        paragraphs[part.paragraph].displayList.lineGroups[part.group].line(at: part.line)
    }

    /// Reads the lines and the height from the core's lines.
    ///
    /// A line of a paragraph grows above its glyphs when its ink would reach into the ink of an
    /// earlier paragraph, as the core grows lines inside a paragraph, and the lines below it move
    /// down by as much. A line also grows where the rectangles that it paints would reach into the
    /// ink of an earlier line, or its ink into the rectangles of one. Those are its backgrounds,
    /// strikethroughs, underlines, task boxes, bullets and thematic breaks, which
    /// ``paintedExtent(ofLine:)`` spans. A line whose ink has no height holds no glyphs and grows
    /// only for its rectangles. What a character draws past its line to join the lines around it
    /// keeps no other line away, as ``LineGroup/Line/clearInkTop`` tells.
    ///
    /// - Parameter painted: The heights that the rectangles of a line span from its baseline, by
    ///   the line's index. A line without an entry paints none.
    private func measure(painted: [Int: ClosedRange<CGFloat>] = [:]) {
        blockDrawing.placements.removeAll()
        var typographic: [(bounds: CGRect, baseline: CGFloat)] = []
        var shift: CGFloat = 0
        var lowestInk = -CGFloat.infinity
        var highestClearInk = CGFloat.infinity
        var lowestClearInk = -CGFloat.infinity
        var lowestClearInkAbove = -CGFloat.infinity
        var lowestBackground = -CGFloat.infinity
        var currentParagraph = -1
        for parts in lineParts {
            if parts[0].paragraph != currentParagraph {
                currentParagraph = parts[0].paragraph
                lowestClearInkAbove = lowestClearInk
            }
            let offset = paragraphs[currentParagraph].top + shift
            var left = CGFloat.infinity
            var right = -CGFloat.infinity
            var inkTop = CGFloat.infinity
            var inkBottom = -CGFloat.infinity
            var clearInkTop = CGFloat.infinity
            var clearInkBottom = -CGFloat.infinity
            var first: LineGroup.Line?
            var textStart = Int.max
            for part in parts {
                let line = line(of: part)
                first = first ?? line
                textStart = min(textStart, line.textRange.lowerBound)
                left = min(left, CGFloat(line.left))
                right = max(right, CGFloat(line.right))
                if line.inkBottom > line.inkTop {
                    inkTop = min(inkTop, offset + CGFloat(line.inkTop))
                    inkBottom = max(inkBottom, offset + CGFloat(line.inkBottom))
                }
                if line.clearInkBottom > line.clearInkTop {
                    clearInkTop = min(clearInkTop, offset + CGFloat(line.clearInkTop))
                    clearInkBottom = max(clearInkBottom, offset + CGFloat(line.clearInkBottom))
                }
            }
            guard let first else {
                continue
            }
            if left > right {
                left = 0
                right = 0
            }
            let background = painted[placements.count].map { extent in
                let baseline = offset + CGFloat(first.baseline)
                return (baseline + extent.lowerBound)...(baseline + extent.upperBound)
            }
            var overlap = max(lowestClearInkAbove - clearInkTop, lowestBackground - inkTop)
            if let background {
                overlap = max(overlap, lowestInk - background.lowerBound)
            }
            var raise: CGFloat = 0
            if overlap > Self.inkTolerance {
                raise = (overlap - Self.inkTolerance).rounded(.up)
            }
            let spacing =
                parts[0].group == 0 && parts[0].line == 0
                ? paragraphs[currentParagraph].spacingInFirstLine : 0
            typographic.append(
                (
                    CGRect(
                        x: left,
                        y: offset + CGFloat(first.top),
                        width: right - left,
                        height: CGFloat(first.height) + raise + spacing
                    ),
                    offset + CGFloat(first.baseline) + raise
                )
            )
            let paragraph = paragraphs[currentParagraph]
            let hasInk = inkBottom > inkTop
            blockDrawing.placements.append(
                BlockDrawing.LinePlacement(
                    paragraph: paragraph.source,
                    coreTop: CGFloat(first.top),
                    glyphOffset: offset + raise,
                    inkTop: hasInk ? inkTop + raise : nil,
                    inkBottom: hasInk ? inkBottom + raise : nil,
                    isRightToLeft: first.writingDirection == .rightToLeft,
                    start: paragraph.start + textStart
                )
            )
            lowestInk = max(lowestInk, inkBottom + raise)
            highestClearInk = min(highestClearInk, clearInkTop + raise)
            lowestClearInk = max(lowestClearInk, clearInkBottom + raise)
            if let background {
                lowestBackground = max(lowestBackground, background.upperBound + raise)
            }
            shift += raise
        }
        lines = typographic.indices.map { index in
            var bounds = typographic[index].bounds
            var bottom = bounds.maxY + lineSpacings[index]
            if index + 1 < typographic.count {
                let nextTop = typographic[index + 1].bounds.minY
                let error = nextTop * Self.positionError
                if bounds.maxY > nextTop + error {
                    bottom = bounds.maxY
                } else if bottom >= nextTop - error {
                    bottom = nextTop
                }
            }
            bounds.size.height = bottom - bounds.minY
            return LaidOutLine(bounds: bounds, baseline: typographic[index].baseline)
        }
        let bottom = lines.map(\.bounds.maxY).max() ?? 0
        let wholeBottom = bottom.rounded(.down)
        height = bottom - wholeBottom <= bottom * Self.positionError ? wholeBottom : wholeBottom + 1
        for index in lines.indices where lines[index].bounds.maxY > height {
            lines[index].bounds.size.height = max(0, height - lines[index].bounds.minY)
        }
        advance = (typographic.map(\.bounds.maxY).max() ?? 0) + lastParagraphSpacing
        if let top = placements.compactMap(\.inkTop).min(),
            let bottom = placements.compactMap(\.inkBottom).max()
        {
            verticalInkExtent = top...bottom
            glyphInkThatStaysClear =
                highestClearInk < lowestClearInk ? highestClearInk...lowestClearInk : nil
        } else if let first = lines.first, let bottom = lines.map(\.bounds.maxY).max() {
            verticalInkExtent = first.bounds.minY...max(first.bounds.minY, bottom)
            glyphInkThatStaysClear = verticalInkExtent
        }
    }

    /// Returns the UTF-16 offset in ``text`` of a line's first character.
    ///
    /// The line groups of a line split over several hold its parts in visual order, so the part
    /// that starts the text can come after the others.
    package func start(ofLine index: Int) -> Int {
        placements[index].start
    }

    /// Returns the UTF-16 range of ``text`` on the lines whose ``heights(ofLine:)`` overlap a band
    /// of heights.
    ///
    /// - Parameter heights: Distances in points from the top of the block.
    /// - Returns: The range from the start of the first line in the band to the end of the last,
    ///   or an empty range when no line overlaps the band. The last line of a paragraph holds the
    ///   separator that ends it.
    package func textRange(onLinesIn heights: Range<CGFloat>) -> Range<Int> {
        let band = lineIndices(in: heights)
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
        let start = paragraphs[placements[line].paragraph].start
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
        let held = heldHeights[line]
        let box = lines[line].bounds
        return held.isEmpty ? box.minY..<max(box.minY, box.maxY) : held
    }

    /// Returns the UTF-16 offset of the first character of a line, or ``textLength`` past the
    /// last line.
    private func start(ofLineOrEnd index: Int) -> Int {
        index < lineParts.count ? start(ofLine: index) : textLength
    }

    /// Reads what the layout draws from the block's text and places it on the lines.
    ///
    /// The core lays out every run of a paragraph in one text style, so the colors, the
    /// backgrounds and the links come from the block's text and the core's geometry.
    private func prepareDrawing(
        of blockText: BlockText,
        splitGlyphs: [Int: SplitGlyph],
        fonts: CoreFontState
    ) {
        preparedClusters = [:]
        defer {
            preparedClusters = nil
        }
        let string = blockText.string
        let characters = string.string as NSString
        let fullRange = NSRange(location: 0, length: string.length)
        string.enumerateAttribute(.foregroundColor, in: fullRange) { value, range, _ in
            blockDrawing.textColors.append((NSMaxRange(range), value as? UIColor ?? .black))
        }
        string.enumerateAttribute(.font, in: fullRange) { value, range, _ in
            textFonts.append((NSMaxRange(range), value as? UIFont ?? style.body.font))
        }
        var backgrounds: [(range: Range<Int>, color: UIColor)] = []
        string.enumerateAttribute(.backgroundColor, in: fullRange) { value, range, _ in
            if let color = value as? UIColor, range.length > 0 {
                backgrounds.append((range.location..<NSMaxRange(range), color))
            }
        }
        let isDecorated =
            !Self.edges(of: .strikethroughStyle, in: string).isEmpty
            || !Self.edges(of: .underlineStyle, in: string).isEmpty
        let decorated =
            isDecorated ? TextDecorations.Spans(in: string, range: 0..<string.length) : nil
        for (index, paragraph) in paragraphs.enumerated() where paragraph.source == index {
            for group in paragraph.displayList.lineGroups {
                for runIndex in 0..<group.runCount {
                    let instance = group.run(at: runIndex).fontInstance
                    if instanceFonts[instance] == nil, let font = fonts.font(at: instance) {
                        blockDrawing.instanceFonts[instance] = font as UIFont
                    }
                }
            }
        }
        func placeRectangles() {
            blockDrawing.lineBackgrounds = placeBackgrounds(backgrounds, characters: characters)
            if let decorated, !decorated.isEmpty {
                blockDrawing.lineDecorations = lines.indices.map {
                    decorations(ofLine: $0, from: decorated, characters: characters)
                }
            }
            blockDrawing.shapes.listMarkers = placeListMarkers(
                blockText.listMarkers,
                characters: characters
            )
            placeThematicBreaks(blockText.thematicBreaks, characters: characters)
        }
        placeRectangles()
        if rectanglesReachIntoInk() {
            var extents: [Int: ClosedRange<CGFloat>] = [:]
            for index in lines.indices {
                if let extent = paintedExtent(ofLine: index) {
                    let baseline = lines[index].baseline
                    extents[index] = (extent.lowerBound - baseline)...(extent.upperBound - baseline)
                }
            }
            measure(painted: extents)
            placeRectangles()
        }
        for index in blockText.formulas.isEmpty ? 0..<0 : lines.indices {
            let rules = findFormulaRules(onLine: index)
            if !rules.isEmpty {
                blockDrawing.formulaRules[index] = rules
            }
        }
        if !blockText.attachments.isEmpty {
            images = placeImages(blockText.attachments)
        }
        placeQuoteRules(blockText.quotes)
        for (index, rule) in thematicBreakRules.sorted(by: { $0.key < $1.key }) {
            blockDrawing.shapes.add(rule, onLines: index...index, of: lines.count)
        }
        paintedExtents = lines.indices.map(paintedExtent(ofLine:))
        let painted = paintedExtents.compactMap(\.self)
        if painted.isEmpty {
            paintedExtents = []
        }
        if let extent = verticalInkExtent,
            let top = (painted.map(\.lowerBound) + shapes.rules.map(\.frame.minY)).min(),
            let bottom = (painted.map(\.upperBound) + shapes.rules.map(\.frame.maxY)).max()
        {
            verticalInkExtent =
                min(extent.lowerBound, top)...max(extent.upperBound, bottom)
        }
        heldHeights = heightsThatLinesHold()
        var reach = -CGFloat.infinity
        heightsReach = lines.indices.map { index in
            reach = max(reach, heights(ofLine: index).upperBound)
            return reach
        }
        var floor = CGFloat.infinity
        heightsFloor = lines.indices.reversed().map { index in
            floor = min(floor, heights(ofLine: index).lowerBound)
            return floor
        }.reversed()
        lineDrawingHeights = LineDrawingHeights(
            tops: lines.indices.map { top(ofLines: $0..<$0 + 1) },
            bottoms: lines.indices.map { bottom(ofLines: $0..<$0 + 1) }
        )
        links = findLinks(in: string, characters: characters, splitGlyphs: splitGlyphs)
        contentWidth = width
        if wrapsLines {
            let wideFormulas =
                blockText.formulas.isEmpty
                ? [] : lines.indices.compactMap { wideFormula(onLine: $0) }
            if rootKind == .math {
                if let formula = wideFormulas.first {
                    contentWidth = max(width, formula.content.upperBound + trailingPadding)
                }
            } else if rootKind != .row {
                blockDrawing.formulaCards = wideFormulas
            }
        } else {
            let limit = BlockLayout.maximumUnwrappedWidth - trailingPadding
            let widestLine =
                lines.indices.map {
                    max(lines[$0].bounds.maxX, min(fullExtent(ofLine: $0), limit))
                }.max() ?? 0
            if widestLine + trailingPadding > width {
                contentWidth = (widestLine + trailingPadding).rounded(.up)
            }
        }
        blockDrawing.storeColors()
        retainedBytes = estimateRetainedBytes()
    }

    /// Returns how far right a line reaches in points from the left of the block, with the
    /// whitespace at its end that its bounds leave out.
    private func fullExtent(ofLine index: Int) -> CGFloat {
        var extent = lines[index].bounds.maxX
        for part in lineParts[index] {
            let group = paragraphs[part.paragraph].displayList.lineGroups[part.group]
            for runIndex in group.line(at: part.line).runIndices {
                let run = group.run(at: runIndex)
                extent = max(extent, CGFloat(run.x + run.advance))
            }
        }
        return extent
    }

    /// Returns the UTF-16 offsets where each stretch of a text with a line style other than none
    /// for a key, such as a strikethrough, starts and ends, or no offsets if the text has none.
    private static func edges(
        of key: NSAttributedString.Key,
        in string: NSAttributedString
    ) -> [Int] {
        var edges: [Int] = []
        string.enumerateAttribute(key, in: NSRange(location: 0, length: string.length)) {
            value,
            range,
            _ in
            if (value as? Int ?? 0) != 0, range.length > 0 {
                edges += [range.location, NSMaxRange(range)]
            }
        }
        return edges
    }

    /// Returns the strikethroughs and underlines of a line, or `nil` if it has none.
    ///
    /// They follow the rules of ``TextDecorations`` over the core's runs. Each part of a
    /// strikethrough or an underline spans the grapheme clusters on the line that hold the
    /// characters of its glyphs, between the edges that ``clusters(ofLine:)`` gives, because a line
    /// group keeps where each glyph sits but not its pen position or its advance. A glyph's
    /// characters run from its cluster to the next cluster of its run, so a part ends after every
    /// character of a ligature. A grapheme cluster whose characters lie in several parts of one
    /// kind belongs to the first of them that holds its first character on the line, so its
    /// strikethrough or underline draws once. A part spans the clusters that belong to it, from the
    /// first to the last, and keeps no width when none do.
    private func decorations(
        ofLine index: Int,
        from decorated: TextDecorations.Spans,
        characters: NSString
    ) -> TextDecorations? {
        let placement = placements[index]
        let lineCharacters = placement.start..<start(ofLineOrEnd: index + 1)
        guard decorated.overlaps(lineCharacters) else {
            return nil
        }
        var runs: [TextDecorations.Run] = []
        var clusterEnds: [Int: Int] = [:]
        var baseline: CGFloat?
        for part in lineParts[index] {
            let paragraph = paragraphs[part.paragraph]
            let group = paragraph.displayList.lineGroups[part.group]
            let line = group.line(at: part.line)
            let lineBaseline = placement.glyphOffset + CGFloat(line.baseline)
            baseline = baseline ?? lineBaseline
            for runIndex in line.runIndices {
                let run = group.run(at: runIndex)
                let textStart = paragraph.start + run.textRange.lowerBound
                let runEnd = paragraph.start + run.textRange.upperBound
                guard decorated.overlaps(textStart..<runEnd),
                    let font = instanceFonts[run.fontInstance]
                else {
                    continue
                }
                let glyphs = run.glyphIndices.enumerated().map { order, glyphIndex in
                    let glyph = group.glyph(at: glyphIndex)
                    let down =
                        run.verticalOffsetIndices.isEmpty
                        ? 0
                        : CGFloat(
                            group.verticalOffset(at: run.verticalOffsetIndices.lowerBound + order)
                        )
                    let x = CGFloat(run.x + glyph.x)
                    return TextDecorations.Glyph(
                        index: textStart + Int(glyph.cluster),
                        id: glyph.id,
                        position: CGPoint(x: x, y: lineBaseline + down),
                        pen: x,
                        advance: 0
                    )
                }
                runs.append(TextDecorations.Run(font: font, glyphs: glyphs))
                let starts = Set(glyphs.map(\.index)).sorted()
                for (position, start) in starts.enumerated() {
                    clusterEnds[start] = position + 1 < starts.count ? starts[position + 1] : runEnd
                }
            }
        }
        guard let baseline else {
            return nil
        }
        return TextDecorations(
            runs: runs,
            baseline: baseline,
            characters: lineCharacters,
            text: characters,
            spans: decorated
        ) { [self] covered, claimed in
            let end = max(covered.upperBound + 1, clusterEnds[covered.upperBound] ?? 0)
            let held = (covered.lowerBound..<end).clamped(to: lineCharacters)
            let textStart = paragraphs[placement.paragraph].start
            let clusters = clusters(ofLine: index)
            var owned: Range<Int>?
            var next = clusters.partitioningIndex {
                textStart + $0.textRange.lowerBound >= held.lowerBound
            }
            while next < clusters.count {
                let cluster = clusters[next].textRange
                let first = textStart + cluster.lowerBound
                guard first < held.upperBound else {
                    break
                }
                if claimed.insert(first).inserted {
                    owned = (owned?.lowerBound ?? first)..<(textStart + cluster.upperBound)
                }
                next += 1
            }
            guard let owned else {
                return nil
            }
            let extents = horizontalExtents(of: owned, onLine: index, characters: characters)
            guard let minX = extents.first?.lowerBound,
                let maxX = extents.map(\.upperBound).max()
            else {
                return nil
            }
            return (minX, maxX - minX)
        }
    }

    /// Places the task boxes and bullets on the characters that hold them.
    private func placeListMarkers(
        _ spans: [ListMarkerSpan],
        characters: NSString
    ) -> [ListMarker] {
        spans.compactMap { marker in
            guard let index = line(containing: marker.range.lowerBound) else {
                return nil
            }
            let extents = horizontalExtents(
                of: marker.range,
                onLine: index,
                characters: characters
            )
            guard let left = extents.first?.lowerBound,
                let right = extents.map(\.upperBound).max()
            else {
                return nil
            }
            return marker.list.marker(
                marker,
                at: left...right,
                baseline: lines[index].baseline,
                line: index,
                isRightToLeft: placements[index].isRightToLeft
            )
        }
    }

    /// Returns the images in the order of the text, at the places that the core gave the pieces of
    /// their boxes.
    private func placeImages(_ spans: [AttachmentSpan]) -> [LaidOutImage] {
        var remaining = spans[...]
        var images: [LaidOutImage] = []
        for index in lines.indices {
            let start = paragraphs[placements[index].paragraph].start
            let placed = pieces(onLine: index).map(\.piece).filter(\.isAttachment)
            for piece in placed.sorted(by: { $0.textRange.lowerBound < $1.textRange.lowerBound }) {
                let offset = start + piece.textRange.lowerBound
                remaining = remaining.drop { $0.location < offset }
                guard let span = remaining.first, span.location == offset else {
                    continue
                }
                let frame = CGRect(
                    x: CGFloat(piece.left),
                    y: lines[index].baseline - CGFloat(piece.height),
                    width: CGFloat(piece.right - piece.left),
                    height: CGFloat(piece.height + piece.depth)
                )
                images.append(
                    LaidOutImage(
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
        var bytes = 1_000 + 2 * textLength + 175 * lines.count + lineDrawingHeights.byteCount
        for (index, paragraph) in paragraphs.enumerated() where paragraph.source == index {
            let groupBytes = paragraph.displayList.lineGroups.reduce(0) { $0 + $1.bytes.count }
            bytes += 1_000 + groupBytes * 3 / 2
        }
        for case let decorations? in lineDecorations {
            bytes += 320 * decorations.segmentCount + 18 * decorations.glyphCount
        }
        bytes += shapes.listMarkers.reduce(0) {
            $0 + MemoryLayout<ListMarker>.stride
                + MemoryLayout<TextRectangle>.stride * $1.rectangles.count
        }
        bytes += MemoryLayout<LaidOutFormula>.stride * formulas.count
        bytes += formulaRules.values.reduce(0) { $0 + 80 * $1.count }
        bytes += MemoryLayout<FormulaCard>.stride * formulaCards.count
        bytes += images.reduce(0) { $0 + $1.retainedBytes }
        bytes += paintedExtents.count * MemoryLayout<ClosedRange<CGFloat>?>.stride
        return links.reduce(bytes) { $0 + 540 + $1.destination.utf8.count }
    }

    /// Returns the index of the line that holds a UTF-16 offset of ``text``.
    private func line(containing offset: Int) -> Int? {
        guard offset >= 0, !placements.isEmpty else {
            return nil
        }
        let next = placements.partitioningIndex { $0.start > offset }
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
        let first = placements.partitioningIndex { $0.paragraph >= paragraph }
        let end = placements.partitioningIndex { $0.paragraph > paragraph }
        guard first < end else {
            return nil
        }
        var low = first + 1
        var high = end
        while low < high {
            let middle = (low + high) / 2
            if placements[middle].coreTop <= y {
                low = middle + 1
            } else {
                high = middle
            }
        }
        return low - 1
    }

    /// Returns the index of the line at a height, or of the nearest line when no line holds it.
    private func lineIndex(around y: CGFloat) -> Int? {
        guard !lines.isEmpty else {
            return nil
        }
        return min(lines.partitioningIndex { $0.bounds.maxY > y }, lines.count - 1)
    }

    /// Returns a run of line indices that holds every line whose ``heights(ofLine:)`` overlap a
    /// band of heights from the top of the block.
    private func lineIndices(in heights: Range<CGFloat>) -> Range<Int> {
        let first = heightsReach.partitioningIndex { $0 > heights.lowerBound }
        let end = heightsFloor.partitioningIndex { $0 >= heights.upperBound }
        return first..<max(first, end)
    }

    /// Returns the band of a line in the coordinates of its paragraph's display list, as wide as
    /// any line can reach.
    private func coreBand(ofLine index: Int) -> CGRect {
        let top = placements[index].coreTop
        let line = line(of: lineParts[index][0])
        let reach: CGFloat = 1_000_000
        return CGRect(
            x: -reach,
            y: top,
            width: 2 * reach,
            height: max(0, CGFloat(line.top) + CGFloat(line.height) - top)
        )
    }

    /// Returns the grapheme clusters of a line, with offsets from the start of the paragraph that
    /// ``BlockDrawing/LinePlacement/paragraph`` names.
    ///
    /// While the layout prepares what it draws or finds the frames of several ranges, it reads the
    /// clusters of each line from the core once, however many spans the line holds.
    private func clusters(ofLine index: Int) -> [CoreDisplayList.GraphemeEdges] {
        if let clusters = preparedClusters?[index] {
            return clusters
        }
        clusterReadCount += 1
        let part = lineParts[index][0]
        let clusters =
            (try? paragraphs[part.paragraph].displayList.graphemeEdges(
                ofLine: part.line,
                inLineGroup: part.group
            )) ?? []
        preparedClusters?[index] = clusters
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
        let start = paragraphs[placements[index].paragraph].start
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
        range.clamped(to: placements[index].start..<start(ofLineOrEnd: index + 1))
    }

    /// Places the backgrounds of the text on the lines.
    ///
    /// A background spans the grapheme clusters that it covers on a line, and reaches from the
    /// ascent of the tallest font on the line above the baseline to the descent of the deepest one
    /// below it, as TextKit draws it. The fonts are those that draw the line's glyphs, because
    /// TextKit counts the font that a character falls back to rather than the one that the text
    /// gives it. A line break's font does not count, and the font that the text gives a character
    /// that draws nothing, such as a right-to-left mark, does.
    private func placeBackgrounds(
        _ backgrounds: [(range: Range<Int>, color: UIColor)],
        characters: NSString
    ) -> [[TextRectangle]] {
        guard !backgrounds.isEmpty else {
            return []
        }
        var placed = Array(repeating: [TextRectangle](), count: lines.count)
        var metrics: [Int: (ascent: CGFloat, descent: CGFloat)] = [:]
        for background in backgrounds {
            guard let indices = lineIndices(holding: background.range) else {
                continue
            }
            for index in indices {
                let extents = horizontalExtents(
                    of: range(background.range, onLine: index),
                    onLine: index,
                    characters: characters
                )
                guard !extents.isEmpty else {
                    continue
                }
                let (ascent, descent) =
                    metrics[index] ?? ascentAndDescent(ofLine: index, characters: characters)
                metrics[index] = (ascent, descent)
                let baseline = lines[index].baseline
                for extent in extents {
                    placed[index].append(
                        TextRectangle(
                            kind: .background,
                            frame: CGRect(
                                x: extent.lowerBound,
                                y: baseline - ascent,
                                width: extent.upperBound - extent.lowerBound,
                                height: ascent + descent
                            ),
                            color: background.color
                        )
                    )
                }
            }
        }
        return placed
    }

    /// Returns whether the rectangles that a line paints reach into the ink of an earlier line, or
    /// the ink of a line into the rectangles of an earlier one, by more than ``inkTolerance``.
    ///
    /// The core keeps the ink of its lines apart but does not know the rectangles, which
    /// ``measure(painted:)`` then counts.
    private func rectanglesReachIntoInk() -> Bool {
        var lowestInk = -CGFloat.infinity
        var lowestRectangle = -CGFloat.infinity
        for index in placements.indices {
            let painted = paintedExtent(ofLine: index)
            if let top = painted?.lowerBound, lowestInk - top > Self.inkTolerance {
                return true
            }
            if let ink = placements[index].inkTop, lowestRectangle - ink > Self.inkTolerance {
                return true
            }
            if let ink = placements[index].inkBottom {
                lowestInk = max(lowestInk, ink)
            }
            if let bottom = painted?.upperBound {
                lowestRectangle = max(lowestRectangle, bottom)
            }
        }
        return false
    }

    /// Returns the heights that the backgrounds, strikethroughs, underlines, task boxes, bullets
    /// and thematic breaks of a line span at the scales that the layout prepares, or `nil` if the
    /// line paints none of them.
    private func paintedExtent(ofLine index: Int) -> ClosedRange<CGFloat>? {
        var frames = index < lineBackgrounds.count ? lineBackgrounds[index].map(\.frame) : []
        frames += shapes.listMarkers[shapes.listMarkerIndices(lines: index..<index + 1)]
            .map(\.frame)
        if let rule = thematicBreakRules[index] {
            frames.append(rule.frame)
        }
        var top = frames.map(\.minY).min() ?? .infinity
        var bottom = frames.map(\.maxY).max() ?? -.infinity
        if index < lineDecorations.count, let extent = lineDecorations[index]?.verticalExtent {
            top = min(top, extent.lowerBound)
            bottom = max(bottom, extent.upperBound)
        }
        return top <= bottom ? top...bottom : nil
    }

    /// Returns the ascent of the tallest font and the descent of the deepest one on a line, as
    /// TextKit sizes a background.
    ///
    /// The fonts are those of the core's runs on the line, apart from runs of line breaks, and
    /// those that the text gives grapheme clusters of default-ignorable characters alone, such as
    /// a right-to-left mark.
    private func ascentAndDescent(
        ofLine index: Int,
        characters: NSString
    ) -> (CGFloat, CGFloat) {
        var ascent: CGFloat = 0
        var descent: CGFloat = 0
        func add(_ font: UIFont) {
            ascent = max(ascent, CTFontGetAscent(font as CTFont))
            descent = max(descent, CTFontGetDescent(font as CTFont))
        }
        let lineRange = range(0..<textLength, onLine: index)
        let holdsOnlyLineBreaks = { (range: Range<Int>) in
            range.allSatisfy { Self.endsLine(characters.character(at: $0)) }
        }
        for part in lineParts[index] {
            let paragraph = paragraphs[part.paragraph]
            let group = paragraph.displayList.lineGroups[part.group]
            let line = group.line(at: part.line)
            var textRuns = IndexSet(integersIn: line.runIndices)
            for pieceIndex in line.pieceIndices {
                textRuns.remove(integersIn: group.piece(at: pieceIndex).runIndices)
            }
            for runIndex in textRuns {
                let run = group.run(at: runIndex)
                let runStart = paragraph.start + run.textRange.lowerBound
                let runEnd = paragraph.start + run.textRange.upperBound
                let runRange = runStart..<runEnd
                if !holdsOnlyLineBreaks(runRange.clamped(to: 0..<textLength)),
                    let font = instanceFonts[run.fontInstance]
                {
                    add(font)
                }
            }
        }
        let lineText = characters.substring(
            with: NSRange(location: lineRange.lowerBound, length: lineRange.count)
        )
        var offset = lineRange.lowerBound
        for cluster in lineText {
            if cluster.unicodeScalars.allSatisfy(\.properties.isDefaultIgnorableCodePoint) {
                add(font(at: offset))
            }
            offset += cluster.utf16.count
        }
        return (ascent, descent)
    }

    /// Returns the font that the block's text gives the character at a UTF-16 offset of ``text``.
    private func font(at offset: Int) -> UIFont {
        let index = textFonts.partitioningIndex { $0.end > offset }
        return index < textFonts.count
            ? textFonts[index].font : textFonts.last?.font ?? style.body.font
    }

    /// Places the rule beside each quote, from the top of its first line to the bottom of its
    /// last, or of the unit when the quote goes on below it, as ``BlockLayout`` places it.
    ///
    /// A quote whose lines change direction gets a rule for each stretch of lines in one
    /// direction, on the side where those lines start.
    private func placeQuoteRules(_ quotes: [QuoteSpan]) {
        for quote in quotes {
            guard
                let indices = lineIndices(
                    holding: quote.range.location..<NSMaxRange(quote.range)
                )
            else {
                continue
            }
            var start = indices.lowerBound
            for end in indices {
                let isRightToLeft = placements[start].isRightToLeft
                guard
                    end == indices.upperBound
                        || placements[end + 1].isRightToLeft != isRightToLeft
                else {
                    continue
                }
                let top = lines[start].bounds.minY
                let bottom =
                    quote.isOpen && end == indices.upperBound ? height : lines[end].bounds.maxY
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

    /// Places the rule that draws each thematic break.
    ///
    /// The ink of other lines keeps clear of these rules, unlike the rules of quotes, so the layout
    /// places them before it measures that ink and again where it moves the lines apart.
    private func placeThematicBreaks(
        _ thematicBreaks: [ThematicBreakSpan],
        characters: NSString
    ) {
        for thematicBreak in thematicBreaks {
            let location = thematicBreak.location
            guard let index = line(containing: location) else {
                continue
            }
            let extents = horizontalExtents(
                of: location..<(location + 1),
                onLine: index,
                characters: characters
            )
            guard let left = extents.first?.lowerBound,
                let right = extents.map(\.upperBound).max()
            else {
                continue
            }
            thematicBreakRules[index] = style.rule(
                of: thematicBreak,
                after: left...right,
                baseline: lines[index].baseline,
                width: width,
                isRightToLeft: placements[index].isRightToLeft
            )
        }
    }

    /// Finds each link's text on the lines.
    ///
    /// A link's frame on a line covers the heights that the line holds. A line that the ink of
    /// other lines covers holds none and gives no frame, because a point there finds the line
    /// whose ink lies there.
    ///
    /// A glyph has the color of its first character. The frame of a link that holds that
    /// character and ends inside the glyph therefore covers the rest of the glyph too, up to the
    /// next link in it.
    private func findLinks(
        in string: NSAttributedString,
        characters: NSString,
        splitGlyphs: [Int: SplitGlyph]
    ) -> [LinkArea] {
        var links: [LinkArea] = []
        string.enumerateAttribute(
            .markdownLinkDestination,
            in: NSRange(location: 0, length: string.length)
        ) { value, range, _ in
            guard let destination = value as? String else {
                return
            }
            let textRange = range.location..<NSMaxRange(range)
            var linkRange = textRange
            if let glyph = splitGlyphs[linkRange.upperBound],
                linkRange.contains(glyph.range.lowerBound)
            {
                let rest = NSRange(linkRange.upperBound..<glyph.range.upperBound)
                var plain = NSRange()
                let next = string.attribute(
                    .markdownLinkDestination,
                    at: rest.location,
                    longestEffectiveRange: &plain,
                    in: rest
                )
                if next == nil {
                    linkRange = linkRange.lowerBound..<NSMaxRange(plain)
                }
            }
            guard let indices = lineIndices(holding: linkRange) else {
                return
            }
            links.append(
                LinkArea(
                    destination: destination,
                    text: copiedText(in: textRange) ?? "",
                    range: textRange,
                    frames: indices.filter { !heldHeights[$0].isEmpty }.flatMap {
                        frames(of: linkRange, onLine: $0, characters: characters)
                    }
                )
            )
        }
        return links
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

    /// Returns the heights that each line holds, as ``offset(closestTo:)`` describes.
    private func heightsThatLinesHold() -> [Range<CGFloat>] {
        var tops = lines.indices.map { index in
            min(lines[index].bounds.minY, placements[index].inkTop ?? lines[index].bounds.minY)
        }
        var bottoms = lines.indices.map { index in
            max(lines[index].bounds.maxY, placements[index].inkBottom ?? lines[index].bounds.maxY)
        }
        var upper: Int?
        for lower in lines.indices {
            guard let lowerInk = placements[lower].inkTop else {
                continue
            }
            if let upper, let upperInk = placements[upper].inkBottom {
                let inkIsApart = upperInk <= lowerInk + Self.inkTolerance
                for index in upper..<lower {
                    bottoms[index] =
                        inkIsApart
                        ? min(bottoms[index], lowerInk)
                        : min(max(lines[index].bounds.maxY, lowerInk), upperInk)
                }
                for index in (upper + 1)...lower {
                    tops[index] =
                        inkIsApart
                        ? max(tops[index], upperInk)
                        : min(max(lines[index].bounds.minY, lowerInk), upperInk)
                }
            }
            upper = lower
        }
        if let first = placements.firstIndex(where: { $0.inkTop != nil }),
            let ink = placements[first].inkTop
        {
            for index in 0..<first {
                bottoms[index] = min(bottoms[index], ink)
            }
        }
        if let last = upper, let ink = placements[last].inkBottom {
            for index in (last + 1)..<lines.count {
                tops[index] = max(tops[index], ink)
            }
        }
        return lines.indices.map { tops[$0]..<max(tops[$0], bottoms[$0]) }
    }

    /// A glyph of the core's runs whose characters differ in style.
    private struct SplitGlyph {
        /// The UTF-16 offsets in ``text`` of the glyph's characters.
        var range: Range<Int>

        /// The index of the glyph's font in the font state.
        var fontInstance: UInt16
    }

    /// Returns the UTF-16 offsets inside a block's text where the style of its letters changes, in
    /// order.
    ///
    /// A change of the font alone gives no offset, because the core shapes text in two fonts apart.
    private static func styleChanges(in string: NSAttributedString) -> [Int] {
        let fullRange = NSRange(location: 0, length: string.length)
        var changes =
            edges(of: .strikethroughStyle, in: string) + edges(of: .underlineStyle, in: string)
        var previousColor: UIColor?
        string.enumerateAttribute(.foregroundColor, in: fullRange) { value, range, _ in
            let color = value as? UIColor ?? .black
            if color != previousColor {
                changes.append(range.location)
            }
            previousColor = color
        }
        for key in [NSAttributedString.Key.markdownLinkDestination, .backgroundColor] {
            string.enumerateAttribute(key, in: fullRange) { value, range, _ in
                if value != nil {
                    changes += [range.location, NSMaxRange(range)]
                }
            }
        }
        return Set(changes).filter { $0 > 0 && $0 < string.length }.sorted()
    }

    /// Finds the glyphs of a paragraph's runs that some changes of style lie inside.
    ///
    /// - Parameters:
    ///   - displayList: The core's layout of the paragraph.
    ///   - paragraph: Where the paragraph starts in ``text``, in UTF-16 code units.
    ///   - changes: The offsets of the changes in ``text``, in order.
    /// - Returns: Each such glyph by the offset inside it.
    private func splitGlyphs(
        in displayList: CoreDisplayList,
        from paragraph: Int,
        by changes: [Int]
    ) -> [Int: SplitGlyph] {
        guard !changes.isEmpty else {
            return [:]
        }
        var glyphs: [Int: SplitGlyph] = [:]
        for group in displayList.lineGroups {
            for runIndex in 0..<group.runCount {
                let run = group.run(at: runIndex)
                let start = paragraph + run.textRange.lowerBound
                let end = paragraph + run.textRange.upperBound
                var next = changes.partitioningIndex { $0 > start }
                guard next < changes.count, changes[next] < end else {
                    continue
                }
                let glyphStarts = run.glyphIndices.map {
                    start + Int(group.glyph(at: $0).cluster)
                }.sorted()
                while next < changes.count, changes[next] < end {
                    let following = glyphStarts.partitioningIndex { $0 > changes[next] }
                    let glyphStart = following > 0 ? glyphStarts[following - 1] : start
                    let glyphEnd = following < glyphStarts.count ? glyphStarts[following] : end
                    if glyphStart < changes[next] {
                        glyphs[changes[next]] = SplitGlyph(
                            range: glyphStart..<glyphEnd,
                            fontInstance: run.fontInstance
                        )
                    }
                    next += 1
                }
            }
        }
        return glyphs
    }

    /// Returns the offsets where the layout divides the glyphs that changes of style lie inside.
    private func divisions(
        of splitGlyphs: [Int: SplitGlyph],
        in string: NSAttributedString,
        fonts: CoreFontState
    ) -> Set<Int> {
        Set(
            splitGlyphs.filter { change, glyph in
                dividesGlyph(glyph, at: change, of: string, fonts: fonts)
            }.keys
        )
    }

    /// The most UTF-16 code units on each side of a glyph that ``dividesGlyph(_:at:of:fonts:)``
    /// shapes with it.
    private static let maximumContext = 16

    /// Returns whether the layout divides a glyph of the core at a change of style inside it.
    ///
    /// It does so where Core Text starts a glyph at the change, because Core Text splits a
    /// ligature there. Core Text shapes the glyph with the letters around it, which an Arabic
    /// ligature can depend on, up to a space or ``maximumContext``. They all take the font that the
    /// core drew the glyph in, because fallback depends on the text before them.
    ///
    /// The core shapes each part without the text around it when the font has a `morx` table, so
    /// the ligature then stays whole if its letters take other forms apart than Core Text gives
    /// them, as joined Arabic letters do.
    private func dividesGlyph(
        _ glyph: SplitGlyph,
        at offset: Int,
        of string: NSAttributedString,
        fonts: CoreFontState
    ) -> Bool {
        guard let font = fonts.font(at: glyph.fontInstance) else {
            return false
        }
        let units = text as NSString
        func isInWord(_ offset: Int) -> Bool {
            units.character(at: offset) != 0x20 && !Self.endsLine(units.character(at: offset))
        }
        var start = glyph.range.lowerBound
        while start > max(0, glyph.range.lowerBound - Self.maximumContext), isInWord(start - 1) {
            start -= 1
        }
        var end = glyph.range.upperBound
        while end < min(textLength, glyph.range.upperBound + Self.maximumContext), isInWord(end) {
            end += 1
        }
        let characters = NSMutableAttributedString(
            attributedString: string.attributedSubstring(from: NSRange(start..<end))
        )
        let length = characters.length
        characters.addAttribute(.font, value: font, range: NSRange(location: 0, length: length))
        let change = offset - start
        let line = Self.shape(characters)
        guard line.indices.contains(change) else {
            return false
        }
        let tag = CTFontTableTag(kCTFontTableMorx)
        guard CTFontCopyTable(font, tag, []) != nil else {
            return true
        }
        let parts = [NSRange(0..<change), NSRange(change..<length)].flatMap {
            Self.shape(characters.attributedSubstring(from: $0)).glyphs
        }
        return parts.sorted() == line.glyphs.sorted()
    }

    /// Returns the glyphs that Core Text gives a text on one line, and the UTF-16 offsets of the
    /// characters that they start at.
    private static func shape(
        _ text: NSAttributedString
    ) -> (glyphs: [CGGlyph], indices: [CFIndex]) {
        let runs = CTLineGetGlyphRuns(CTLineCreateWithAttributedString(text)) as? [CTRun] ?? []
        var glyphs: [CGGlyph] = []
        var indices: [CFIndex] = []
        for run in runs {
            let count = CTRunGetGlyphCount(run)
            var runGlyphs = [CGGlyph](repeating: 0, count: count)
            var runIndices = [CFIndex](repeating: 0, count: count)
            CTRunGetGlyphs(run, CFRange(location: 0, length: 0), &runGlyphs)
            CTRunGetStringIndices(run, CFRange(location: 0, length: 0), &runIndices)
            glyphs += runGlyphs
            indices += runIndices
        }
        return (glyphs, indices)
    }

    /// Returns the attachments and the parts of formulas on a line, each with the line group that
    /// holds it and the color of its text.
    private func pieces(
        onLine index: Int
    ) -> [(piece: LineGroup.Piece, group: LineGroup, color: UIColor)] {
        lineParts[index].flatMap { part in
            let paragraph = paragraphs[part.paragraph]
            let group = paragraph.displayList.lineGroups[part.group]
            return group.line(at: part.line).pieceIndices.map { pieceIndex in
                let piece = group.piece(at: pieceIndex)
                let start = paragraph.start + piece.objectTextRange.lowerBound
                return (piece, group, blockDrawing.color(at: start))
            }
        }
    }

    /// The width in whole points of the widest part of a formula that no line can break, or 0 when
    /// the core typesets no formula here.
    ///
    /// A part counts with the space between it and the part before it on its line, which a line
    /// break between them would leave out.
    package var widestFormulaPiece: CGFloat {
        guard !formulas.isEmpty else {
            return 0
        }
        let widths = lines.indices.lazy.flatMap { self.pieces(onLine: $0) }
            .filter { !$0.piece.isAttachment }
            .map { CGFloat($0.piece.right - $0.piece.left) }
        return (widths.max() ?? 0).rounded(.up)
    }

    /// The UTF-16 offsets of ``text`` where a line can break inside a formula, in order.
    package var formulaBreaks: [Int] {
        guard !formulas.isEmpty else {
            return []
        }
        let starts = lines.indices.flatMap { line in
            let paragraph = paragraphs[placements[line].paragraph]
            return pieces(onLine: line).map { paragraph.start + $0.piece.textRange.lowerBound }
        }.sorted()
        return formulas.flatMap { formula in
            let first = starts.partitioningIndex { $0 >= formula.range.lowerBound }
            let end = starts.partitioningIndex { $0 >= formula.range.upperBound }
            return starts[first..<end].dropFirst()
        }
    }

    /// Finds the rules of the formulas on a line.
    private func findFormulaRules(onLine index: Int) -> [FormulaRule] {
        pieces(onLine: index).flatMap { piece, group, color in
            FormulaRule.rules(
                of: piece,
                in: group,
                baseline: lines[index].baseline - placements[index].glyphOffset,
                offset: placements[index].glyphOffset,
                color: color
            ) { glyph, instance in
                instanceFonts[instance].map { style.glyphInkBounds.bounds(of: glyph, in: $0) }
                    ?? .null
            }
        }
    }

    /// Returns the part of a formula that is wider than a line and has the line to itself, or `nil`
    /// for any other line.
    ///
    /// The frame starts at a whole point left of the line, so that it holds the ink of glyphs that
    /// reach past the edge of the line, such as an italic f.
    private func wideFormula(onLine index: Int) -> FormulaCard? {
        guard let (piece, _, _) = pieces(onLine: index).first(where: \.piece.scrolls) else {
            return nil
        }
        var ink = HorizontalInk(glyphInkBounds: style.glyphInkBounds)
        ink.add(blockDrawing.glyphRuns(onLine: index))
        ink.add(CGFloat(piece.left)...CGFloat(piece.right))
        for rule in formulaRules[index] ?? [] {
            ink.add(rule.frame.minX...rule.frame.maxX)
        }
        if index < lineDecorations.count, let extent = lineDecorations[index]?.horizontalExtent {
            ink.add(extent)
        }
        let box = lines[index].bounds
        let drawn = ink.drawnExtent ?? box.minX...box.maxX
        let left = min(box.minX, drawn.lowerBound)
        let right = max(left, box.maxX)
        let heights = index..<index + 1
        let top = top(ofLines: heights)
        return FormulaCard(
            id: FormulaPieceID(
                formula: piece.objectID,
                offset: piece.textRange.lowerBound - piece.objectTextRange.lowerBound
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

    /// Returns whether a run of the core draws an outline glyph from a font with color glyphs.
    private func drawsOutlineFromColorFont() -> Bool {
        for (index, paragraph) in paragraphs.enumerated() where paragraph.source == index {
            for group in paragraph.displayList.lineGroups {
                for runIndex in 0..<group.runCount {
                    let run = group.run(at: runIndex)
                    guard !run.hasColorGlyphs, let font = instanceFonts[run.fontInstance],
                        CTFontGetSymbolicTraits(font).contains(.traitColorGlyphs)
                    else {
                        continue
                    }
                    let drawsOutline = run.glyphIndices.contains { glyphIndex in
                        let glyph = group.glyph(at: glyphIndex).id
                        return glyph != 0xFFFF
                            && CTFontCreatePathForGlyph(font, glyph, nil).map { !$0.isEmpty }
                                ?? false
                    }
                    if drawsOutline {
                        return true
                    }
                }
            }
        }
        return false
    }

    private func measureInk() -> Ink {
        var ink = HorizontalInk(glyphInkBounds: style.glyphInkBounds)
        for index in lines.indices where formulaCard(onLine: index) == nil {
            ink.add(blockDrawing.glyphRuns(onLine: index))
            for (piece, _, _) in pieces(onLine: index) {
                ink.add(CGFloat(piece.left)...CGFloat(piece.right))
            }
            for rule in formulaRules[index] ?? [] {
                ink.add(rule.frame.minX...rule.frame.maxX)
            }
            if index < lineBackgrounds.count {
                for background in lineBackgrounds[index] {
                    ink.add(background.frame.minX...background.frame.maxX)
                }
            }
            if index < lineDecorations.count, let extent = lineDecorations[index]?.horizontalExtent
            {
                ink.add(extent)
            }
        }
        for rule in shapes.rules {
            ink.add(rule.frame.minX...rule.frame.maxX)
        }
        for marker in shapes.listMarkers {
            ink.add(marker.frame.minX...marker.frame.maxX)
        }
        return (ink.drawnExtent, ink.largestGlyphs, ink.glyphReach)
    }

    private func measureDrawingBounds() -> CGRect {
        let ink = horizontalInkExtent
        let minX = min(0, ink?.lowerBound ?? 0)
        let maxX = max(contentWidth, ink?.upperBound ?? 0)
        let minY = min(0, top(ofLines: lines.indices).rounded(.down))
        let maxY = max(height, bottom(ofLines: lines.indices).rounded(.up))
        return CGRect(x: minX, y: minY, width: maxX - minX, height: maxY - minY)
    }

    /// Returns where the boxes of a run of lines start, in points from the top of the block.
    private func boxTop(ofLines range: Range<Int>) -> CGFloat {
        range.lowerBound <= 0 || range.lowerBound >= lines.count
            ? 0 : lines[range.lowerBound].bounds.minY
    }

    /// Returns where the boxes of a run of lines end, in points from the top of the block.
    private func boxBottom(ofLines range: Range<Int>) -> CGFloat {
        range.upperBound < lines.count && range.upperBound > 0
            ? lines[range.upperBound].bounds.minY : height
    }

    /// Returns where ``draw(lines:in:for:)`` starts to draw a run of lines, in points from the top
    /// of the block.
    ///
    /// It is the top of the run's boxes, or a whole point at or above the top of a rectangle that
    /// a line of the run paints where that lies higher, as ``paintedExtent(ofLine:)`` spans them.
    /// It is also no lower than a whole point at least 2 points above the top of the run's ink,
    /// because antialiasing moves the drawn pixels past the ink.
    package func top(ofLines range: Range<Int>) -> CGFloat {
        var top = boxTop(ofLines: range)
        for index in range.clamped(to: placements.indices) {
            if let ink = placements[index].inkTop {
                top = min(top, (ink - 2).rounded(.down))
            }
            if index < paintedExtents.count, let painted = paintedExtents[index] {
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
        for index in range.clamped(to: placements.indices) {
            if let ink = placements[index].inkBottom {
                bottom = max(bottom, (ink + 2).rounded(.up))
            }
            if index < paintedExtents.count, let painted = paintedExtents[index] {
                bottom = max(bottom, painted.upperBound.rounded(.up))
            }
        }
        return bottom
    }

    /// Returns the run of lines from the first to the last that draws into a band of heights,
    /// with the block's top at a height.
    ///
    /// A line draws from ``top(ofLines:)`` to ``bottom(ofLines:)`` of the line alone, which hold
    /// the ink of its glyphs.
    ///
    /// - Parameters:
    ///   - heights: Distances in points in the coordinates that `top` is in.
    ///   - top: The height of the block's top.
    /// - Returns: One run of line indices, or none when no line draws into the band.
    package func lineIndices(
        drawingIn heights: Range<CGFloat>,
        placedAt top: CGFloat
    ) -> RangeSet<Int> {
        RangeSet(lineDrawingHeights.lines(drawingIn: heights, placedAt: top))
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
        glyphRuns(lines: RangeSet(range), drawingIn: BlockDrawing.allHeights)
    }

    package func glyphRuns(
        lines: RangeSet<Int>,
        drawingIn heights: Range<CGFloat>
    ) -> [GlyphRun] {
        blockDrawing.glyphRuns(lines: lines, drawingIn: heights)
    }

    /// Returns the backgrounds, strikethroughs and underlines of the text on some of the block's
    /// lines, the quote rules beside them, and their task boxes and bullets.
    ///
    /// Strikethroughs and underlines sit on whole pixels from the baseline, as TextKit draws them
    /// on a display with `scale` pixels per point. A rule spans the lines of its quote, also
    /// outside `range`.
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
        rectangles(
            lines: RangeSet(range),
            drawingIn: BlockDrawing.allHeights,
            scale: scale
        )
    }

    package func rectangles(
        lines: RangeSet<Int>,
        drawingIn heights: Range<CGFloat>,
        scale: CGFloat
    ) -> [TextRectangle] {
        blockDrawing.rectangles(lines: lines, drawingIn: heights, scale: scale)
    }

    package var drawing: (any UnitDrawing)? { blockDrawing }

    /// Draws some of the block's lines with Core Graphics, with the parts of quote rules beside
    /// them.
    ///
    /// The lines draw their glyph runs, backgrounds, strikethroughs, underlines, task boxes and
    /// bullets, also where their ink reaches past their boxes. Strikethroughs and underlines sit on whole
    /// pixels of the context from the baseline. Where a quote rule goes on past `range`, it draws
    /// only beside the boxes of the lines in `range`, so the rules of consecutive runs of lines
    /// meet without overlapping pixels. At its own ends it draws whole, even where a line's box
    /// reaches below the top of the next. A line of ``formulaCards`` draws only its quote rules.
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
        let top = Self.pixelAligned(boxTop(ofLines: range), in: context)
        let bottom = Self.pixelAligned(boxBottom(ofLines: range), in: context)
        let heights = Self.heightsDrawn(in: context)
        var rectangles = blockDrawing.textRectangles(
            lines: range,
            drawingIn: heights,
            scale: Self.scale(of: context)
        )
        let rulesByLine = shapes.rulesByLine
        for index in shapes.ruleIndices(lines: range) {
            let rule = shapes.rules[index].frame
            let continuesAbove =
                range.lowerBound > 0 && rulesByLine[range.lowerBound - 1].contains(index)
            let continuesBelow =
                range.upperBound < rulesByLine.count
                && rulesByLine[range.upperBound].contains(index)
            let visibleTop = continuesAbove ? max(rule.minY, top) : rule.minY
            let visibleBottom = continuesBelow ? min(rule.maxY, bottom) : rule.maxY
            let visible = CGRect(
                x: rule.minX,
                y: visibleTop,
                width: rule.width,
                height: max(0, visibleBottom - visibleTop)
            )
            if !visible.isEmpty {
                rectangles.append(
                    TextRectangle(kind: .rule, frame: visible, color: shapes.rules[index].color)
                )
            }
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

    /// Returns the heights that a context draws, and ``ReplyLayout/lineReach`` more on either side.
    private static func heightsDrawn(in context: CGContext) -> Range<CGFloat> {
        let area = context.boundingBoxOfClipPath
        guard !area.isNull else {
            return 0..<0
        }
        return area.minY - ReplyLayout.lineReach..<area.maxY + ReplyLayout.lineReach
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
        let reach = ink.glyphReach
        return area.minX - reach.upperBound..<area.maxX - reach.lowerBound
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
        guard let last = paragraphs.last?.source else {
            return nil
        }
        let next = paragraphs.partitioningIndex { $0.start > offset }
        let index = offset >= textLength ? last : max(0, next - 1)
        let source = paragraphs[index].source
        return (source, min(offset, textLength) - paragraphs[source].start)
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
        guard let index = heldLine(at: point.y) else {
            return 0
        }
        return coreOffset(closestTo: point.x, onLine: index)
            ?? (point.y < lines[0].bounds.minY ? 0 : textLength)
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
        guard textLength > 0, let index = heldLine(at: point.y) else {
            return nil
        }
        let characters = text as NSString
        let textStart = paragraphs[placements[index].paragraph].start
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
        return [caret, caret - 1].filter { (0..<textLength).contains($0) }
            .map { characterRange(containing: $0) }
            .min { distance(to: $0) < distance(to: $1) }
    }

    /// Returns the card on the line that a height finds, as ``offset(closestTo:)`` describes, or
    /// `nil` when that line has none.
    package func formulaCard(at y: CGFloat) -> FormulaCard? {
        formulaCards.isEmpty ? nil : heldLine(at: y).flatMap(formulaCard(onLine:))
    }

    /// Returns the index of the line that holds a height, as ``offset(closestTo:)`` describes, or
    /// `nil` without lines.
    private func heldLine(at y: CGFloat) -> Int? {
        guard let first = lines.first, let last = lines.last else {
            return nil
        }
        let clamped = min(max(y, first.bounds.minY), last.bounds.maxY - 0.5)
        return lineIndices(in: y..<y.nextUp).first { heldHeights[$0].contains(y) }
            ?? lineIndex(around: clamped)
    }

    /// Returns the offset whose caret the core puts nearest a horizontal place on a line, or
    /// `nil` if the core finds none.
    ///
    /// The core finds the edges of a formula that it typesets. An offset that it finds inside the
    /// source of another formula moves to the formula's nearer end, which the offsets tell for a
    /// formula that wraps.
    private func coreOffset(closestTo x: CGFloat, onLine index: Int) -> Int? {
        let placement = placements[index]
        let paragraph = paragraphs[placement.paragraph]
        let line = line(of: lineParts[index][0])
        var coreBottom = CGFloat(line.top) + CGFloat(line.height)
        if index + 1 < placements.count, placements[index + 1].paragraph == placement.paragraph {
            coreBottom = min(coreBottom, placements[index + 1].coreTop)
        }
        let coreY = (placement.coreTop + max(placement.coreTop, coreBottom)) / 2
        guard
            let position = try? paragraph.displayList.closestPosition(to: CGPoint(x: x, y: coreY))
        else {
            return nil
        }
        let offset = min(max(0, paragraph.start + position.offset), textLength)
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
                characters: text as NSString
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
            x: caret.minX,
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
    ) -> [UnitSelectionRect] {
        selectionRects(in: range, onLines: lineIndices(in: heights))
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
    package func selectionRects(in range: Range<Int>) -> [UnitSelectionRect] {
        selectionRects(in: range, onLines: lines.indices)
    }

    /// Returns the rectangles that each of some ranges of ``text`` covers.
    ///
    /// The layout reads each line from the core once, however many of the ranges lie on it.
    ///
    /// - Parameter ranges: UTF-16 offsets of ``text``.
    /// - Returns: The rectangles of each range, line by line from the top, in the block's
    ///   coordinates.
    package func frames(of ranges: [Range<Int>]) -> [[CGRect]] {
        preparedClusters = [:]
        defer {
            preparedClusters = nil
        }
        let characters = text as NSString
        return ranges.map { range in
            lineIndices(holding: range).map { indices in
                indices.flatMap { frames(of: range, onLine: $0, characters: characters) }
            } ?? []
        }
    }

    /// Returns the rectangles that a selection of a range of ``text`` covers on some of the lines.
    private func selectionRects(
        in range: Range<Int>,
        onLines kept: Range<Int>
    ) -> [UnitSelectionRect] {
        let range = range.clamped(to: 0..<textLength)
        let kept = kept.clamped(to: placements.indices)
        guard !range.isEmpty, !kept.isEmpty else {
            return []
        }
        var rects: [UnitSelectionRect] = []
        let firstShown = placements[kept.lowerBound].paragraph
        let lastShown = placements[kept.upperBound - 1].paragraph
        var index = max(
            firstShown,
            paragraphs[max(0, paragraphs.partitioningIndex { $0.start > range.lowerBound } - 1)]
                .source
        )
        while index <= lastShown, paragraphs[index].start < range.upperBound {
            let paragraph = paragraphs[index]
            index += 1
            guard paragraph.source == index - 1 else {
                continue
            }
            let localStart = max(range.lowerBound, paragraph.start) - paragraph.start
            let localEnd =
                min(range.upperBound, paragraph.start + paragraph.length) - paragraph.start
            let local = localStart..<max(localStart, localEnd)
            let first = placements.partitioningIndex { $0.paragraph >= paragraph.source }
            let end = placements.partitioningIndex { $0.paragraph > paragraph.source }
            let shown = (first..<end).clamped(to: kept)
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
            if range.lowerBound < paragraph.start, shown.lowerBound == first {
                coverIndent(beforeLine: first, in: &parts)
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
                    let line = lineIndex(paragraph: paragraph.source, coreY: part.rect.midY),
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
                let width = max(0, min(part.rect.maxX, contentWidth) - part.rect.minX)
                rects.append(
                    UnitSelectionRect(
                        rect: CGRect(
                            x: part.rect.minX,
                            y: heights.lowerBound,
                            width: width,
                            height: heights.upperBound - heights.lowerBound
                        ),
                        isRightToLeft: placements[line].isRightToLeft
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
    ) -> [UnitSelectionRect] {
        let formulas = formulas(in: range).map(\.range)
        let lower = min(range.lowerBound, formulas.first?.lowerBound ?? range.lowerBound)
        let upper = max(range.upperBound, formulas.last?.upperBound ?? range.upperBound)
        let range = lower..<upper
        let line = placements[card.line].start..<start(ofLineOrEnd: card.line + 1)
        let isRightToLeft = placements[card.line].isRightToLeft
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
            UnitSelectionRect(
                rect: rect(from: left, to: right),
                isRightToLeft: isRightToLeft,
                formulaCard: card
            )
        ]
        let indent =
            isRightToLeft
            ? rect(from: card.frame.maxX, to: contentWidth) : rect(from: 0, to: card.frame.minX)
        if startsAbove, indent.width > 0 {
            rects.insert(UnitSelectionRect(rect: indent, isRightToLeft: isRightToLeft), at: 0)
        }
        return rects
    }

    /// Runs the selection of a paragraph's first line over the indent before the line, from the
    /// line's start to the edge of the width, for a selection that started in an earlier paragraph.
    ///
    /// The core covers that indent before each later line of a paragraph, but it lays out each
    /// paragraph on its own and cannot tell that the selection started before the paragraph.
    /// TextKit 2 covers it before the first line too. As in the core, the rectangle at the line's
    /// start grows when its text runs in the paragraph's direction, and a rectangle of its own
    /// covers the indent otherwise.
    ///
    /// - Parameters:
    ///   - index: The index in ``lines`` of the paragraph's first line.
    ///   - parts: The rectangles of the paragraph's selection from its display list, line by line
    ///     and from left to right on each line.
    private func coverIndent(
        beforeLine index: Int,
        in parts: inout [CoreDisplayList.SelectionRect]
    ) {
        let placement = placements[index]
        let count = parts.prefix {
            lineIndex(paragraph: placement.paragraph, coreY: $0.rect.midY) == index
        }.count
        guard count > 0 else {
            return
        }
        let coreLines = lineParts[index].map { line(of: $0) }
        let tolerance: CGFloat = 0.001
        if placement.isRightToLeft {
            let start = max(
                coreLines.map { CGFloat($0.right) }.max() ?? 0,
                parts[..<count].map(\.rect.maxX).max() ?? 0
            )
            guard start < contentWidth else {
                return
            }
            let last = parts[count - 1]
            if last.writingDirection == .rightToLeft, last.rect.maxX >= start - tolerance {
                parts[count - 1].rect.size.width = contentWidth - last.rect.minX
            } else {
                parts.insert(
                    CoreDisplayList.SelectionRect(
                        rect: CGRect(
                            x: start,
                            y: last.rect.minY,
                            width: contentWidth - start,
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
            guard start > 0 else {
                return
            }
            let first = parts[0]
            if first.writingDirection == .leftToRight, first.rect.minX <= start + tolerance {
                parts[0].rect = CGRect(
                    x: 0,
                    y: first.rect.minY,
                    width: first.rect.maxX,
                    height: first.rect.height
                )
            } else {
                parts.insert(
                    CoreDisplayList.SelectionRect(
                        rect: CGRect(
                            x: 0,
                            y: first.rect.minY,
                            width: start,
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
        guard let line = line(containing: min(max(0, offset), max(0, textLength - 1))) else {
            return false
        }
        return placements[line].isRightToLeft
    }
}
