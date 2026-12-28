import CRorkMarkdown
import SwiftUI
import UIKit

/// Blocks that the core lays out, and the answers to what it asks about them.
///
/// The core goes through the elements of each block. It asks for the fonts and the style of a text,
/// lays the text out and hands over the lines, which the job turns into a ``LayoutFragment``. A job
/// belongs to one thread and runs once.
final class CoreLayoutJob: TextRequests {
    typealias Item = (work: DocumentLayout.Work, placement: DocumentLayout.Placement)
    typealias Simplification = CoreBlockLayout.Simplification

    /// What the texts of one block share besides their style.
    private struct Block {
        let index: Int

        /// The font state of every text that keeps its style, because a table row keeps the lines
        /// that it was measured on.
        let fonts: CoreFontState?

        /// The columns of a table, once a row lies in them.
        var columns: TableColumns?
    }

    private let items: [Item]
    private let width: CGFloat

    /// The style of each block, which ``LayoutStyle/quotingTables()`` changes for a table in a
    /// quote.
    private let styles: [CoreLayoutStyle]

    private let fonts: (Simplification) -> CoreFontState?
    private let shouldContinue: () -> Bool

    /// The block that the core last asked about.
    private var block: Block?

    /// The formulas that show their source in the latest block of the job, in no order and in
    /// ascending order, because the blocks of a document share them.
    private var sourceFormulas: (all: Set<UInt32>, sorted: [UInt32]) = ([], [])

    /// The colors by the numbers that the latest text has for them.
    private var colors: [UIColor] = []

    /// The colors of the lines of the latest text, which the core reads until it asks for others.
    private var codeColors = UnsafeMutableBufferPointer<RmdCodeColor>(start: nil, count: 0)

    /// Creates a job.
    ///
    /// - Parameters:
    ///   - items: The blocks, in the order that the core lays them out in.
    ///   - width: The width of the document in points.
    ///   - style: The style of the document.
    ///   - fonts: Returns the font state for a text that gives up part of its style, or `nil` to
    ///     leave out that way of simplifying a text.
    ///   - shouldContinue: Whether to go on. The core asks before each block, each element and each
    ///     row of a table that it measures.
    init(
        _ items: [Item],
        width: CGFloat,
        style: CoreLayoutStyle,
        fonts: @escaping (Simplification) -> CoreFontState?,
        while shouldContinue: @escaping () -> Bool
    ) {
        self.items = items
        self.width = width
        styles = items.map { item in
            item.work.table == nil || item.work.cardInsets.quoteRules.isEmpty
                ? style : CoreLayoutStyle(style.style.quotingTables())
        }
        self.fonts = fonts
        self.shouldContinue = shouldContinue
    }

    deinit {
        codeColors.deallocate()
    }

    /// Lays out the blocks.
    ///
    /// - Returns: What came of each block, without those that the job did not reach. The elements
    ///   of a block with a length that is not finite take no room, because the core refuses it.
    func run() -> [DocumentLayout.BlockLayoutResult] {
        var job: OpaquePointer?
        defer { _ = rmd_layout_job_free(&job) }
        guard rmd_layout_job_create(width, &job) == RMD_OK, let running = job else {
            return items.map(emptyResult)
        }
        let refused = items.indices.filter { index in
            guard add(items[index], style: styles[index].style, to: running) != RMD_OK else {
                return false
            }
            var empty = RmdLayoutJobBlock()
            _ = rmd_layout_job_add_block(running, &empty)
            return true
        }
        let hasImageRenderer = items.contains { $0.work.imageRenderer != nil }
        let status = withExtendedLifetime(self) {
            var callbacks = RmdLayoutCallbacks(
                context: Unmanaged.passUnretained(self).toOpaque(),
                sources: Self.sources,
                font: Self.font,
                formula_fonts: Self.formulaFonts,
                image_size: hasImageRenderer ? Self.imageSize : nil,
                bullet_bounds: Self.bulletBounds,
                sized_font: Self.sizedFont,
                splits_ligature: Self.splitsLigature,
                should_continue: Self.shouldContinue,
                make_fragment: Self.makeFragment,
                release: Self.release
            )
            return rmd_layout_job_run(running, &callbacks)
        }
        guard status == RMD_OK else {
            return items.map(emptyResult)
        }
        var results: [DocumentLayout.BlockLayoutResult] = []
        for index in items.indices {
            var block = RmdLaidOutBlock()
            guard rmd_layout_job_block(running, index, &block) == RMD_OK else {
                break
            }
            results.append(
                refused.contains(index) ? emptyResult(of: items[index]) : result(at: index, block)
            )
        }
        return results
    }

