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

    /// The places of the boxes of ``tasks``, in the same order.
    var taskBoxes: [TaskBox] { get }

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

    /// Whether ink can reach past the box of its line.
    ///
    /// It can, except in a table row, whose height holds the ink of its cells.
    var inkCanLeaveItsLine: Bool { get }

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

    /// The formulas that show their source and have not closed, by the offsets of their opening
    /// delimiters in the source text.
    var openFormulasShownAsSource: [UInt32] { get }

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

    /// The heights of the highest and the lowest ink that the next fragments of the same block stay
    /// clear of, or `nil` without such ink.
    ///
    /// This is ``verticalInkExtent``, except in a part of a code block or of HTML. There it leaves
    /// out what box-drawing characters and the like draw past the box of their line to join the
    /// lines around them, because the lines go on in the next part. Other text can hold links and
    /// backgrounds, which such ink must not reach.
    var clearInkExtent: ClosedRange<CGFloat>? { get }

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

    /// Returns the offset of the caret position nearest to a point.
    ///
    /// - Parameter point: A point in the fragment's coordinates. A point above or below the lines
    ///   finds a position on the nearest line.
    /// - Returns: An offset from 0 to ``textLength``.
    func offset(closestTo point: CGPoint) -> Int

    /// Returns the card on the line that a height finds.
    ///
    /// - Parameter y: A distance in points from the top of the fragment. A height above or below
    ///   the lines finds the nearest line, as it does for ``offset(closestTo:)``.
    /// - Returns: One of ``formulaCards``, or `nil` when the line has none.
    func formulaCard(at y: CGFloat) -> FormulaCard?

    /// Returns the UTF-16 offset of the first character of a line.
    ///
    /// - Parameter line: An index in ``lines``.
    /// - Returns: An offset from 0 to ``textLength``, which grows with the line's index.
    func start(ofLine line: Int) -> Int

    /// Returns the line right above or below a line.
    ///
    /// - Parameters:
    ///   - line: An index in ``lines``.
    ///   - below: Whether to look below the line instead of above it.
    /// - Returns: An index in ``lines``, or `nil` when the line lies in another fragment.
    func line(besideLine line: Int, below: Bool) -> Int?

    /// Returns the line that a caret reaches first when it moves into the fragment.
    ///
    /// - Parameters:
    ///   - fromAbove: Whether the caret comes from the fragment above instead of the one below.
    ///   - x: The horizontal place of the caret, in points from the left of the fragment.
    /// - Returns: An index in ``lines``, or `nil` without lines.
    func line(enteredFromAbove fromAbove: Bool, at x: CGFloat) -> Int?

    /// Returns the offset of the caret position on a line nearest to a horizontal place.
    ///
    /// The offset never splits a character. Its caret lies on the line, also where the line
    /// wraps, apart from the cases that each layout names.
    ///
    /// - Parameters:
    ///   - x: A distance in points from the left of the fragment.
    ///   - line: An index in ``lines``.
    /// - Returns: An offset from 0 to ``textLength``.
    func offset(closestTo x: CGFloat, onLine line: Int) -> Int

    /// Returns the caret at an offset, as tall as the heights that ``heights(ofLine:)`` gives for
    /// the line that holds it.
    ///
    /// - Parameter offset: An offset from 0 to ``textLength``.
    /// - Returns: A rectangle 2 points wide.
    func caretRect(at offset: Int) -> CGRect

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

    /// Returns where some ranges of ``text`` lie on a line.
    ///
    /// - Parameters:
    ///   - ranges: Ranges on the line that do not overlap, in the order of the text.
    ///   - line: An index in ``lines``.
    /// - Returns: The parts of each range in the order of the text, as distances in points from the
    ///   left edge of the fragment. Two parts can touch, or have other text between them when the
    ///   range holds text of both directions. A range without width can have no part.
    func extents(of ranges: [Range<Int>], onLine line: Int) -> [[ClosedRange<CGFloat>]]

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

    /// Returns the character of ``text`` under a point, or the one nearest to it.
    ///
    /// - Parameter point: A point in the fragment's coordinates.
    /// - Returns: The offsets of the character, or `nil` if ``text`` is empty.
    func characterRange(at point: CGPoint) -> Range<Int>?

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
    package func line(besideLine line: Int, below: Bool) -> Int? {
        let target = below ? line + 1 : line - 1
        return lines.indices.contains(target) ? target : nil
    }

    package func line(enteredFromAbove fromAbove: Bool, at x: CGFloat) -> Int? {
        fromAbove ? lines.indices.first : lines.indices.last
    }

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

    /// Looks for text beside thematic breaks in a range.
    ///
    /// - Parameter range: Offsets in UTF-16 code units, from 0 to ``textLength``.
    /// - Returns: Whether the range holds more than thematic breaks and the line breaks around them.
    package func hasTextBesideThematicBreaks(in range: Range<Int>) -> Bool {
        guard !thematicBreakParagraphs.isEmpty else {
            return !range.isEmpty
        }
        let characters = text as NSString
        return range.contains {
            !thematicBreakParagraphs.contains($0) && characters.character(at: $0) != 0x0A
        }
    }

    /// Returns the index of the line that holds the caret at a UTF-16 offset.
    ///
    /// Where a line starts at the offset, the caret lies on that line or at the end of the line
    /// before it, and the place of the caret decides. Line boxes can overlap, as after a lone
    /// U+2028, so the offset finds the line and not the height of the caret.
    ///
    /// - Parameter offset: An offset from 0 to ``textLength``.
    /// - Returns: An index in ``lines``, or `nil` without lines.
    package func line(ofCaretAt offset: Int) -> Int? {
        guard !lines.isEmpty else {
            return nil
        }
        var low = 1
        var high = lines.count
        while low < high {
            let middle = (low + high) / 2
            if start(ofLine: middle) > offset {
                high = middle
            } else {
                low = middle + 1
            }
        }
        let line = low - 1
        guard line > 0, start(ofLine: line) == offset else {
            return line
        }
        let caret = caretRect(at: offset).midY
        return heights(ofLine: line).contains(caret) ? line : line - 1
    }

    /// Returns an offset that a place on a line found, moved to the edge of a character and back
    /// into the line if its caret lies on the next line.
    ///
    /// An offset inside a character moves to the character's start, or to its end where the line
    /// starts inside the character. On a line that holds only the middle of a formula, a place
    /// finds an offset before the line, which moves to the formula's end.
    ///
    /// The offset where a line wraps has its caret at the start of the next line, so a place at the
    /// end of the line finds the character before it instead. Where the line starts inside that
    /// character, the line holds no whole character before the offset, so the offset stays. No
    /// offset that this returns splits a character.
    ///
    /// - Parameters:
    ///   - offset: An offset from 0 to ``textLength``.
    ///   - line: An index in ``lines``.
    ///   - start: The offset where the line starts.
    /// - Returns: An offset from 0 to ``textLength``.
    package func offset(_ offset: Int, keptOnLine line: Int, startingAt start: Int) -> Int {
        var offset = offset
        if offset < start, start < textLength {
            offset = characterRange(containing: start).upperBound
        } else if offset > 0, offset < textLength {
            let character = characterRange(containing: offset)
            if character.lowerBound < offset {
                offset = character.lowerBound >= start ? character.lowerBound : character.upperBound
            }
        }
        guard offset > start, let caretLine = self.line(ofCaretAt: offset), caretLine > line else {
            return offset
        }
        let previous = characterRange(containing: offset - 1).lowerBound
        return previous >= start ? previous : offset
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
