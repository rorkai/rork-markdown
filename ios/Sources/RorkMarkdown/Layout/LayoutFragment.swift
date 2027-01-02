import CRorkMarkdown
package import UIKit

/// One line of a laid-out block, in the block's coordinates.
package struct LineFragment: Equatable, Sendable {
    /// The line's box, with the space that its line height adds above and below the glyphs.
    ///
    /// The boxes of consecutive lines in one paragraph touch.
    package var bounds: CGRect

    /// The distance in points from the top of the block to the line's baseline.
    package var baseline: CGFloat
}

/// The lines of a fragment, which a fragment of one text reads from the core and a table row keeps.
package struct LineFragments: RandomAccessCollection {
    private enum Storage {
        case core(CoreLayoutFragment.Values<RmdFragmentLine>)
        case kept([LineFragment])
    }

    private let storage: Storage

    package let endIndex: Int

    /// Reads the lines of the core's layout of a fragment.
    init(_ lines: CoreLayoutFragment.Values<RmdFragmentLine>) {
        storage = .core(lines)
        endIndex = lines.count
    }

    /// Keeps lines.
    package init(_ lines: [LineFragment]) {
        storage = .kept(lines)
        endIndex = lines.count
    }

    package var startIndex: Int { 0 }

    package subscript(position: Int) -> LineFragment {
        switch storage {
        case let .core(lines):
            let line = lines[position]
            return LineFragment(bounds: line.bounds, baseline: line.baseline)
        case let .kept(lines):
            return lines[position]
        }
    }
}

/// A link in a laid-out block.
package struct LinkArea: Equatable, Sendable {
    /// The destination, with its backslash escapes and character references resolved.
    package var destination: String

    /// The link's text as the reader sees it, with each formula as its source.
    package var text: String

    /// The UTF-16 offsets of the link in ``LayoutFragment/text``.
    package var range: Range<Int>

    /// The rectangles that the link's text covers, one for each line, in the block's coordinates.
    package var frames: [CGRect]
}

/// A rectangle that a selection covers on a line of a fragment.
package struct FragmentSelectionRect {
    /// The rectangle in the fragment's coordinates.
    package var rect: CGRect

    /// Whether the paragraph of the rectangle runs right to left.
    package var isRightToLeft: Bool

    /// The card that the rectangle scrolls with, or `nil` for a rectangle outside the fragment's
    /// ``LayoutFragment/formulaCards``.
    package var formulaCard: FormulaCard?

    /// Creates a rectangle.
    ///
    /// - Parameters:
    ///   - rect: The rectangle in the fragment's coordinates.
    ///   - isRightToLeft: Whether the paragraph of the rectangle runs right to left.
    ///   - formulaCard: The card that the rectangle scrolls with.
    package init(rect: CGRect, isRightToLeft: Bool, formulaCard: FormulaCard? = nil) {
        self.rect = rect
        self.isRightToLeft = isRightToLeft
        self.formulaCard = formulaCard
    }
}

