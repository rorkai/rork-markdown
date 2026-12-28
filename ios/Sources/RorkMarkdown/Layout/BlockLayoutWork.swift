import UIKit

extension DocumentLayout {
    struct Work: Sendable {
        let key: Key
        let version: UInt64
        let revision: UInt64
        let previousRevision: UInt64?
        let elementCount: Int
        let firstElement: Int

        /// The elements of the block to lay out, from ``firstElement`` to the end or to an element
        /// that the work stops before.
        ///
        /// Work for a layout on the main actor shares the storage of the block's elements. Work for
        /// a layout job holds a copy, because the block's elements can change while the job runs.
        let elements: ArraySlice<TextElement>

        /// The colors of the lines of a code block.
        let codeColors: CodeColors

        /// Where the card of a code block or a table inside lists and quotes lies.
        let cardInsets: CardInsets

        /// Whether the layout calls ``CoreBlockLayout/prepareForDrawing()`` on each fragment.
        let preparesDrawing: Bool

        /// The formulas that keep their source, as ``DocumentLayout/formulasShownAsSource`` holds
        /// them.
        let sourceFormulas: Set<UInt32>

        /// The renderer that gives the boxes of images their sizes, or `nil` to show the
        /// alternative text of every image.
        let imageRenderer: ImageRenderer?

        /// What the rows of a table need besides their own elements, or `nil` for another block.
        let table: TableWork?

        /// How much of a long table the layout may measure.
        let tableMeasuring: TableMeasuring

        /// Whether the block keeps the layouts of the elements after ``elements``, which did not
        /// change.
        let keepsFragmentsAfter: Bool

        /// The index in the block after the last of ``elements``.
        var endElement: Int { firstElement + elements.count }

        /// Returns the element at an index in the block, which is one of ``elements`` or any row of
        /// a table.
        func element(_ index: Int) -> TextElement {
            if let table {
                return table.rows[table.rows.startIndex + index]
            }
            return elements[elements.startIndex + index - firstElement]
        }
    }

    /// How a layout finds the columns of a table with more changed rows than a frame has time to
    /// measure.
    enum TableMeasuring: Equatable {
        /// It measures every changed row.
        case everyRow

        /// It estimates the columns from some rows, because a frame waits for the rows that fill a
        /// height in points.
        case rows(height: CGFloat)

        /// It leaves the table to a later layout.
        case none
    }

    /// What laying out some rows of a table needs, because the text of every row sets the widths
    /// of the columns.
    struct TableWork: Sendable {
        /// Every row of the table.
        let rows: ArraySlice<TextElement>

        /// The part of the document's width that the table can take.
        let availableWidth: AvailableTableWidth

        /// The measures from the table's latest layout, or `nil` without one in the same style.
        let measured: MeasuredTable?

        /// The measures of the rows that stay above the work's first element, or `nil` when the
        /// work always starts at its first element.
        ///
        /// When the table gets other columns, the work starts over from the first row.
        let shown: MeasuredTable?

        /// The heights of the rows that the table shows from ``firstShownRow`` on.
        ///
        /// While a document streams, a row keeps at least this height, so that the text below it
        /// never moves up.
        let shownHeights: [CGFloat]
        let firstShownRow: Int
    }

    /// An element with its fragment and the runs of lines that its tiles draw.
    typealias ElementLayoutResult = (
        shown: TextElement, layout: any LayoutFragment, lineRuns: [Range<Int>]
    )

    struct BlockLayoutResult {
        let key: Key
        let version: UInt64
        let revision: UInt64
        let previousRevision: UInt64?
        let elementCount: Int
        let firstElement: Int
        let fragments: [ElementLayoutResult]

        /// The columns that the rows of a table lie in.
        let table: MeasuredTable?

        /// Where the card of a code block or a table inside lists and quotes lies.
        let cardInsets: CardInsets

        /// Whether the block keeps the layouts of the elements after ``fragments``, which did not
        /// change.
        let keepsFragmentsAfter: Bool

        init(
            _ work: Work,
            firstElement: Int,
            fragments: [ElementLayoutResult],
            table: MeasuredTable?
        ) {
            key = work.key
            version = work.version
            revision = work.revision
            previousRevision = work.previousRevision
            elementCount = work.elementCount
            self.firstElement = firstElement
            self.fragments = fragments
            self.table = table
            cardInsets = work.cardInsets
            keepsFragmentsAfter = work.keepsFragmentsAfter
            let end = work.keepsFragmentsAfter ? work.endElement : work.elementCount
            isComplete = firstElement + fragments.count == end && table?.isEstimate != true
        }

        /// Gives a block of the document the layout that another document made for the same work.
        init(_ work: Work, _ block: RecentBlockLayouts.Block) {
            key = work.key
            version = work.version
            revision = work.revision
            previousRevision = work.previousRevision
            elementCount = work.elementCount
            firstElement = work.firstElement
            fragments = zip(work.elements, block.fragments).map { element, fragment in
                (shown: element, layout: fragment.layout, lineRuns: fragment.lineRuns)
            }
            table = block.table
            cardInsets = work.cardInsets
            keepsFragmentsAfter = work.keepsFragmentsAfter
            isComplete = true
        }

        /// Whether the block needs no other layout, because every fragment is laid out or stays and
        /// the columns of a table fit every row.
        let isComplete: Bool
    }

    /// Where the fragments of some work go, which decides where the layout of the work stops.
    struct Placement {
        /// Whether the layout goes from the last element up instead of from the first one down.
        var goesUp = false

