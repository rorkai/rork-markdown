import CRorkMarkdown
package import UIKit

/// The core's layout of one paragraph, which reads its line groups in place and finds where
/// carets, selections and ranges of text lie in them.
///
/// Offsets count UTF-16 code units of the paragraph's text, as `NSString` and `UITextInput` do.
/// Points and rectangles are in points from the paragraph's top left corner, with y growing down.
/// The caret stops are the boundaries between grapheme clusters. A line can also start inside a
/// grapheme cluster, between a space and a combining mark or joiner after it, and that line start
/// is the one offset inside a grapheme cluster that a query returns. A query reads only the lines
/// it needs, never lays out again, and may run on any thread at the same time as the others.
package struct CoreDisplayList: Sendable {
    /// Which of the two caret positions of an offset a ``TextPosition`` means.
    ///
    /// An offset has two caret positions at a boundary between two directions and at the end of a
    /// line that wraps.
    package enum Affinity: Hashable, Sendable {
        /// The caret lies at the start edge of the text after the offset.
        case downstream

        /// The caret lies at the end edge of the text before the offset.
        case upstream
    }

    /// A caret position in the paragraph's text.
    package struct TextPosition: Hashable, Sendable {
        /// The offset in UTF-16 code units from the start of the paragraph's text.
        package var offset: Int

        /// Which of the offset's caret positions the position means.
        package var affinity: Affinity

        /// Creates a position.
        package init(offset: Int, affinity: Affinity = .downstream) {
            self.offset = offset
            self.affinity = affinity
        }
    }

    /// The part of a selection on one line whose text runs in one direction, as a
    /// `UITextSelectionRect` describes it.
    package struct SelectionRect: Equatable, Sendable {
        /// The area that the part covers.
        package var rect: CGRect

        /// The direction of the part's text, `.leftToRight` or `.rightToLeft`.
        package var writingDirection: NSWritingDirection

        /// Whether the part holds the start of the selected text.
        package var containsStart: Bool

        /// Whether the part holds the end of the selected text.
        package var containsEnd: Bool
    }

    /// A grapheme cluster of a line, with the edges where its text starts and ends.
    ///
    /// The text of a right-to-left cluster starts at its right edge. A negative advance can put
    /// the end edge before the start edge in the cluster's direction.
    package struct GraphemeEdges: Equatable, Sendable {
        /// The part of the cluster's text on the line, in UTF-16 code units from the start of the
        /// paragraph's text.
        package var textRange: Range<Int>

        /// The distance from the paragraph's left edge to the edge where the text starts.
        package var start: CGFloat

        /// The distance from the paragraph's left edge to the edge where the text ends.
        package var end: CGFloat

        /// The direction of the text, `.leftToRight` or `.rightToLeft`.
        package var writingDirection: NSWritingDirection

        /// The left and right edges of the cluster.
        package var extent: ClosedRange<CGFloat> { min(start, end)...max(start, end) }

        /// Returns how far a horizontal place is from the cluster, or 0 for one on it.
        package func distance(to x: CGFloat) -> CGFloat {
            max(0, extent.lowerBound - x, x - extent.upperBound)
        }
    }

    /// The line groups of a paragraph from the top, each read where the core keeps it.
    ///
    /// The collection keeps the display list. A line group takes one call of the core each time, so
    /// keep the one that you read from more than once.
    package struct LineGroups: RandomAccessCollection, Sendable {
        /// The core's display list, which is valid as long as ``owner``.
        private nonisolated(unsafe) let displayList: OpaquePointer

        /// The object that keeps the display list.
        private let owner: any AnyObject & Sendable

        fileprivate init(_ displayList: OpaquePointer, owner: any AnyObject & Sendable) {
            self.displayList = displayList
            self.owner = owner
        }

        package var startIndex: Int { 0 }

        package var endIndex: Int {
            var count = 0
            guard rmd_display_list_line_group_count(displayList, &count) == RMD_OK else {
                preconditionFailure("The core knows how many line groups each display list holds.")
            }
            return count
        }

        package subscript(position: Int) -> LineGroup {
            var bytes: UnsafePointer<UInt8>?
            var length = 0
            let status = rmd_display_list_line_group_bytes(displayList, position, &bytes, &length)
            guard status == RMD_OK, let bytes else {
                preconditionFailure(
                    "The display list holds \(endIndex) line groups and none at \(position)."
                )
            }
            return LineGroup(
                reading: LineGroupBytes(
                    borrowing: UnsafeBufferPointer(start: bytes, count: length),
                    owner: owner
                )
            )
        }
    }

    /// The core's display list, which is valid as long as ``owner``.
    private nonisolated(unsafe) let displayList: OpaquePointer

    /// The object that keeps the display list, which this value and its line groups share.
    private let owner: any AnyObject & Sendable

    /// The line groups of the paragraph, from the top.
    package var lineGroups: LineGroups {
        LineGroups(displayList, owner: owner)
    }

    /// Takes ownership of a display list from `rmd_display_list_create`, which stays until this
    /// value and every copy of its line groups are gone.
    init(taking displayList: OpaquePointer) {
        self.init(displayList, owner: DisplayListHandle(displayList))
    }

    /// Reads a display list that belongs to another object.
    ///
    /// - Parameters:
    ///   - displayList: The core's display list.
    ///   - owner: An object that frees the display list no earlier than its own `deinit`, which may
    ///     run on any thread.
    init(_ displayList: OpaquePointer, owner: any AnyObject & Sendable) {
        self.displayList = displayList
        self.owner = owner
    }

    /// Returns the position whose caret lies nearest a point.
    ///
    /// The point's height picks a line, the one whose band holds it, or the first or last line
    /// when the point lies above or below them all. A line's band reaches from the top of its box
    /// to the top of the next line. The caret on that line nearest the point's x wins. When several
    /// lie as near, the smallest offset wins, and of one offset's two positions the downstream one
    /// does. At the end of a line that wraps, the position is upstream. A paragraph without lines
    /// gives offset 0.
    ///
    /// - Throws: ``CoreFontState/Failure/status(_:)`` if a coordinate of the point is not a
    ///   number.
    package func closestPosition(to point: CGPoint) throws(CoreFontState.Failure) -> TextPosition {
        var position = RmdTextPosition()
        let status = rmd_display_list_closest_position(
            displayList,
            RmdPoint(x: Float(point.x), y: Float(point.y)),
            &position
        )
        guard status == RMD_OK else {
            throw .status(status)
        }
        return TextPosition(
            offset: Int(position.offset),
            affinity: position.affinity == RMD_AFFINITY_UPSTREAM ? .upstream : .downstream
        )
    }

    /// Returns the caret of a position, a rectangle 0 points wide that crosses its line's band and
    /// ink.
    ///
    /// An offset inside a grapheme cluster means the start of the cluster, or the start of the line
    /// when a line starts inside the cluster at or before the offset, and an offset past the end of
    /// the text means its end. The offset after a character that ends a line, such as a line feed,
    /// has its caret only at the start of the next line. Whitespace that hangs at the end of a
    /// left-to-right line, and a tab that ends the line's content and that no other content follows
    /// in visual order, have their carets no further right than the end of the line's box, where
    /// the tail indent puts it, or than the width when a head indent puts the box past it. That
    /// limit never moves a caret back past the right edge of the line's content or of a formula on
    /// it. A paragraph without lines gives `.zero`.
    ///
    /// - Throws: ``CoreFontState/Failure/status(_:)`` if the core fails.
    package func caretRect(for position: TextPosition) throws(CoreFontState.Failure) -> CGRect {
        var rect = RmdRect()
        let status = rmd_display_list_caret_rect(
            displayList,
            RmdTextPosition(
                offset: Self.offset(position.offset),
                affinity: position.affinity == .upstream
                    ? RMD_AFFINITY_UPSTREAM : RMD_AFFINITY_DOWNSTREAM
            ),
            &rect
        )
        guard status == RMD_OK else {
            throw .status(status)
        }
        return CGRect(rect)
    }

    /// Returns the rectangles that a selection of a range of the text covers.
    ///
    /// Each rectangle covers the selected grapheme clusters of one line that lie side by side and
    /// run in one direction, across the line's band. The rectangles come line by line in the
    /// order of the text, and from left to right on each line. Only the lines whose bands meet
    /// `visibleRect` and the lines that hold the range's ends give rectangles, so a selection of a
    /// long paragraph costs no more than the lines near `visibleRect`. When the range goes on past
    /// the end of a line, the rectangle at the line's end edge runs on to the width that the
    /// paragraph was laid out at, unless that width is infinite. When the range started on an
    /// earlier line and that width is finite, the selection also covers the line's indent, from
    /// the line's start edge back to the left edge, or on to that width on a right-to-left line.
    /// The rectangle at the line's start edge grows to cover it, or a rectangle of its
    /// own covers it when text that the range leaves out, text in the other direction or text
    /// that a negative advance reverses lies at the line's start. An empty range gives no
    /// rectangles.
    ///
    /// Most lines give one rectangle, and the call finds all of them again if there are more than it
    /// expected, so pass the number of lines that the range reaches if you know it.
    ///
    /// - Throws: ``CoreFontState/Failure/status(_:)`` if a value of `visibleRect` is not a
    ///   number.
    package func selectionRects(
        for range: Range<Int>,
        in visibleRect: CGRect,
        expectedLineCount lineCount: Int = 0
    ) throws(CoreFontState.Failure) -> [SelectionRect] {
        let rects = try Self.fetch(
            empty: RmdSelectionRect(),
            capacity: lineCount + 8
        ) { rects, capacity, count in
            rmd_display_list_selection_rects(
                displayList,
                Self.offset(range.lowerBound),
                Self.offset(range.upperBound),
                RmdRect(visibleRect),
                rects,
                capacity,
                count
            )
        }
        return rects.map { part in
            SelectionRect(
                rect: CGRect(part.rect),
                writingDirection: NSWritingDirection(part.direction),
                containsStart: part.contains_start,
                containsEnd: part.contains_end
            )
        }
    }

    /// Returns one rectangle for each line that a range of the text reaches.
    ///
    /// A rectangle spans the range's grapheme clusters on its line from the leftmost to the
    /// rightmost and crosses the line's band and ink, so it can frame a link or an accessibility
    /// element. Only the lines whose bands meet `visibleRect` give rectangles, in the order of the
    /// text. An empty range gives no rectangles.
    ///
    /// - Throws: ``CoreFontState/Failure/status(_:)`` if a value of `visibleRect` is not a
    ///   number.
    package func lineRects(
        for range: Range<Int>,
        in visibleRect: CGRect
    ) throws(CoreFontState.Failure) -> [CGRect] {
        try Self.fetch(empty: RmdRect()) { rects, capacity, count in
            rmd_display_list_line_rects(
                displayList,
                Self.offset(range.lowerBound),
                Self.offset(range.upperBound),
                RmdRect(visibleRect),
                rects,
                capacity,
                count
            )
        }
        .map(CGRect.init)
    }

    /// Returns the edges of every grapheme cluster of a line, in the order of the text.
    ///
    /// The rectangles that ``selectionRects(for:in:)`` gives for a range on the line lie at these
    /// edges when the range leaves out the character that ends the line. So one call places every
    /// link, background and strikethrough on the line, where a selection for each would walk the
    /// line each time.
    ///
    /// A line that continues across line groups gives the clusters of all its parts, whichever of
    /// them the indices name. The part of a cluster after a line start inside it counts as a
    /// cluster.
    ///
    /// - Parameters:
    ///   - line: The index of the line in its line group.
    ///   - group: The index in ``lineGroups`` of the line group that holds the line.
    /// - Returns: The line's clusters, with distances in points.
    /// - Throws: ``CoreFontState/Failure/status(_:)`` if the core fails.
    package func graphemeEdges(
        ofLine line: Int,
        inLineGroup group: Int
    ) throws(CoreFontState.Failure) -> [GraphemeEdges] {
        let length = lineGroups[group].line(at: line).textRange.count
        return try Self.fetch(empty: RmdGraphemeEdges(), capacity: length) {
            edges,
            capacity,
            count in
            rmd_display_list_grapheme_edges(displayList, group, line, edges, capacity, count)
        }
        .map { cluster in
            GraphemeEdges(
                textRange: Int(cluster.text_start)..<Int(cluster.text_end),
                start: CGFloat(cluster.start_x),
                end: CGFloat(cluster.end_x),
                writingDirection: NSWritingDirection(cluster.direction)
            )
        }
    }

    /// Returns the identities of the formulas that the display list lays out as their text, in
    /// the order of the text.
    ///
    /// A formula shows its text when the core cannot typeset it or its
    /// ``CoreFontState/Formula/showsSource`` is set. A host that finds an open formula here sets
    /// `showsSource` on it in each later layout of its parser's generation.
    ///
    /// - Throws: ``CoreFontState/Failure/status(_:)`` if the core refuses the call.
    package func formulasShownAsSource() throws(CoreFontState.Failure) -> [UInt32] {
        try Self.fetch(empty: 0) { identities, capacity, count in
            rmd_display_list_formulas_shown_as_source(displayList, identities, capacity, count)
        }
    }

    /// Returns the values that a call of the core writes to an array, calling it again with a
    /// larger array when the first one, which holds `capacity` values, was too small.
    private static func fetch<Value>(
        empty: Value,
        capacity: Int = 8,
        _ call: (UnsafeMutablePointer<Value>, Int, UnsafeMutablePointer<Int>) -> RmdStatus
    ) throws(CoreFontState.Failure) -> [Value] {
        var values = [Value](repeating: empty, count: max(1, capacity))
        var count = 0
        while true {
            let capacity = values.count
            let status = values.withUnsafeMutableBufferPointer { values in
                values.baseAddress.map { call($0, capacity, &count) } ?? RMD_INVALID_ARGUMENT
            }
            guard status == RMD_OK else {
                throw .status(status)
            }
            guard count > capacity else {
                return Array(values.prefix(count))
            }
            values = [Value](repeating: empty, count: count)
        }
    }

    /// Returns an offset as the core takes it, where an offset past the end means the end.
    private static func offset(_ offset: Int) -> UInt32 {
        UInt32(clamping: offset)
    }
}