/// The laid-out text of one element of a block, which a document stacks and a view draws, selects
/// and reads to VoiceOver.
///
/// Offsets count UTF-16 code units of ``text``. Points are in the fragment's coordinates, which
/// start at the top-left corner of the area that the fragment fills, with the y axis pointing down.
/// A layout can be used on any thread, but only one thread may use it at a time.
package protocol LayoutFragment: AnyObject {
    /// The text as the reader sees it, which VoiceOver reads.
    var text: String { get }

    /// The length of ``text`` in UTF-16 code units.
    var textLength: Int { get }

    /// The offsets in ``text`` where the paragraphs start that hold only a thematic break.
    ///
    /// Such a paragraph is a zero-width space, which stands for text that the reader does not see.
    var thematicBreakParagraphs: Set<Int> { get }

    /// The boxes of the tasks in ``text``, in the order of the text.
    ///
    /// The text has only a tab in the place of a box.
    var tasks: [TaskBoxSpan] { get }

    /// The headings in ``text``, in the order of the text.
    var headings: [HeadingSpan] { get }

    /// The places in ``text`` where the text of another list item starts, in the order of the text.
    ///
    /// Text that goes on in an item after a nested list starts there anew, and so does text that
    /// follows a list in a quote.
    var listItemStarts: [ListItemStart] { get }

    /// The quotes in ``text``, where a quote inside another comes before it.
    var quotedText: [QuotedText] { get }

    /// The lines in the order of the text, which run from top to bottom except in a table row,
    /// where the lines of each cell follow those of the cell before it.
    var lines: LineFragments { get }

    /// The height in points, which holds every line.
    var height: CGFloat { get }

    /// The space in points that belongs above the layout when it follows another fragment of the
    /// same block, such as the gap before an item of a loose list.
    var leadingSpacing: CGFloat { get }

    /// The distance in points from the top of the layout to where the next fragment of the same
    /// block starts, before that fragment's ``leadingSpacing``.
    var advance: CGFloat { get }

    /// The width in points of the widest line and the padding after it, which is at least the width
    /// of the area that the fragment fills. In a table row, it is the distance to the right edge of
    /// the table.
    var contentWidth: CGFloat { get }

    /// The links in the order of the text.
    var links: [LinkArea] { get }

    /// The formulas that the core laid out, in the order of the text.
    var formulas: [FormulaAttachment] { get }

    /// The images that have boxes of their own, in the order of the text.
    ///
    /// ``text`` holds a U+FFFC for each of them. Any other image shows its alternative text, which
    /// is text like any other.
    var images: [ImageAttachment] { get }

    /// The parts of formulas that scroll sideways on cards of their own, from the top.
    ///
    /// ``draw(lines:in:for:)``, ``glyphRuns(lines:)`` and ``rectangles(lines:scale:)`` leave them
    /// out, and the points and rectangles on their lines lie where they do before a scroll. A
    /// layout whose whole block scrolls on one card has none, and neither has a table cell, whose
    /// column is at least as wide as each part of its formulas.
    var formulaCards: [FormulaCard] { get }

    /// About how many bytes of memory the layout keeps.
    var retainedBytes: Int { get }

    /// The rectangle that ``draw(lines:in:for:)`` may paint.
    var drawingBounds: CGRect { get }

    /// The horizontal extent of the ink that ``glyphRuns(lines:)`` and
    /// ``rectangles(lines:scale:)`` draw for all lines, or `nil` if none of their glyphs and
    /// rectangles has bounds.
    var horizontalInkExtent: ClosedRange<CGFloat>? { get }

    /// The width of the widest ink among the glyphs that ``glyphRuns(lines:)`` draws for all lines,
    /// or 0 without glyphs.
    var widestGlyphInk: CGFloat { get }

    /// The heights of the highest and the lowest ink of the lines, or of their boxes when no line
    /// has ink, or `nil` without lines. The ink counts the backgrounds and the rules that the
    /// fragment draws as well as its glyphs.
    ///
    /// The ink can reach above the top of the fragment and below its ``height``. A document keeps
    /// the ink of a fragment clear of the ink around it, as ``CoreBlockLayout`` keeps the ink of
    /// its paragraphs apart, and draws and finds the fragment wherever its ink lies.
    var verticalInkExtent: ClosedRange<CGFloat>? { get }

    /// Returns where ``draw(lines:in:for:)`` starts to draw a run of lines, in points from the top
    /// of the fragment.
    func top(ofLines range: Range<Int>) -> CGFloat

    /// Returns where ``draw(lines:in:for:)`` stops drawing a run of lines, in points from the top
    /// of the fragment.
    func bottom(ofLines range: Range<Int>) -> CGFloat

    /// Returns the lines that draw into a band of heights, with the fragment's top at a height.
    ///
    /// The lines follow each other except in a table row, where each cell has its own run of them.
    /// A line draws from ``top(ofLines:)`` to ``bottom(ofLines:)`` of the line alone. Those
    /// heights add to `top` before they meet the band, so a line lies on the same side of each
    /// edge as when the caller adds them itself.
    ///
    /// - Parameters:
    ///   - heights: Distances in points in the coordinates that `top` is in.
    ///   - top: The height of the fragment's top.
    /// - Returns: The indices in ``lines``, which are empty when no line draws into the band.
    func lineIndices(drawingIn heights: Range<CGFloat>, placedAt top: CGFloat) -> RangeSet<Int>

    /// Returns the card on the line that a height finds.
    ///
    /// - Parameter y: A distance in points from the top of the fragment. A height above or below
    ///   the lines finds the nearest line.
    /// - Returns: One of ``formulaCards``, or `nil` when the line has none.
    func formulaCard(at y: CGFloat) -> FormulaCard?

    /// Returns the UTF-16 offset of the first character of a line.
    ///
    /// - Parameter line: An index in ``lines``.
    /// - Returns: An offset from 0 to ``textLength``, which grows with the line's index.
    func start(ofLine line: Int) -> Int

    /// Returns the heights that the carets, the selection rectangles and the link frames of a
    /// line cover.
    ///
    /// A line covers its box and the ink that it draws past its box where no ink of another line
    /// lies. A line that the ink of other lines covers entirely, such as a blank line under rising
    /// marks, covers its box with its carets and selections but gives no link frame, because a
    /// point there finds the line whose ink lies there.
    ///
    /// - Parameter line: An index in ``lines``.
    /// - Returns: Distances in points from the top of the fragment, which grow with the line's
    ///   index apart from lines whose boxes overlap, as after a lone U+2028.
    func heights(ofLine line: Int) -> Range<CGFloat>

    /// Returns whether the ``heights(ofLine:)`` of the line that holds a character overlap a band of
    /// heights.
    ///
    /// - Parameters:
    ///   - offset: The offset of the character in ``text``.
    ///   - heights: Distances in points from the top of the fragment.
    /// - Returns: `false` also when `offset` is outside ``text``.
    func holdsCharacter(at offset: Int, onLinesIn heights: Range<CGFloat>) -> Bool

    /// Returns the rectangles that each of some ranges of ``text`` covers.
    ///
    /// - Parameter ranges: UTF-16 offsets of ``text``.
    /// - Returns: The rectangles of each range, line by line from the top, in the fragment's
    ///   coordinates.
    func frames(of ranges: [Range<Int>]) -> [[CGRect]]

    /// Returns the rectangles that a selection of a range of ``text`` covers on the lines whose
    /// ``heights(ofLine:)`` overlap a band of heights.
    ///
    /// Each rectangle is one that ``selectionRects(in:)`` returns for the whole range.
    ///
    /// - Parameters:
    ///   - range: The offsets of the selection.
    ///   - heights: Distances in points from the top of the fragment.
    /// - Returns: The rectangles in the order of the text, with whether their paragraphs run right
    ///   to left.
    func selectionRects(
        in range: Range<Int>,
        onLinesIn heights: Range<CGFloat>
    ) -> [FragmentSelectionRect]

    /// Returns the rectangles that a selection of a range of ``text`` covers, as tall as the
    /// heights that ``heights(ofLine:)`` gives for their lines.
    ///
    /// A rectangle that runs to the end of a line stops at ``contentWidth``.
    ///
    /// - Parameter range: The offsets of the selection.
    /// - Returns: One rectangle for each part of a line that the range covers, in the order of the
    ///   text, with whether its paragraph runs right to left.
    func selectionRects(in range: Range<Int>) -> [FragmentSelectionRect]

    /// Returns the character of ``text`` that holds an offset.
    ///
    /// A character is a grapheme cluster as the layout counts it, which carets and selections
    /// keep whole.
    ///
    /// - Parameter offset: An offset smaller than ``textLength``.
    /// - Returns: The offsets of the character.
    func characterRange(containing offset: Int) -> Range<Int>

    /// Returns the characters between two horizontal places on the line that holds a height.
    ///
    /// In a table row, that is a line of each column. The layout reads each line once.
    ///
    /// - Parameters:
    ///   - columns: Distances in points from the left edge of the fragment.
    ///   - y: A distance in points from the top of the fragment.
    /// - Returns: The edges of each character that overlaps the places, with its offsets in ``text``. A
    ///   formula can have several parts.
    func characters(
        in columns: ClosedRange<CGFloat>,
        onLineAt y: CGFloat
    ) -> [CoreDisplayList.GraphemeEdges]

    /// Returns whether the paragraph that holds an offset runs right to left.
    func isRightToLeft(at offset: Int) -> Bool

    /// Draws some of the lines, with the parts of quote rules, the task boxes and the bullets
    /// beside them.
    ///
    /// - Parameters:
    ///   - range: The indices in ``lines`` to draw. Indices outside ``lines`` draw nothing.
    ///   - context: The context to draw into, with its y axis pointing down.
    ///   - traits: The traits that dynamic colors resolve with.
    func draw(lines range: Range<Int>, in context: CGContext, for traits: UITraitCollection)

    /// The color objects that ``draws(lines:like:scale:)`` compares, or none if it always returns
    /// `false`.
    ///
    /// A dynamic color can give another color after a picture was drawn, so what draws the picture
    /// has to notice that itself.
    var comparedColors: [UIColor] { get }

    /// Returns whether ``draw(lines:in:for:)`` draws the same for some lines as another layout does
    /// for its lines at the same indices, so that a picture of those lines can stay.
    ///
    /// A layout can return `false` for lines that draw the same. A table row always does.
    ///
    /// - Parameters:
    ///   - range: The indices in ``lines``.
    ///   - other: An earlier layout of the same element.
    ///   - scale: The pixels per point of the display that the picture is for.
    /// - Returns: `true` only if both layouts have all of the lines and every pixel is the same
    ///   while ``comparedColors`` give the same colors.
    func draws(lines range: Range<Int>, like other: any LayoutFragment, scale: CGFloat) -> Bool

    /// Draws the formula of a card where it lies before a scroll.
    ///
    /// - Parameters:
    ///   - card: One of ``formulaCards``.
    ///   - context: The context to draw into, with its y axis pointing down.
    ///   - traits: The traits that dynamic colors resolve with.
    func draw(_ card: FormulaCard, in context: CGContext, for traits: UITraitCollection)

    /// Returns the glyphs of some of the lines.
    ///
    /// - Parameter range: The indices in ``lines``. Indices outside ``lines`` have no glyphs.
    /// - Returns: The runs in the order of the lines.
    func glyphRuns(lines range: Range<Int>) -> [GlyphRun]

    /// Returns the rectangles of some of the lines, such as the backgrounds and underlines of
    /// their text.
    ///
    /// A quote rule spans every line of its quote, also outside `range`, while
    /// ``draw(lines:in:for:)`` draws only the part beside the lines in `range`.
    ///
    /// - Parameters:
    ///   - range: The indices in ``lines``. Indices outside ``lines`` have no rectangles.
    ///   - scale: The pixels per point of the display that the rectangles draw on.
    /// - Returns: The rectangles in the fragment's coordinates.
    func rectangles(lines range: Range<Int>, scale: CGFloat) -> [TextRectangle]
}