        /// The fragment above the elements, or the one below them if the layout goes up.
        var neighbor: (any LayoutFragment)?

        /// The place in points that the heights of the fragments count from.
        var start: CGFloat = 0

        /// The layout goes on while its fragments end above this place in points.
        var end: CGFloat = .infinity

        /// How many rows of the table the frame laid out before.
        var frameRowCount = 0

        /// Whether a frame waits for the layout.
        ///
        /// It then stops before an element that is too long for the main actor, after the rows of a
        /// table that a frame has time for, and before a row that estimated columns have no room
        /// for. A job goes on from there.
        var isInFrame = false
    }

    /// Lays out each block from its first changed element, and stops after the current fragment
    /// once the task is canceled.
    @concurrent
    nonisolated static func layout(
        _ work: [Work],
        width: CGFloat,
        style: CoreLayoutStyle
    ) async -> sending [BlockLayoutResult] {
        layout(items: work.map { ($0, Placement()) }, width: width, style: style) {
            !Task.isCancelled
        }
    }

    /// Lays out each block from its first fragment until its fragments reach a height in points.
    @concurrent
    nonisolated static func layout(
        _ work: [(work: Work, height: CGFloat)],
        width: CGFloat,
        style: CoreLayoutStyle
    ) async -> sending [BlockLayoutResult] {
        layout(
            items: work.map { ($0.work, Placement(end: $0.height)) },
            width: width,
            style: style
        )
    }

    /// Lays out one block while its fragments fit their place and `shouldContinue` returns `true`.
    ///
    /// A table measures its changed rows first. If a frame waits for a long table, the columns fit
    /// some of the rows, and the result is not complete even when it holds every row.
    nonisolated static func layout(
        _ work: Work,
        at placement: Placement,
        width: CGFloat,
        style: CoreLayoutStyle,
        while shouldContinue: () -> Bool = { true }
    ) -> BlockLayoutResult {
        let results = layout(
            items: [(work, placement)],
            width: width,
            style: style,
            while: shouldContinue
        )
        return results.first
            ?? BlockLayoutResult(
                work,
                firstElement: placement.goesUp ? work.endElement : work.firstElement,
                fragments: [],
                table: nil
            )
    }

    /// Lets the core lay out some blocks.
    ///
    /// - Returns: The result of each block that the layout reached while `shouldContinue` returned
    ///   `true`.
    private nonisolated static func layout(
        items: [CoreLayoutJob.Item],
        width: CGFloat,
        style: CoreLayoutStyle,
        while shouldContinue: () -> Bool = { true }
    ) -> [BlockLayoutResult] {
        withoutActuallyEscaping(shouldContinue) { shouldContinue in
            CoreLayoutJob(
                items,
                width: width,
                style: style,
                fonts: CoreFontState.forLayout(simplifiedBy:),
                while: shouldContinue
            ).run()
        }
    }

    /// Returns the distance in points from the top of a fragment of a block to the top of the
    /// fragment after it.
    ///
    /// The distance is the upper fragment's ``LayoutFragment/advance`` and the lower fragment's
    /// ``LayoutFragment/leadingSpacing``. When the ink of either of them can leave its line, it
    /// grows by whole points where the lower fragment's ink would reach more than 1/64 point into
    /// the upper fragment's ink, as ``CoreBlockLayout`` keeps the ink of its paragraphs apart. Only
    /// the ink in their ``LayoutFragment/clearInkExtent`` counts. Two rows of a table keep their
    /// distance.
    nonisolated static func distance(
        from upper: any LayoutFragment,
        to lower: any LayoutFragment
    ) -> CGFloat {
        let distance = upper.advance + lower.leadingSpacing
        return distance + inkClearance(from: upper, to: lower, distance: distance)
    }

    /// Returns the whole points that a fragment moves down by so that its ink stays clear of the
    /// ink of the fragment above it, as ``distance(from:to:)`` describes.
    ///
    /// - Parameters:
    ///   - upper: The fragment above.
    ///   - lower: The fragment that moves.
    ///   - distance: The distance in points from the top of the upper fragment to the top of the
    ///     lower one before the move.
    /// - Returns: 0 when the ink of neither fragment can leave its line, when either has no ink to
    ///   keep clear of, or when the ink keeps apart already.
    private nonisolated static func inkClearance(
        from upper: any LayoutFragment,
        to lower: any LayoutFragment,
        distance: CGFloat
    ) -> CGFloat {
        guard upper.inkCanLeaveItsLine || lower.inkCanLeaveItsLine,
            let upperInk = upper.clearInkExtent,
            let lowerInk = lower.clearInkExtent
        else {
            return 0
        }
        return clearance(overlap: upperInk.upperBound - (distance + lowerInk.lowerBound))
    }

    /// The most in points that drawing can move the ink of a line down.
    ///
    /// Drawing puts a line on the next whole pixel, which lies up to half a point lower at 2 pixels
    /// per point.
    nonisolated static let drawingShift: CGFloat = 0.5

    /// How far a line's box may lie outside a tile for it to draw the line, in points, because a
    /// line's ink can reach past its box.
    nonisolated static let lineReach: CGFloat = 48

    /// Returns the whole points that end an overlap of ink, which may be up to
    /// ``CoreBlockLayout/inkTolerance`` deep, or 0 when the ink does not overlap.
    nonisolated static func clearance(overlap: CGFloat) -> CGFloat {
        let tolerance = CoreBlockLayout.inkTolerance
        return overlap > tolerance ? (overlap - tolerance).rounded(.up) : 0
    }
}