extension RandomAccessCollection<CoreDisplayList.GraphemeEdges> where Index == Int {
    /// Returns the clusters that a range of the text covers, out of the clusters of one line in the
    /// order of the text.
    ///
    /// A range that starts inside a cluster covers it, and one that ends inside a cluster does not,
    /// as in ``CoreDisplayList/selectionRects(for:in:)``. A selection that starts or ends inside a
    /// typeset formula covers the whole formula, but this method does not extend a range that way,
    /// because the clusters do not tell which of them belong to a formula.
    ///
    /// - Parameter range: Offsets in UTF-16 code units from the start of the paragraph's text.
    /// - Returns: The covered clusters, which are none for a range on another line.
    package func covered(by range: Range<Int>) -> SubSequence {
        let first = partitioningIndex { $0.textRange.upperBound > range.lowerBound }
        let end = partitioningIndex { $0.textRange.upperBound > range.upperBound }
        return self[first..<Swift.max(first, end)]
    }

    /// Returns the left and right edges of each stretch of the clusters that lie side by side and
    /// run in one direction, from left to right.
    ///
    /// The clusters follow one another in the text of one line. A cluster whose end edge a
    /// negative advance puts before its start edge is a stretch of its own, as in
    /// ``CoreDisplayList/selectionRects(for:in:)``. Edges up to 0.001 points apart count as
    /// touching, in the `Float` arithmetic that the core compares them in.
    package func contiguousExtents() -> [ClosedRange<CGFloat>] {
        let tolerance: Float = 0.001
        func reaches(_ edge: CGFloat, _ other: CGFloat, in direction: NSWritingDirection) -> Bool {
            let (left, right) = direction == .rightToLeft ? (edge, other) : (other, edge)
            return Float(left) <= Float(right) + tolerance
        }
        var extents: [ClosedRange<CGFloat>] = []
        var last: (end: CGFloat, direction: NSWritingDirection, isReversed: Bool)?
        for cluster in self {
            let direction = cluster.writingDirection
            let isReversed = !reaches(cluster.end, cluster.start, in: direction)
            if let previous = last, let extent = extents.last,
                !isReversed, !previous.isReversed, direction == previous.direction,
                reaches(previous.end, cluster.start, in: direction),
                reaches(cluster.end, previous.end, in: direction)
            {
                let left = Swift.min(extent.lowerBound, cluster.extent.lowerBound)
                let right = Swift.max(extent.upperBound, cluster.extent.upperBound)
                extents[extents.count - 1] = left...right
            } else {
                extents.append(cluster.extent)
            }
            last = (cluster.end, direction, isReversed)
        }
        return extents.sorted { $0.lowerBound < $1.lowerBound }
    }
}

