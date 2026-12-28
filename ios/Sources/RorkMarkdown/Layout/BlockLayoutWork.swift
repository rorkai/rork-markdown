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

        /// The columns of the rows that stay above the work's first element, or `nil` when the work
        /// always starts at its first element.
        ///
        /// When the table gets other columns, the work starts over from the first row.
        let shownColumns: TableColumns?

        /// The heights of the rows that the table shows from ``firstShownRow`` on.
        ///
        /// While a document streams, a row keeps at least this height, so that the text below it
        /// never moves up.
        let shownHeights: [CGFloat]
        let firstShownRow: Int

        /// Returns the least height of a row in new columns.
        ///
        /// It is 0 when the table starts to scroll. Its columns then widen once and the cells need
        /// fewer lines, so the earlier heights would leave blank space below them.
        func minimumHeight(ofRow row: Int, in columns: TableColumns) -> CGFloat {
            if let measured, columns.scrolls, !measured.columns.scrolls {
                return 0
            }
            let position = row - firstShownRow
            return shownHeights.indices.contains(position) ? shownHeights[position] : 0
        }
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
            table: TableLayout?
        ) {
            key = work.key
            version = work.version
            revision = work.revision
            previousRevision = work.previousRevision
            elementCount = work.elementCount
            self.firstElement = firstElement
            self.fragments = fragments
            self.table = table?.measured
            cardInsets = work.cardInsets
            keepsFragmentsAfter = work.keepsFragmentsAfter
            let end = work.keepsFragmentsAfter ? work.endElement : work.elementCount
            isComplete = firstElement + fragments.count == end && table?.fitsEveryRow ?? true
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

    /// Lays out each block from its first changed element, and stops after the current fragment
    /// once the task is canceled.
    @concurrent
    nonisolated static func layout(
        _ work: [Work],
        width: CGFloat,
        style: CoreLayoutStyle
    ) async -> sending [BlockLayoutResult] {
        var results: [BlockLayoutResult] = []
        for block in work {
            guard !Task.isCancelled else {
                break
            }
            results.append(layout(block, width: width, style: style) { _ in !Task.isCancelled })
        }
        return results
    }

    /// Lays out each block from its first fragment until its fragments reach a height in points.
    @concurrent
    nonisolated static func layout(
        _ work: [(work: Work, height: CGFloat)],
        width: CGFloat,
        style: CoreLayoutStyle
    ) async -> sending [BlockLayoutResult] {
        work.map { item in
            layout(item.work, width: width, style: style) { $0 < item.height }
        }
    }

    /// Lays out the fragments of a block from the first changed one, while `shouldContinue` returns
    /// `true` for the bottom of the fragments so far and the next fragment holds at most
    /// `maximumElementLength` UTF-16 code units of source.
    ///
    /// If `fragmentAbove` is not `nil`, the fragments follow it, and the bottom counts from its
    /// top, so the distance to the first fragment counts as ``distance(from:to:)`` places it.
    ///
    /// A table measures its changed rows first. If a frame waits for a long table, the columns fit
    /// some of the rows, and the result is not complete even when it holds every row. With a
    /// `maximumElementLength`, the layout of a table also stops once the frame has laid out
    /// ``TableLayout/largestFrameRowCount`` rows of it, and the next frame or job goes on from
    /// there. The `frameRowCount` rows that the frame laid out before count too. The layout stops
    /// before a row that the columns have no room for as well, which only a job can lay out.
    ///
    /// While a table measures its rows, it asks `shouldContinue` about a bottom of minus infinity,
    /// so that a deadline or a canceled task stops it and the height that a view shows does not.
    nonisolated static func layout(
        _ work: Work,
        width: CGFloat,
        style: CoreLayoutStyle,
        maximumElementLength: Int = .max,
        frameRowCount: Int = 0,
        after fragmentAbove: (any LayoutFragment)? = nil,
        while shouldContinue: (_ bottom: CGFloat) -> Bool = { _ in true }
    ) -> BlockLayoutResult {
        var fragments: [ElementLayoutResult] = []
        guard work.elements.first.map({ $0.sourceLength <= maximumElementLength }) ?? true else {
            return BlockLayoutResult(
                work,
                firstElement: work.firstElement,
                fragments: [],
                table: nil
            )
        }
        var table = tableLayout(
            of: work,
            width: width,
            style: style,
            showingEnd: false
        ) {
            shouldContinue(-.infinity)
        }
        guard work.table == nil || table != nil else {
            return BlockLayoutResult(
                work,
                firstElement: work.firstElement,
                fragments: [],
                table: nil
            )
        }
        var first = work.firstElement
        if let shown = work.table?.shownColumns, shown != table?.measured.columns {
            first = 0
        }
        let largestCount =
            maximumElementLength == .max
            ? .max : table.map { $0.largestFrameRowCount - frameRowCount } ?? .max
        var offset: CGFloat = 0
        while first + fragments.count < work.endElement, fragments.count < largestCount,
            fragments.last.map({ shouldContinue(offset + $0.layout.height) }) ?? true,
            work.element(first + fragments.count).sourceLength <= maximumElementLength,
            table?.hasRoom(forRow: first + fragments.count) ?? true
        {
            let fragment = layoutFragment(
                first + fragments.count,
                of: work,
                table: table,
                width: width,
                style: style
            )
            if let previous = fragments.last?.layout ?? fragmentAbove {
                offset += Self.distance(from: previous, to: fragment.layout)
            }
            fragments.append(fragment)
        }
        return BlockLayoutResult(work, firstElement: first, fragments: fragments, table: table)
    }

    /// Lays out the fragments of a block from the last one toward the first, while `shouldContinue`
    /// returns `true` for the height of the fragments so far and the next fragment holds at most
    /// `maximumElementLength` UTF-16 code units of source.
    ///
    /// The height reaches from the top of the fragments so far to the top of `fragmentBelow`, the
    /// fragment below them. If `fragmentBelow` is `nil`, no fragment follows, and the height
    /// reaches to the bottom of the work's last fragment. The layout of a table also stops once the
    /// frame has laid out ``TableLayout/largestFrameRowCount`` rows of it, with the `frameRowCount`
    /// rows that it laid out before, and at a row that the columns have no room for.
    nonisolated static func layoutBackward(
        _ work: Work,
        width: CGFloat,
        style: CoreLayoutStyle,
        maximumElementLength: Int,
        frameRowCount: Int,
        fragmentBelow: (any LayoutFragment)?,
        while shouldContinue: (_ height: CGFloat) -> Bool
    ) -> BlockLayoutResult {
        var fragments: [ElementLayoutResult] = []
        var first = work.endElement
        guard work.elements.last.map({ $0.sourceLength <= maximumElementLength }) ?? true else {
            return BlockLayoutResult(work, firstElement: first, fragments: [], table: nil)
        }
        var table = tableLayout(
            of: work,
            width: width,
            style: style,
            showingEnd: true
        )
        guard work.table == nil || table != nil else {
            return BlockLayoutResult(work, firstElement: first, fragments: [], table: nil)
        }
        let largestCount = table.map { $0.largestFrameRowCount - frameRowCount } ?? .max
        var height: CGFloat = 0
        var below = fragmentBelow
        while first > work.firstElement, fragments.count < largestCount, shouldContinue(height),
            work.element(first - 1).sourceLength <= maximumElementLength,
            table?.hasRoom(forRow: first - 1) ?? true
        {
            first -= 1
            let fragment = layoutFragment(first, of: work, table: table, width: width, style: style)
            height +=
                below.map { distance(from: fragment.layout, to: $0) } ?? fragment.layout.height
            below = fragment.layout
            fragments.append(fragment)
        }
        fragments.reverse()
        return BlockLayoutResult(work, firstElement: first, fragments: fragments, table: table)
    }

    /// Finds the columns of a table, as the work's ``Work/tableMeasuring`` says.
    ///
    /// An estimate measures as many rows as one line of text in each of them would need to fill the
    /// height, from the first row of the work on or up to its last one.
    ///
    /// The text of a table in a quote looks as ``LayoutStyle/quotingTables()`` describes.
    ///
    /// - Returns: `nil` for a block other than a table, for a long table that the work leaves to a
    ///   later layout, for one whose header row alone is too long for a frame, and when
    ///   `shouldContinue` returns `false` before a row.
    private nonisolated static func tableLayout(
        of work: Work,
        width: CGFloat,
        style: CoreLayoutStyle,
        showingEnd: Bool,
        while shouldContinue: () -> Bool = { true }
    ) -> TableLayout? {
        guard let table = work.table else {
            return nil
        }
        let style =
            work.cardInsets.quoteRules.isEmpty
            ? style : CoreLayoutStyle(style.style.quotingTables())
        var shown: [Int]?
        if case .rows(let height) = work.tableMeasuring {
            let padding = style.style.table.cellPadding
            let lineHeight = style.style.tableText.font.lineHeight
            let rowHeight = lineHeight + padding.top + padding.bottom
            let mostRows = min(height / max(1, rowHeight), CGFloat(largestSampledScreen))
            let rows = work.firstElement..<work.endElement
            let count = Int(max(0, mostRows).rounded(.up))
            shown = showingEnd ? rows.suffix(count).reversed() : Array(rows.prefix(count))
        }
        return TableLayout(
            elements: table.rows,
            earlier: table.measured,
            availableWidth: table.availableWidth,
            style: style,
            sourceFormulas: work.sourceFormulas,
            showing: shown,
            maximumRowLength: work.tableMeasuring == .everyRow ? nil : largestSynchronousElement,
            while: shouldContinue
        )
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

    /// Lays out an element that is not a table row with the core.
    ///
    /// The text gives up its look while the core refuses it, as
    /// ``CoreFontState/simplifyingOnFailure(_:)`` describes. Text that the core still refuses takes
    /// no room.
    @inline(never)
    private nonisolated static func coreLayout(
        of records: ElementRecords,
        width: CGFloat,
        style: CoreLayoutStyle,
        inset: CGFloat = 0,
        codeColors: CodeColors = CodeColors(),
        firstCodeLine: Int = 0,
        sourceFormulas: Set<UInt32> = [],
        imageRenderer: ImageRenderer? = nil
    ) -> CoreBlockLayout {
        CoreFontState.simplifyingOnFailure { fonts, simplification in
            try CoreBlockLayout(
                records: records,
                style: style,
                width: width,
                fonts: fonts,
                inset: inset,
                codeColors: codeColors,
                firstCodeLine: firstCodeLine,
                sourceFormulas: sourceFormulas,
                imageRenderer: imageRenderer,
                simplification: simplification
            )
        } ?? CoreBlockLayout(emptyWithWidth: width)
    }

    /// Lays out the fragment at an index in a block, in the columns of `table` if it is a table
    /// row.
    private nonisolated static func layoutFragment(
        _ index: Int,
        of work: Work,
        table: TableLayout?,
        width: CGFloat,
        style: CoreLayoutStyle
    ) -> ElementLayoutResult {
        let element = work.element(index)
        if let table {
            let height =
                work.table?.minimumHeight(ofRow: index, in: table.measured.columns) ?? 0
            let row = table.row(index, minimumHeight: height)
            if work.preparesDrawing {
                row.prepareForDrawing()
            }
            return (element, row, [row.lines.indices])
        }
        let layout = coreLayout(
            of: element.records,
            width: width - work.cardInsets.right,
            style: style,
            inset: work.cardInsets.left,
            codeColors: work.codeColors,
            firstCodeLine: index * TextElements.linesPerElement,
            sourceFormulas: work.sourceFormulas,
            imageRenderer: work.imageRenderer
        )
        if work.preparesDrawing {
            layout.prepareForDrawing()
        }
        return (element, layout, layout.lineRuns(upTo: maximumTileHeight))
    }
}