extension LayoutFragment {
    /// The images of a layout that has none.
    package var images: [ImageAttachment] {
        []
    }

    package var formulaCards: [FormulaCard] {
        []
    }

    package func formulaCard(at y: CGFloat) -> FormulaCard? {
        nil
    }

    package func draw(
        _ card: FormulaCard,
        in context: CGContext,
        for traits: UITraitCollection
    ) {}

    package var comparedColors: [UIColor] {
        []
    }

    package func draws(
        lines range: Range<Int>,
        like other: any LayoutFragment,
        scale: CGFloat
    ) -> Bool {
        false
    }

    /// Returns the card on a line.
    ///
    /// - Parameter line: An index in ``lines``.
    /// - Returns: The card, or `nil` when the line has none.
    package func formulaCard(onLine line: Int) -> FormulaCard? {
        formulaCards.card(onLine: line)
    }

    /// Returns the rectangles that a selection of each range alone covers.
    package func frames(of ranges: [Range<Int>]) -> [[CGRect]] {
        ranges.map { selectionRects(in: $0).map(\.rect) }
    }

    /// Returns the part of ``text`` in a range as a reader copies it.
    ///
    /// It leaves out the ``thematicBreakParagraphs`` and the line breaks that set them apart. Each
    /// formula that the range touches is its source, and each image its alternative text. The box of
    /// a task is the character that ``TaskBoxSpan`` gives for it.
    ///
    /// - Parameter range: Offsets in UTF-16 code units, from 0 to ``textLength``.
    /// - Returns: The text, or `nil` if the range holds nothing but thematic breaks.
    package func copiedText(in range: Range<Int>) -> String? {
        let characters = text as NSString
        guard !thematicBreakParagraphs.isEmpty else {
            return copiedText(in: range, of: characters)
        }
        let text = characters.substring(with: NSRange(range))
        var start = range.lowerBound
        let paragraphs = text.utf16.split(separator: 0x0A, omittingEmptySubsequences: false)
            .compactMap { paragraph -> Range<Int>? in
                defer {
                    start += paragraph.count + 1
                }
                let startsOnBreak = thematicBreakParagraphs.contains(start)
                let startsAfterBreak = thematicBreakParagraphs.contains(start - 1)
                return startsOnBreak || startsAfterBreak ? nil : start..<(start + paragraph.count)
            }
        return paragraphs.isEmpty
            ? nil
            : paragraphs.map { copiedText(in: $0, of: characters) }.joined(separator: "\n")
    }

