package import UIKit

/// The laid-out text of one unit of a block, which a reply stacks and a view draws, selects and
/// reads to VoiceOver.
///
/// Offsets count UTF-16 code units of ``text``. Points are in the unit's coordinates, which start
/// at the top-left corner of the area that the unit fills, with the y axis pointing down. A layout
/// can be used on any thread, but only one thread may use it at a time.
package protocol UnitLayout: AnyObject {
    /// The text as the reader sees it, which VoiceOver reads.
    var text: String { get }

    /// The length of ``text`` in UTF-16 code units.
    var textLength: Int { get }

    /// The lines from top to bottom.
    var lines: [LaidOutLine] { get }

    /// The height in points, which holds every line.
    var height: CGFloat { get }

    /// The space in points that belongs above the layout when it follows another unit of the same
    /// block, such as the gap before an item of a loose list.
    var leadingSpacing: CGFloat { get }

    /// The distance in points from the top of the layout to where the next unit of the same block
    /// starts, before that unit's ``leadingSpacing``.
    var advance: CGFloat { get }

    /// The width in points of the widest line and the padding after it, which is at least the
    /// width of the area that the unit fills.
    var contentWidth: CGFloat { get }

    /// The links in the order of the text.
    var links: [LinkArea] { get }

    /// About how many bytes of memory the layout keeps.
    var retainedBytes: Int { get }

    /// The rectangle that ``draw(lines:in:for:)`` may paint.
    var drawingBounds: CGRect { get }

    /// Whether ``glyphRuns(lines:)`` and ``rectangles(lines:scale:)`` hold everything that
    /// ``draw(lines:in:for:)`` draws, so that a glyph atlas can draw the unit in its place.
    var isDrawableFromRuns: Bool { get }

    /// The horizontal extent of the ink that ``glyphRuns(lines:)`` and
    /// ``rectangles(lines:scale:)`` draw for all lines, or `nil` if none of their glyphs and
    /// rectangles has bounds.
    var horizontalInkExtent: ClosedRange<CGFloat>? { get }

    /// The sizes of the largest ink among the glyphs that ``glyphRuns(lines:)`` draws for all
    /// lines, which tell whether a glyph atlas holds their bitmaps, or `nil` until the layout
    /// measures its ink.
    var largestGlyphInk: LargestGlyphInk? { get }

    /// Returns where ``draw(lines:in:for:)`` starts to draw a run of lines, in points from the top
    /// of the unit.
    func top(ofLines range: Range<Int>) -> CGFloat

    /// Returns where ``draw(lines:in:for:)`` stops drawing a run of lines, in points from the top
    /// of the unit.
    func bottom(ofLines range: Range<Int>) -> CGFloat

    /// Returns the offset of the caret position nearest to a point.
    ///
    /// - Parameter point: A point in the unit's coordinates. A point above or below the lines
    ///   finds a position on the nearest line.
    /// - Returns: An offset from 0 to ``textLength``.
    func offset(closestTo point: CGPoint) -> Int

    /// Returns the caret at an offset, as tall as the line that holds it.
    ///
    /// - Parameter offset: An offset from 0 to ``textLength``.
    /// - Returns: A rectangle 2 points wide.
    func caretRect(at offset: Int) -> CGRect

    /// Returns the range of ``text`` on the lines that overlap a band of heights.
    ///
    /// - Parameter heights: Distances in points from the top of the unit.
    /// - Returns: The range from the start of the first line in the band to the end of the last,
    ///   or an empty range when no line overlaps the band.
    func textRange(onLinesIn heights: Range<CGFloat>) -> Range<Int>

    /// Returns the rectangles that a selection of a range of ``text`` covers on the lines that
    /// overlap a band of heights.
    ///
    /// Each rectangle is one that ``selectionRects(in:)`` returns for the whole range.
    ///
    /// - Parameters:
    ///   - range: The offsets of the selection.
    ///   - heights: Distances in points from the top of the unit.
    /// - Returns: The rectangles in the order of the text, with whether their paragraphs run right
    ///   to left.
    func selectionRects(
        in range: Range<Int>,
        onLinesIn heights: Range<CGFloat>
    ) -> [(rect: CGRect, isRightToLeft: Bool)]

    /// Returns the rectangles that a selection of a range of ``text`` covers, as tall as their
    /// lines.
    ///
    /// A rectangle that runs to the end of a line stops at ``contentWidth``.
    ///
    /// - Parameter range: The offsets of the selection.
    /// - Returns: One rectangle for each part of a line that the range covers, in the order of the
    ///   text, with whether its paragraph runs right to left.
    func selectionRects(in range: Range<Int>) -> [(rect: CGRect, isRightToLeft: Bool)]

    /// Returns the character of ``text`` that holds an offset.
    ///
    /// A character is a grapheme cluster as the layout counts it, which carets and selections
    /// keep whole.
    ///
    /// - Parameter offset: An offset smaller than ``textLength``.
    /// - Returns: The offsets of the character.
    func characterRange(containing offset: Int) -> Range<Int>

    /// Returns whether the paragraph that holds an offset runs right to left.
    func isRightToLeft(at offset: Int) -> Bool

    /// Draws some of the lines, with the parts of quote rules and task boxes beside them.
    ///
    /// - Parameters:
    ///   - range: The indices in ``lines`` to draw. Indices outside ``lines`` draw nothing.
    ///   - context: The context to draw into, with its y axis pointing down.
    ///   - traits: The traits that dynamic colors resolve with.
    func draw(lines range: Range<Int>, in context: CGContext, for traits: UITraitCollection)

    /// Returns the glyphs of some of the lines.
    ///
    /// The glyphs sit where ``draw(lines:in:for:)`` draws them only when ``isDrawableFromRuns`` is
    /// true.
    ///
    /// - Parameter range: The indices in ``lines``. Indices outside ``lines`` have no glyphs.
    /// - Returns: The runs in the order of the lines.
    func glyphRuns(lines range: Range<Int>) -> [GlyphRun]

    /// Returns the rectangles of some of the lines, such as the backgrounds and underlines of
    /// their text.
    ///
    /// The rectangles match what ``draw(lines:in:for:)`` fills only when ``isDrawableFromRuns``
    /// is true. A quote rule spans every line of its quote, also outside `range`, while
    /// ``draw(lines:in:for:)`` draws only the part beside the lines in `range`.
    ///
    /// - Parameters:
    ///   - range: The indices in ``lines``. Indices outside ``lines`` have no rectangles.
    ///   - scale: The pixels per point of the display that the rectangles draw on.
    /// - Returns: The rectangles in the unit's coordinates.
    func rectangles(lines range: Range<Int>, scale: CGFloat) -> [TextRectangle]
}

extension UnitLayout {
    /// Returns the character of ``text`` that holds a UTF-16 offset.
    ///
    /// A character is a grapheme cluster as Swift counts it. An emoji with a skin tone, or a
    /// letter with a combining accent or a zero-width non-joiner, is one character.
    ///
    /// - Parameter offset: A UTF-16 offset smaller than ``textLength``.
    /// - Returns: The character's range in UTF-16 code units.
    package func characterRange(containing offset: Int) -> Range<Int> {
        let index = String.Index(utf16Offset: offset, in: text)
        let end = text.index(after: index)
        let start = text.index(before: end)
        return start.utf16Offset(in: text)..<end.utf16Offset(in: text)
    }

    /// Splits the lines into runs that each span at most a given height, so that a tall unit can
    /// draw in tiles.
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