    /// Returns the result of a block that the core refused, whose elements take no room.
    private func emptyResult(of item: Item) -> DocumentLayout.BlockLayoutResult {
        DocumentLayout.BlockLayoutResult(
            item.work,
            firstElement: item.work.firstElement,
            fragments: item.work.elements.map { element in
                (shown: element, layout: CoreBlockLayout(emptyWithWidth: width), lineRuns: [])
            },
            table: nil
        )
    }

    /// Reads what the core made of a block.
    private func result(
        at index: Int,
        _ block: RmdLaidOutBlock
    ) -> DocumentLayout.BlockLayoutResult {
        let work = items[index].work
        let table = block.table.flatMap { try? CoreTableMeasures(taking: $0) }.map { measures in
            MeasuredTable(
                measures,
                rowCount: work.table?.rows.count ?? 0,
                padding: styles[index].style.table.cellPadding
            )
        }
        let objects = UnsafeBufferPointer(start: block.fragments, count: block.fragment_count)
        return DocumentLayout.BlockLayoutResult(
            work,
            firstElement: block.first_element,
            fragments: objects.enumerated().compactMap { offset, object in
                guard let object else {
                    return nil
                }
                let element = work.element(block.first_element + offset)
                if work.table != nil {
                    let row = Unmanaged<TableRowLayout>.fromOpaque(object).takeUnretainedValue()
                    return (element, row, [row.lines.indices])
                }
                let layout = Unmanaged<CoreBlockLayout>.fromOpaque(object).takeUnretainedValue()
                return (element, layout, layout.lineRuns(upTo: DocumentLayout.maximumTileHeight))
            },
            table: table
        )
    }

    /// Returns what the texts of a block share.
    private func block(at index: Int) -> Block {
        if let block, block.index == index {
            return block
        }
        let block = Block(index: index, fonts: fonts(.none))
        self.block = block
        return block
    }

    /// Starts the text of an element, and returns what the core builds it from.
    ///
    /// - Returns: The sources, or `nil` without a font state for this way of simplifying the text.
    private func start(
        _ index: Int,
        ofBlock blockIndex: Int,
        simplification: Simplification
    ) -> RmdTextSources? {
        let fonts = simplification == .none ? block(at: blockIndex).fonts : fonts(simplification)
        guard let fonts else {
            return nil
        }
        let work = items[blockIndex].work
        let style = styles[blockIndex].simplified(by: simplification)
        start(
            work.element(index).records,
            state: fonts,
            style: style,
            simplification: simplification,
            imageRenderer: work.imageRenderer
        )
        colors = style.colors
        let runs = work.codeColors.runs(ofElement: index, adding: &colors)
        codeColors.deallocate()
        codeColors = .allocate(capacity: runs.count)
        _ = codeColors.initialize(from: runs)
        return RmdTextSources(
            fonts: fonts.state,
            style: style.pointer,
            code_colors: codeColors.baseAddress,
            code_color_count: codeColors.count,
            shows_images: true
        )
    }

    /// Makes the fragment of an element that the core laid out.
    private func fragment(_ laidOut: RmdLaidOutElement) -> any LayoutFragment {
        let work = items[Int(laidOut.request.block)].work
        guard let table = laidOut.table else {
            let layout = layout(of: laidOut, width: width - work.cardInsets.right)
            if work.preparesDrawing {
                layout.prepareForDrawing()
            }
            return layout
        }
        let row = row(laidOut, in: columns(of: table, inBlock: Int(laidOut.request.block)))
        if work.preparesDrawing {
            row.prepareForDrawing()
        }
        return row
    }