    /// Returns the part of a layout's text in a range with the character of each task's box before
    /// the tab in its place.
    private func copiedText(in range: Range<Int>, of characters: NSString) -> String {
        var text = ""
        var start = range.lowerBound
        let first = tasks.partitioningIndex { $0.location >= range.lowerBound }
        for task in tasks[first...].prefix(while: { $0.location < range.upperBound }) {
            text += describedText(in: start..<task.location, of: characters)
            text += TaskBoxSpan.character(isChecked: task.isChecked)
            start = task.location
        }
        return text + describedText(in: start..<range.upperBound, of: characters)
    }

    /// Returns the part of a layout's text in a range with each formula as its source and each image
    /// as its alternative text.
    private func describedText(in range: Range<Int>, of characters: NSString) -> String {
        var text = ""
        var end = range.lowerBound
        for formula in formulas(in: range) {
            text += images.describedText(
                in: end..<max(end, formula.range.lowerBound),
                of: characters
            )
            text += formula.source(in: characters)
            end = formula.range.upperBound
        }
        return text + images.describedText(in: end..<max(end, range.upperBound), of: characters)
    }

    /// ``text`` with a space in place of each formula and the alternative text of each image.
    package var textBesideFormulas: String {
        guard !formulas.isEmpty || !images.isEmpty else {
            return text
        }
        let characters = text as NSString
        var text = ""
        var end = 0
        for formula in formulas {
            text += images.describedText(in: end..<formula.range.lowerBound, of: characters) + " "
            end = formula.range.upperBound
        }
        return text + images.describedText(in: end..<characters.length, of: characters)
    }

    /// Returns the formulas that a range of ``text`` touches.
    package func formulas(in range: Range<Int>) -> ArraySlice<FormulaAttachment> {
        formulas.touching(range)
    }

    /// Splits the lines into runs that each span at most a given height, so that a tall fragment
    /// can draw in tiles.
    ///
    /// A run spans from ``top(ofLines:)`` to ``bottom(ofLines:)`` of its lines. A line taller than
    /// the height gets a run of its own.
    ///
    /// - Parameter maximumHeight: The largest height in points of a run.
    /// - Returns: Ranges of indices in ``lines`` that cover every line in order.
    package func lineRuns(upTo maximumHeight: CGFloat) -> [Range<Int>] {
        var runs: [Range<Int>] = []
        var start = 0
        for index in lines.indices.dropFirst()
        where bottom(ofLines: start..<index + 1) - top(ofLines: start..<index + 1) > maximumHeight {
            runs.append(start..<index)
            start = index
        }
        if start < lines.count {
            runs.append(start..<lines.count)
        }
        return runs
    }
}