extension NSWritingDirection {
    fileprivate init(_ direction: RmdWritingDirection) {
        self = direction == RMD_WRITING_DIRECTION_RIGHT_TO_LEFT ? .rightToLeft : .leftToRight
    }
}

extension CGRect {
    fileprivate init(_ rect: RmdRect) {
        self.init(
            x: CGFloat(rect.x),
            y: CGFloat(rect.y),
            width: CGFloat(rect.width),
            height: CGFloat(rect.height)
        )
    }
}

extension RmdRect {
    /// Converts a rectangle after making its width and height nonnegative, as
    /// `CGRect.standardized` does, because the core reads a negative height as covering nothing.
    fileprivate init(_ rect: CGRect) {
        let rect = rect.standardized
        self.init(
            x: Float(rect.origin.x),
            y: Float(rect.origin.y),
            width: Float(rect.size.width),
            height: Float(rect.size.height)
        )
    }
}

/// A display list of the core, freed once nothing holds it.
///
/// It is `Sendable`, with its pointer `nonisolated(unsafe)`, because the core never changes a
/// display list once it creates it, and every call on one except the free call may run on any
/// thread at the same time as others. A ``CoreDisplayList`` that owns its display list and each of
/// its line groups hold the handle while they call the core or read the bytes of a line group. So
/// `deinit`, which frees the display list, runs only after the last call and read have ended, on
/// whichever thread lets go of the handle last.
private final class DisplayListHandle: Sendable {
    nonisolated(unsafe) let pointer: OpaquePointer

    init(_ pointer: OpaquePointer) {
        self.pointer = pointer
    }

    deinit {
        var pointer: OpaquePointer? = pointer
        _ = rmd_display_list_free(&pointer)
    }
}