    /// Returns the columns of a table, which its rows share.
    private func columns(of table: OpaquePointer, inBlock index: Int) -> TableColumns {
        var block = block(at: index)
        if let columns = block.columns {
            return columns
        }
        var contents = RmdTableContents()
        _ = rmd_table_measures_contents(table, &contents)
        let columns = TableColumns(contents, padding: styles[index].style.table.cellPadding)
        block.columns = columns
        self.block = block
        return columns
    }

    /// Makes the layout of a table row in the columns of its table.
    private func row(_ laidOut: RmdLaidOutElement, in columns: TableColumns) -> TableRowLayout {
        let records = items[Int(laidOut.request.block)].work.element(laidOut.request.index).records
        return TableRowLayout(
            block: layout(
                of: laidOut,
                width: columns.extent.upperBound,
                columns: columns
            ),
            columns: columns,
            style: styles[Int(laidOut.request.block)].style.table,
            isHeader: records.first { $0.kind == .row }.map { $0.flags & 1 != 0 } ?? false,
            height: laidOut.metrics.height
        )
    }

    /// Makes the layout of the lines of an element, or an empty one when the core refused its text.
    private func layout(
        of laidOut: RmdLaidOutElement,
        width: CGFloat,
        columns: TableColumns? = nil
    ) -> CoreBlockLayout {
        let simplification = Simplification(laidOut.simplification)
        let keepsStyle = simplification == .none
        let blockStyle = styles[Int(laidOut.request.block)]
        let isRow = laidOut.table != nil
        let fragment = laidOut.fragment.flatMap { try? CoreLayoutFragment(taking: $0) }
        let text = laidOut.text.flatMap { text in
            try? CoreAttributedText(
                taking: text,
                colors: isRow && keepsStyle ? blockStyle.colors : colors,
                images: isRow ? [] : images,
                renderer: isRow ? nil : imageRenderer
            )
        }
        guard let text, let fragment, columns?.widths.isEmpty != true,
            let style = keepsStyle ? blockStyle : style,
            let fonts = keepsStyle ? block(at: Int(laidOut.request.block)).fonts : state
        else {
            return CoreBlockLayout(emptyWithWidth: width)
        }
        let openFormulas = UnsafeBufferPointer(
            start: laidOut.open_formulas,
            count: laidOut.open_formula_count
        )
        let layout = try? CoreBlockLayout(
            text: text,
            fragment: fragment,
            metrics: laidOut.metrics,
            openFormulas: Array(openFormulas),
            records: items[Int(laidOut.request.block)].work.element(laidOut.request.index).records,
            style: style,
            width: width,
            fonts: fonts,
            simplification: simplification,
            columns: columns
        )
        return layout ?? CoreBlockLayout(emptyWithWidth: width)
    }
}

extension CoreLayoutJob {
    private static func job(at context: UnsafeMutableRawPointer) -> CoreLayoutJob {
        Unmanaged<CoreLayoutJob>.fromOpaque(context).takeUnretainedValue()
    }

    /// Starts the text of an element, or returns `false` when the text cannot become this simple.
    private static let sources: RmdTextSourcesCallback = {
        context,
        element,
        simplification,
        out in
        guard let job = context.map(job), let element = element?.pointee, let out,
            let sources = job.start(
                element.index,
                ofBlock: Int(element.block),
                simplification: Simplification(simplification)
            )
        else {
            return false
        }
        out.pointee = sources
        return true
    }

    /// Adds a font of a formula at another size to the state of the latest text.
    private static let sizedFont: RmdSizedFontCallback = { context, font, pointSize, out in
        guard let job = context.map(job), let out,
            let index = job.state?.sizedFont(of: font, pointSize: CGFloat(pointSize))
        else {
            return false
        }
        out.pointee = index
        return true
    }

    /// Asks Core Text whether it splits a ligature of the latest text.
    private static let splitsLigature: RmdSplitsLigatureCallback = {
        context,
        font,
        text,
        length,
        change in
        guard let state = context.map(job)?.state, let text else {
            return false
        }
        let characters = UnsafeBufferPointer(start: text, count: length)
        return state.splitsLigature(in: characters, at: change, font: font)
    }

    private static let shouldContinue: RmdShouldContinueCallback = { context in
        context.map(job)?.shouldContinue() ?? false
    }

    /// Gives the core a fragment to keep, which holds no view of the app.
    private static let makeFragment: RmdMakeFragmentCallback = { context, element, _ in
        guard let job = context.map(job), let element else {
            return nil
        }
        return Unmanaged.passRetained(job.fragment(element.pointee) as AnyObject).toOpaque()
    }

    /// Releases a fragment, which any thread may do.
    private static let release: RmdReleaseCallback = { fragment in
        guard let fragment else {
            return
        }
        Unmanaged<AnyObject>.fromOpaque(fragment).release()
    }

    /// Returns the elements of a block that the layout can reach, by their indexes in the block.
    ///
    /// An element with text is at least a point high. A frame that fills a height hands over no
    /// more elements than that, so that it takes no longer for a longer list.
    private static func reachedElements(of item: Item) -> Range<Int> {
        let (work, placement) = item
        let elements = work.firstElement..<work.endElement
        guard placement.isInFrame, work.table == nil, placement.end.isFinite else {
            return elements
        }
        let height = max(0, placement.end - placement.start).rounded(.up)
        let count = Int(min(height + 1, CGFloat(elements.count)))
        return placement.goesUp ? elements.suffix(count) : elements.prefix(count)
    }

    /// Adds a block to a job of the core.
    private func add(_ item: Item, style: LayoutStyle, to job: OpaquePointer) -> RmdStatus {
        let (work, placement) = item
        let range = Self.reachedElements(of: item)
        let reached = work.elements.dropFirst(range.lowerBound - work.firstElement)
        if sourceFormulas.all != work.sourceFormulas {
            sourceFormulas = (work.sourceFormulas, work.sourceFormulas.sorted())
        }
        return TextElement.withPointers(
            to: work.table?.rows ?? reached.prefix(range.count)
        ) { elements in
            elements.withUnsafeBufferPointer { elements in
                sourceFormulas.sorted.withUnsafeBufferPointer { formulas in
                    withPointer(to: placement.neighbor.map(RmdFragmentMetrics.init)) { neighbor in
                        withTable(of: work, style: style) { table in
                            var block = RmdLayoutJobBlock(
                                elements: elements.baseAddress,
                                element_count: elements.count,
                                first_element: range.lowerBound,
                                end_element: range.upperBound,
                                inset: work.cardInsets.leading,
                                source_formulas: formulas.baseAddress,
                                source_formula_count: formulas.count,
                                table: table,
                                neighbor: neighbor,
                                start: placement.start,
                                end: placement.end,
                                frame_row_count: placement.frameRowCount,
                                is_right_to_left: work.cardInsets.isRightToLeft,
                                goes_up: placement.goesUp,
                                has_time: !placement.isInFrame,
                                asks_host: true
                            )
                            return rmd_layout_job_add_block(job, &block)
                        }
                    }
                }
            }
        }
    }

    /// Calls a closure with what the rows of a table need besides themselves, or `nil` for another
    /// block.
    private func withTable<Result>(
        of work: DocumentLayout.Work,
        style: LayoutStyle,
        _ body: (UnsafePointer<RmdLayoutJobTable>?) -> Result
    ) -> Result {
        guard let table = work.table else {
            return body(nil)
        }
        let padding = style.table.cellPadding
        let (measuredRows, height): (RmdMeasuredRows, CGFloat) =
            switch work.tableMeasuring {
            case .everyRow: (RMD_MEASURED_ROWS_EVERY, 0)
            case .rows(let height): (RMD_MEASURED_ROWS_FILLING, height)
            case .none: (RMD_MEASURED_ROWS_SHORT, 0)
            }
        let shownHeights = table.shownHeights.map { Double($0) }
        return withExtendedLifetime(table) {
            shownHeights.withUnsafeBufferPointer { shownHeights in
                let values = RmdLayoutJobTable(
                    left: table.availableWidth.left,
                    right: table.availableWidth.right,
                    direction: table.availableWidth.isFilledFromRight.map {
                        $0
                            ? RMD_WRITING_DIRECTION_RIGHT_TO_LEFT
                            : RMD_WRITING_DIRECTION_LEFT_TO_RIGHT
                    } ?? RMD_WRITING_DIRECTION_NATURAL,
                    point_size: style.tableText.font.pointSize,
                    row_height: style.tableText.font.lineHeight + padding.top + padding.bottom,
                    cell_padding: RmdPadding(padding),
                    border_width: style.table.card.borderWidth,
                    earlier: table.measured?.measures.pointer,
                    unchanged_row_count: table.measured?.unchangedRowCount ?? 0,
                    shown: table.shown?.measures.pointer,
                    shown_heights: shownHeights.baseAddress,
                    shown_height_count: shownHeights.count,
                    first_shown_row: table.firstShownRow,
                    measured_rows: measuredRows,
                    filled_height: height
                )
                return withPointer(to: values, body)
            }
        }
    }
}

extension CodeColors {
    /// Returns the colors of the lines of an element for the core, and adds the colors that a style
    /// lacks to those that it has.
    fileprivate func runs(ofElement index: Int, adding colors: inout [UIColor]) -> [RmdCodeColor] {
        let count = TextElements.linesPerElement
        let lines = lines.dropFirst(index * count).prefix(count)
        guard lines.contains(where: { !$0.isEmpty }) else {
            return []
        }
        var numbers = NumberedValues(colors)
        var known: [Color: UInt32] = [:]
        var runs: [RmdCodeColor] = []
        for (line, parts) in lines.enumerated() {
            for part in parts {
                let number = known[part.color] ?? numbers.number(of: UIColor(part.color))
                known[part.color] = number
                runs.append(
                    RmdCodeColor(
                        line: UInt32(line),
                        start: UInt32(part.range.lowerBound),
                        end: UInt32(part.range.upperBound),
                        color: number
                    )
                )
            }
        }
        colors = numbers.values
        return runs
    }
}

/// Calls a closure with a pointer to a value, or with `nil` without one.
private func withPointer<Value, Result>(
    to value: Value?,
    _ body: (UnsafePointer<Value>?) -> Result
) -> Result {
    guard let value else {
        return body(nil)
    }
    return withUnsafePointer(to: value) { body($0) }
}

extension CoreBlockLayout.Simplification {
    /// Creates a value from the core's.
    fileprivate init(_ simplification: RmdSimplification) {
        switch simplification {
        case RMD_SIMPLIFICATION_NONE: self = .none
        case RMD_SIMPLIFICATION_SYSTEM_FONTS: self = .systemFonts
        default: self = .plainText
        }
    }
}

extension RmdFragmentMetrics {
    /// Creates the sizes of a fragment that decide how far another one lies from it, which is all
    /// that the core reads of the fragment beside a block's elements.
    fileprivate init(_ layout: any LayoutFragment) {
        self.init(
            height: layout.height,
            advance: layout.advance,
            leading_spacing: layout.leadingSpacing,
            ink: RmdSpan(layout.verticalInkExtent),
            clear_ink: RmdSpan(layout.clearInkExtent),
            first_baseline: .nan,
            can_overflow: layout.inkCanLeaveItsLine,
            is_wide: false
        )
    }
}

extension RmdSpan {
    fileprivate init(_ range: ClosedRange<CGFloat>?) {
        self.init(
            start: Double(range?.lowerBound ?? .infinity),
            end: Double(range?.upperBound ?? -.infinity)
        )
    }
}
