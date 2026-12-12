package import UIKit

/// A laid-out unit of a reply and where it sits.
package struct PlacedUnit {
    /// A number that no other unit of the reply has, which changes each time the unit lays out
    /// again.
    package let serial: UInt64

    /// The unit's layout.
    package let layout: BlockLayout

    /// Runs of the layout's lines, each at most ``ReplyLayout/maximumTileHeight`` tall.
    package let lineRuns: [Range<Int>]

    /// The distance in points from the top of the reply to the top of the unit.
    package let top: CGFloat

    /// Whether the unit belongs to a heading.
    package let isHeading: Bool
}

/// The layout of one reply, kept up to date as patches change its blocks.
///
/// The reply splits each block into units, as ``LayoutUnits`` describes, and stacks the units from
/// top to bottom. After a patch, only the units from the first changed one to the end of each
/// changed block lay out again. That work runs off the main actor, one job at a time. Changes that
/// arrive while a job runs go into the next job together, and a unit keeps its earlier layout
/// until its new one is ready.
///
/// Until a reply is first laid out, its blocks have heights estimated from the length of their
/// text. A view that is about to show the reply calls ``layOutFirstScreen(in:)``, which lays out
/// the units in the visible area on the main actor, so the first frame already shows text. While
/// ``synchronousBudget`` lasts, it lays out more units from the top. One job lays out the rest and
/// swaps in their exact heights at once.
///
/// Every change reports how far it moved the content at ``anchor``, so that a scroll view can keep
/// the content the reader is looking at where it is.
@MainActor
package final class ReplyLayout {
    /// The largest height in points of a run of lines that draws as one tile.
    package nonisolated static let maximumTileHeight: CGFloat = 512

    /// The most UTF-16 code units of source in a unit that a first layout lays out on the main
    /// actor.
    ///
    /// A longer unit, such as a paragraph several screens long, waits for the next job, so that
    /// one unit cannot stall a frame.
    package nonisolated static let largestSynchronousUnit = 2_048

    /// The width in points that the text wraps at.
    package private(set) var width: CGFloat

    /// The fonts, colours and spacing of the reply.
    package private(set) var style: LayoutStyle

    /// The height in points of the whole reply, with estimated heights for blocks that are not
    /// laid out yet.
    package private(set) var height: CGFloat = 0

    /// How long the first layout may run on the main actor beyond the visible units.
    ///
    /// Replies that first appear within a frame of each other share this time, so that a
    /// collection view showing several of them at once stalls for about one budget.
    package var synchronousBudget: Duration = .milliseconds(4)

    /// The distance in points from the top of the reply to the content that should stay in place,
    /// such as the top of the visible area.
    package var anchor: CGFloat = 0

    /// Called after the layout changes, with the distance in points that the content at
    /// ``anchor`` moved down.
    ///
    /// The ``MarkdownSurfaceView`` that showed the reply last sets this, and no view clears it.
    /// A collection view can reuse a cell after another cell has started to show the same reply,
    /// and clearing it then would stop the visible cell from updating.
    package var onChange: ((_ anchorShift: CGFloat) -> Void)?

    private var entries: [Entry] = []
    private var positions: [Key: Int] = [:]
    private var blockCount = 0
    private var plainTextStarts: [Int] = []
    private var plainTextEnd = 0
    private var pending: [Key: Int] = [:]
    private var isLayingOut = false
    private var hasLaidOut = false
    private var hasLaidOutFirstScreen = false
    private var layoutGeneration: UInt64 = 0
    private var nextSerial: UInt64 = 1
    private var nextVersion: UInt64 = 1
    private var idleWaiters: [CheckedContinuation<Void, Never>] = []

    /// The lines of plain text in one block of the plain text tail.
    private static let plainTextLinesPerBlock = 32

    /// The end of the time that first layouts share, or `nil` before the first one.
    private static var sharedFirstLayoutDeadline: ContinuousClock.Instant?

    /// Names a block of the reply or a block of its plain text tail, whose ids could match.
    private struct Key: Hashable {
        var id: UInt64
        var isPlainText = false
    }

    private struct Entry {
        let key: Key

        /// Tells this entry apart from an earlier one with the same block id.
        let version: UInt64

        /// Counts the changes to ``block``.
        var revision: UInt64 = 0

        /// The revision whose layout the units show, or `nil` before the first layout.
        var laidOutRevision: UInt64?
        var block: PatchBlock
        var source: SourceSpan
        var plan: LayoutUnits?
        var units: [Unit] = []

        /// The index in ``plan`` of the first of ``units``, which is more than 0 while the units
        /// above it have only an estimated height.
        var firstUnitIndex = 0

        /// Whether the block has units that are not laid out.
        var isPartial = false

        /// The estimated height in points of the part of the block below its units, or of the whole
        /// block before it has units.
        var estimate: CGFloat = 0
        var top: CGFloat = 0

        var height: CGFloat {
            (units.last.map { $0.offset + $0.layout.height } ?? 0) + estimate
        }
    }

    private struct Unit {
        let serial: UInt64
        let layout: BlockLayout
        let lineRuns: [Range<Int>]

        /// The distance in points from the top of the block.
        var offset: CGFloat = 0
    }

    private struct Work: Sendable {
        let key: Key
        let version: UInt64
        let revision: UInt64
        let previousRevision: UInt64?
        let block: PatchBlock
        let source: SourceSpan
        let firstChangedRecord: Int
        var previousPlan: LayoutUnits?
    }

    private struct LaidOutBlock {
        let key: Key
        let version: UInt64
        let revision: UInt64
        let previousRevision: UInt64?
        let plan: LayoutUnits
        let firstUnit: Int
        let units: [(layout: BlockLayout, lineRuns: [Range<Int>])]

        var isComplete: Bool {
            firstUnit + units.count == plan.count
        }
    }

    private enum AnchorLocation {
        /// The anchor is inside a block, at a distance below the top of the block or of one of
        /// its units, which the unit's index in the block's plan names.
        case inside(y: CGFloat, key: Key, version: UInt64, unit: Int?, distance: CGFloat)

        /// The anchor is below the reply, so it moves with the reply's height.
        case below(height: CGFloat)
    }

    /// Starts each layout job on the main actor some time after the reply asks for it.
    private let schedule: JobScheduler

    /// A function that runs the start of a layout job on the main actor later, such as in a new
    /// task.
    package typealias JobScheduler =
        @MainActor (
            _ start: @escaping @MainActor @Sendable () -> Void
        ) -> Void

    /// Creates an empty reply.
    ///
    /// - Parameters:
    ///   - width: The width in points that the text wraps at.
    ///   - style: The fonts, colours and spacing of the reply.
    ///   - schedule: Runs the start of each layout job later. A job takes the blocks that wait
    ///     for layout when it starts, so blocks that a first layout lays out before then stay out
    ///     of it. Tests pass their own function to choose that moment.
    package init(
        width: CGFloat,
        style: LayoutStyle,
        schedule: @escaping JobScheduler = { start in Task { start() } }
    ) {
        self.width = width
        self.style = style
        self.schedule = schedule
    }

    /// Applies the changes of one patch, or the text that an append adds to a plain text tail.
    ///
    /// The reply keeps a copy of each changed block and of its part of the source, and nothing
    /// else of `blocks` or `source`.
    ///
    /// - Parameters:
    ///   - changes: The changes that the patch made, or no changes after an append.
    ///   - blocks: The blocks of the reply in document order after the patch.
    ///   - source: The reply's source as UTF-16 code units.
    ///   - plainTextFrom: The UTF-16 offset from which the reply shows its source as plain text, or
    ///     `nil` when it has no plain text tail.
    package func apply(
        _ changes: PatchChanges,
        blocks: [PatchBlock],
        source: [UInt16],
        plainTextFrom: UInt32?
    ) {
        let anchorLocation = locateAnchor()
        var firstMoved = 0
        if changes.isFullReplacement || !mirrors(blocks, after: changes) {
            replaceBlocks(with: blocks, source: source)
        } else {
            firstMoved = min(
                removeBlocks(changes.removedBlocks),
                insertBlocks(changes.changedBlocks, from: blocks, source: source)
            )
            let changed = changes.changedBlocks.compactMap { id, record in
                positions[Key(id: id)].map { (index: $0, record: record) }
            }
            if changed.allSatisfy({
                $0.index < blockCount && blocks[$0.index].id == entries[$0.index].key.id
            }) {
                for (index, record) in changed {
                    update(at: index, to: blocks[index], source: source, from: record)
                }
            } else {
                replaceBlocks(with: blocks, source: source)
                firstMoved = 0
            }
        }
        firstMoved = min(firstMoved, updatePlainText(from: plainTextFrom, source: source))
        restack(from: firstMoved)
        report(anchorLocation)
        startJob()
    }

    /// Returns once every change applied so far is laid out.
    package func laidOut() async {
        guard isLayingOut || !pending.isEmpty else {
            return
        }
        await withCheckedContinuation { idleWaiters.append($0) }
    }

    /// Lays out the whole reply again at a new width.
    package func setWidth(_ width: CGFloat) {
        guard width != self.width else {
            return
        }
        self.width = width
        layOutEverythingAgain()
    }

    /// Lays out the whole reply again with new fonts, colours or spacing.
    package func setStyle(_ style: LayoutStyle) {
        self.style = style
        layOutEverythingAgain()
    }

    /// Finds the laid-out units that overlap an area of the reply.
    ///
    /// - Parameter rect: The area to look in, in points from the top of the reply.
    /// - Returns: The units from top to bottom. Blocks that wait for their first layout have none.
    package func units(in rect: CGRect) -> [PlacedUnit] {
        var placed: [PlacedUnit] = []
        var index = entries.partitioningIndex { $0.top + $0.height > rect.minY }
        while index < entries.count, entries[index].top < rect.maxY {
            let entry = entries[index]
            var unit = entry.units.partitioningIndex {
                entry.top + $0.offset + $0.layout.height > rect.minY
            }
            while unit < entry.units.count, entry.top + entry.units[unit].offset < rect.maxY {
                placed.append(place(entry.units[unit], of: entry))
                unit += 1
            }
            index += 1
        }
        return placed
    }

    /// Returns every laid-out unit from top to bottom.
    package func allUnits() -> [PlacedUnit] {
        entries.flatMap { entry in entry.units.map { place($0, of: entry) } }
    }

    /// Finds the link at a point.
    ///
    /// - Parameter point: The point in points from the top-left corner of the reply.
    /// - Returns: The link whose text covers the point, or `nil` when no link does.
    package func link(at point: CGPoint) -> LinkArea? {
        for unit in units(in: CGRect(x: point.x, y: point.y, width: 0, height: 0)) {
            let local = CGPoint(x: point.x, y: point.y - unit.top)
            if let link = unit.layout.links.first(where: { link in
                link.frames.contains { $0.contains(local) }
            }) {
                return link
            }
        }
        return nil
    }

    private func place(_ unit: Unit, of entry: Entry) -> PlacedUnit {
        PlacedUnit(
            serial: unit.serial,
            layout: unit.layout,
            lineRuns: unit.lineRuns,
            top: entry.top + unit.offset,
            isHeading: entry.block.records.first?.kind == .heading
        )
    }

    /// Returns whether the entries hold the blocks that the patch kept, in the order of `blocks`.
    private func mirrors(_ blocks: [PatchBlock], after changes: PatchChanges) -> Bool {
        let removed = changes.removedBlocks.count { positions[Key(id: $0)] != nil }
        let inserted = changes.changedBlocks.keys.count { positions[Key(id: $0)] == nil }
        return blockCount - removed + inserted == blocks.count
    }

    private func update(at index: Int, to block: PatchBlock, source: [UInt16], from record: Int) {
        entries[index].block = block
        entries[index].source = Self.span(of: block, in: source)
        entries[index].revision += 1
        let key = entries[index].key
        pending[key] = min(pending[key] ?? record, record)
    }

    private func replaceBlocks(with blocks: [PatchBlock], source: [UInt16]) {
        var replacement: [Entry] = []
        replacement.reserveCapacity(blocks.count)
        layoutGeneration += 1
        var replacementPending: [Key: Int] = [:]
        for block in blocks {
            let key = Key(id: block.id)
            let span = Self.span(of: block, in: source)
            if let index = positions[key] {
                var entry = entries[index]
                entry.block = block
                entry.source = span
                entry.revision += 1
                replacement.append(entry)
            } else {
                replacement.append(makeEntry(key: key, block: block, source: span))
            }
            replacementPending[key] = 0
        }
        entries = replacement
        blockCount = blocks.count
        plainTextStarts = []
        plainTextEnd = 0
        pending = replacementPending
        positions = [:]
        reindex(from: 0)
    }

    /// Removes blocks and returns the first index that moved.
    private func removeBlocks(_ ids: Set<UInt64>) -> Int {
        let indexes = ids.compactMap { positions[Key(id: $0)] }.sorted(by: >)
        for index in indexes {
            positions[entries[index].key] = nil
            pending[entries[index].key] = nil
            entries.remove(at: index)
            blockCount -= 1
        }
        guard let first = indexes.last else {
            return entries.count
        }
        reindex(from: first)
        return first
    }

    /// Inserts the blocks of a patch that the reply does not hold yet and returns the first index
    /// that moved.
    private func insertBlocks(
        _ changed: [UInt64: Int],
        from blocks: [PatchBlock],
        source: [UInt16]
    ) -> Int {
        var missing = Set(changed.keys.filter { positions[Key(id: $0)] == nil })
        var inserted: [Int] = []
        var index = blocks.endIndex
        while !missing.isEmpty, index > blocks.startIndex {
            index -= 1
            if missing.remove(blocks[index].id) != nil {
                inserted.append(index)
            }
        }
        inserted.reverse()
        for index in inserted {
            let block = blocks[index]
            let key = Key(id: block.id)
            entries.insert(
                makeEntry(key: key, block: block, source: Self.span(of: block, in: source)),
                at: index
            )
            blockCount += 1
            pending[key] = 0
        }
        guard let first = inserted.first else {
            return entries.count
        }
        reindex(from: first)
        return first
    }

    /// Splits the plain text tail into blocks of whole lines and returns the first index whose
    /// block changed.
    private func updatePlainText(from offset: UInt32?, source: [UInt16]) -> Int {
        let start = offset.map { min(Int($0), source.count) }
        let end = source.count
        guard let start, start < end else {
            return removePlainText()
        }
        var firstChanged = entries.count
        if plainTextStarts.first != start || end < plainTextEnd {
            firstChanged = removePlainText()
            plainTextStarts = [start]
        } else if plainTextEnd == end {
            return entries.count
        }
        var lines = 0
        var index = plainTextStarts[plainTextStarts.count - 1]
        while index < end {
            if source[index] == 0x0A || (source[index] == 0x0D && source[safe: index + 1] != 0x0A) {
                lines += 1
                if lines == Self.plainTextLinesPerBlock, index + 1 < end {
                    plainTextStarts.append(index + 1)
                    lines = 0
                }
            }
            index += 1
        }
        plainTextEnd = end
        let existing = entries.count - blockCount
        for (chunk, chunkStart) in plainTextStarts.enumerated() where chunk >= max(0, existing - 1)
        {
            let chunkEnd = chunk + 1 < plainTextStarts.count ? plainTextStarts[chunk + 1] : end
            let key = Key(id: UInt64(chunk), isPlainText: true)
            let block = Self.plainTextBlock(id: key.id, start: chunkStart, end: chunkEnd)
            let span = SourceSpan(copying: chunkStart..<chunkEnd, of: source)
            if let index = positions[key] {
                update(at: index, to: block, source: source, from: 0)
                firstChanged = min(firstChanged, index)
            } else {
                positions[key] = entries.count
                firstChanged = min(firstChanged, entries.count)
                entries.append(makeEntry(key: key, block: block, source: span))
                pending[key] = 0
            }
        }
        return firstChanged
    }

    private func removePlainText() -> Int {
        guard entries.count > blockCount else {
            plainTextStarts = []
            return entries.count
        }
        for entry in entries[blockCount...] {
            positions[entry.key] = nil
            pending[entry.key] = nil
        }
        entries.removeSubrange(blockCount...)
        plainTextStarts = []
        plainTextEnd = 0
        return blockCount
    }

    private static func plainTextBlock(id: UInt64, start: Int, end: Int) -> PatchBlock {
        let start = UInt32(start)
        let end = UInt32(end)
        return PatchBlock(
            id: id,
            records: [
                PatchRecord(
                    kind: .paragraph,
                    flags: 0,
                    depth: 0,
                    size: 2,
                    start: start,
                    end: end,
                    values: [],
                    strings: []
                ),
                PatchRecord(
                    kind: .text,
                    flags: 0,
                    depth: 1,
                    size: 1,
                    start: start,
                    end: end,
                    values: [],
                    strings: []
                ),
            ]
        )
    }

    /// Makes the entry of a new block, which has an estimated height until a view first shows
    /// the reply, and no height after that until it is laid out.
    private func makeEntry(key: Key, block: PatchBlock, source: SourceSpan) -> Entry {
        defer { nextVersion += 1 }
        var entry = Entry(key: key, version: nextVersion, block: block, source: source)
        if !hasLaidOut {
            entry.estimate = estimateHeight(of: block, records: 0..<block.records.count)
        }
        return entry
    }

    private static func span(of block: PatchBlock, in source: [UInt16]) -> SourceSpan {
        guard let root = block.records.first else {
            return SourceSpan(copying: 0..<0, of: source)
        }
        return SourceSpan(copying: Int(root.start)..<Int(root.end), of: source)
    }

    private func reindex(from start: Int) {
        for index in start..<entries.count {
            positions[entries[index].key] = index
        }
    }

    private func restack(from start: Int) {
        guard start < entries.count else {
            height = entries.last.map { $0.top + $0.height } ?? 0
            return
        }
        var top = start > 0 ? entries[start - 1].top + entries[start - 1].height : 0
        for index in start..<entries.count {
            let entryHeight = entries[index].height
            if entryHeight > 0, top > 0 {
                top += style.paragraphSpacing
            }
            entries[index].top = top
            top += entryHeight
        }
        height = top
    }

    private func layOutEverythingAgain() {
        layoutGeneration += 1
        for index in entries.indices {
            entries[index].revision += 1
            pending[entries[index].key] = 0
        }
        startJob()
    }

    /// Whether the reply has blocks but nothing of it is laid out yet.
    package var needsFirstLayout: Bool {
        !hasLaidOut && !hasLaidOutFirstScreen && !entries.isEmpty
    }

    /// Lays out the units in the visible area on the main actor, then more units from the top
    /// while ``synchronousBudget`` lasts.
    ///
    /// A view calls this before it first draws the reply, so that its first frame shows text.
    /// Beyond the visible units, it lays out only blocks that no running job lays out already. The
    /// rest of the reply keeps its estimated height until a job lays it out.
    ///
    /// - Parameter visible: The visible heights, in points from the top of the reply.
    package func layOutFirstScreen(in visible: Range<CGFloat>) {
        hasLaidOutFirstScreen = true
        let anchorLocation = locateAnchor()
        let clock = ContinuousClock()
        let deadline = firstLayoutDeadline(from: clock.now)
        var index = entries.partitioningIndex { $0.top + $0.height > visible.lowerBound }
        while index < entries.count, entries[index].top < visible.upperBound {
            layOutVisibleUnits(at: index, in: visible)
            restack(from: index)
            index += 1
        }
        index = 0
        while index < entries.count, clock.now < deadline {
            if pending[entries[index].key] != nil {
                layOutNow(at: index) { _ in clock.now < deadline }
            }
            index += 1
        }
        restack(from: 0)
        report(anchorLocation)
        startJob()
    }

    private func firstLayoutDeadline(from now: ContinuousClock.Instant) -> ContinuousClock.Instant {
        let own = now + synchronousBudget
        if let shared = Self.sharedFirstLayoutDeadline, now < shared + .milliseconds(16) {
            return min(own, shared)
        }
        Self.sharedFirstLayoutDeadline = own
        return own
    }

    /// Lays out the units of a block that has none yet from where the visible area starts to where
    /// it ends.
    ///
    /// The first unit is the one whose estimated position reaches the visible area. The units
    /// above it keep their estimated heights, so a block that the visible area meets deep inside
    /// does not lay out everything above on the main actor. The next job then lays out the whole
    /// block.
    private func layOutVisibleUnits(at index: Int, in visible: Range<CGFloat>) {
        let entry = entries[index]
        guard entry.laidOutRevision == nil else {
            return
        }
        pending[entry.key] = nil
        let plan = LayoutUnits(of: entry.block, source: entry.source)
        let recordCount = entry.block.records.count
        var startUnit = 0
        var above: CGFloat = 0
        while startUnit + 1 < plan.count {
            let height = estimateHeight(
                of: entry.block,
                records: plan.firstRecord(
                    ofUnit: startUnit
                )..<plan.firstRecord(ofUnit: startUnit + 1)
            )
            guard entry.top + above + height <= visible.lowerBound else {
                break
            }
            above += height
            startUnit += 1
        }
        var work = work(at: index, from: plan.firstRecord(ofUnit: startUnit))
        work.previousPlan = plan
        let top = entry.top + above
        let result = Self.layOut(
            work,
            width: width,
            style: style,
            maximumUnitLength: Self.largestSynchronousUnit
        ) { top + $0 < visible.upperBound }
        guard !result.units.isEmpty else {
            pending[entry.key] = 0
            return
        }
        guard startUnit > 0 else {
            install(result, at: index)
            return
        }
        var units: [Unit] = []
        for unit in result.units {
            let offset =
                units.last.map { $0.offset + $0.layout.advance + unit.layout.leadingSpacing }
                ?? above
            units.append(
                Unit(
                    serial: nextSerial,
                    layout: unit.layout,
                    lineRuns: unit.lineRuns,
                    offset: offset
                )
            )
            nextSerial += 1
        }
        let end = result.firstUnit + result.units.count
        entries[index].units = units
        entries[index].firstUnitIndex = result.firstUnit
        entries[index].plan = result.plan
        entries[index].laidOutRevision = result.revision
        entries[index].isPartial = true
        entries[index].estimate =
            end < plan.count
            ? estimateHeight(of: entry.block, records: plan.firstRecord(ofUnit: end)..<recordCount)
            : 0
        pending[entry.key] = 0
        hasLaidOut = true
    }

    /// Lays out a block that has no units yet, one unit after another while `shouldContinue`
    /// returns `true` for the bottom of the units so far.
    private func layOutNow(at index: Int, while shouldContinue: (_ bottom: CGFloat) -> Bool) {
        guard entries[index].laidOutRevision == nil else {
            return
        }
        let result = Self.layOut(
            work(at: index, from: 0),
            width: width,
            style: style,
            maximumUnitLength: Self.largestSynchronousUnit,
            while: shouldContinue
        )
        guard !result.units.isEmpty else {
            return
        }
        pending[entries[index].key] = nil
        install(result, at: index)
    }

    private func estimateHeight(of block: PatchBlock, records: Range<Int>) -> CGFloat {
        var characters = 0
        var paragraphs = 0
        for record in block.records[records.clamped(to: block.records.indices)] {
            switch record.kind {
            case .text:
                characters += Int(record.end) - Int(record.start)
            case .replaced:
                characters += record.strings.first?.utf16.count ?? 0
            case .paragraph, .heading, .row:
                paragraphs += 1
            default:
                break
            }
            if block.records.first?.kind == .code, record.kind == .text {
                paragraphs += 1
            }
        }
        let font = style.body.font
        let charactersPerLine = max(1, width / (font.pointSize * 0.5))
        let lines = CGFloat(max(1, paragraphs)) + CGFloat(characters) / charactersPerLine
        return (lines * font.lineHeight + CGFloat(paragraphs) * style.paragraphSpacing).rounded(.up)
    }

    private func work(at index: Int, from record: Int) -> Work {
        let entry = entries[index]
        return Work(
            key: entry.key,
            version: entry.version,
            revision: entry.revision,
            previousRevision: entry.laidOutRevision,
            block: entry.block,
            source: entry.source,
            firstChangedRecord: record,
            previousPlan: entry.plan
        )
    }

    private func startJob() {
        guard !isLayingOut, !pending.isEmpty else {
            return
        }
        isLayingOut = true
        schedule { [weak self] in
            self?.runJob()
        }
    }

    /// Takes the blocks that wait for layout and lays them out off the main actor.
    private func runJob() {
        let work = pending.compactMap { key, record in
            positions[key].map { self.work(at: $0, from: record) }
        }
        pending.removeAll()
        let generation = layoutGeneration
        let width = width
        let style = style
        Task { [weak self] in
            let results = await Self.layOut(work, width: width, style: style)
            self?.finish(results, generation: generation)
        }
    }

    private func finish(_ results: [LaidOutBlock], generation: UInt64) {
        isLayingOut = false
        if generation == layoutGeneration {
            let anchorLocation = locateAnchor()
            var firstMoved = entries.count
            for result in results {
                guard let index = positions[result.key], entries[index].version == result.version
                else {
                    continue
                }
                install(result, at: index)
                firstMoved = min(firstMoved, index)
            }
            restack(from: firstMoved)
            report(anchorLocation)
        }
        startJob()
        if !isLayingOut {
            let waiters = idleWaiters
            idleWaiters.removeAll()
            for waiter in waiters {
                waiter.resume()
            }
        }
    }

    /// Puts a block's new units in place after the units it keeps.
    ///
    /// A result that the block already shows, or an older one, changes nothing. If the units that
    /// the result builds on are gone, the block lays out again whole.
    private func install(_ result: LaidOutBlock, at index: Int) {
        let entry = entries[index]
        if let shown = entry.laidOutRevision,
            result.revision < shown || (result.revision == shown && !entry.isPartial)
        {
            return
        }
        guard let kept = keptUnitCount(for: result, in: entry) else {
            pending[result.key] = 0
            return
        }
        var units = Array(entry.units.prefix(kept))
        for unit in result.units.dropFirst(kept - result.firstUnit) {
            units.append(Unit(serial: nextSerial, layout: unit.layout, lineRuns: unit.lineRuns))
            nextSerial += 1
        }
        for position in max(1, kept)..<max(1, units.count) {
            let previous = units[position - 1]
            units[position].offset =
                previous.offset + previous.layout.advance + units[position].layout.leadingSpacing
        }
        entries[index].units = units
        entries[index].firstUnitIndex = 0
        entries[index].plan = result.plan
        entries[index].laidOutRevision = result.revision
        entries[index].isPartial = !result.isComplete
        if result.isComplete {
            entries[index].estimate = 0
            if result.revision == entry.revision {
                pending[result.key] = nil
            }
        } else {
            let record = result.plan.firstRecord(ofUnit: result.firstUnit + result.units.count)
            entries[index].estimate = estimateHeight(
                of: entry.block,
                records: record..<entry.block.records.count
            )
            pending[result.key] = min(pending[result.key] ?? record, record)
        }
        hasLaidOut = true
    }

    /// Returns how many of a block's units stay in front of a result's units, or `nil` when the
    /// result does not fit after them.
    ///
    /// A result of the revision that the block shows only adds the units that the block lacks. A
    /// block whose first units are missing takes only a whole result.
    private func keptUnitCount(for result: LaidOutBlock, in entry: Entry) -> Int? {
        guard entry.firstUnitIndex == 0 else {
            return result.firstUnit == 0 ? 0 : nil
        }
        let kept: Int
        if result.revision == entry.laidOutRevision {
            kept = entry.units.count
        } else if result.previousRevision == entry.laidOutRevision || result.firstUnit == 0 {
            kept = result.firstUnit
        } else {
            return nil
        }
        guard result.firstUnit <= kept, kept <= entry.units.count else {
            return nil
        }
        return kept
    }

    private nonisolated static func sourceLength(
        ofUnit unit: Int,
        in plan: LayoutUnits,
        of block: PatchBlock
    ) -> Int {
        guard let root = block.records.first else {
            return 0
        }
        let start = block.records[plan.firstRecord(ofUnit: unit)].start
        let end =
            unit + 1 < plan.count
            ? block.records[plan.firstRecord(ofUnit: unit + 1)].start : root.end
        return Int(end) - Int(start)
    }

    @concurrent
    private nonisolated static func layOut(
        _ work: [Work],
        width: CGFloat,
        style: LayoutStyle
    ) async -> sending [LaidOutBlock] {
        work.map { layOut($0, width: width, style: style) }
    }

    /// Lays out the units of a block from the first changed one, while `shouldContinue` returns
    /// `true` for the bottom of the units so far and the next unit holds at most
    /// `maximumUnitLength` UTF-16 code units of source.
    private nonisolated static func layOut(
        _ work: Work,
        width: CGFloat,
        style: LayoutStyle,
        maximumUnitLength: Int = .max,
        while shouldContinue: (_ bottom: CGFloat) -> Bool = { _ in true }
    ) -> LaidOutBlock {
        let plan = LayoutUnits(of: work.block, source: work.source)
        let firstUnit =
            work.previousPlan.map {
                plan.firstChangedUnit(fromRecord: work.firstChangedRecord, previous: $0)
            } ?? 0
        var units: [(layout: BlockLayout, lineRuns: [Range<Int>])] = []
        var offset: CGFloat = 0
        while firstUnit + units.count < plan.count,
            units.last.map({ shouldContinue(offset + $0.layout.height) }) ?? true,
            sourceLength(ofUnit: firstUnit + units.count, in: plan, of: work.block)
                <= maximumUnitLength
        {
            let layout = BlockLayout(
                block: work.block,
                source: work.source,
                style: style,
                width: width,
                children: plan.children(ofUnit: firstUnit + units.count)
            )
            if let previous = units.last {
                offset += previous.layout.advance + layout.leadingSpacing
            }
            units.append((layout: layout, lineRuns: layout.lineRuns(upTo: maximumTileHeight)))
        }
        return LaidOutBlock(
            key: work.key,
            version: work.version,
            revision: work.revision,
            previousRevision: work.previousRevision,
            plan: plan,
            firstUnit: firstUnit,
            units: units
        )
    }

    private func locateAnchor() -> AnchorLocation? {
        guard anchor > 0 else {
            return nil
        }
        guard anchor < height else {
            return .below(height: height)
        }
        let index = entries.partitioningIndex { $0.top + $0.height > anchor }
        guard index < entries.count else {
            return .below(height: height)
        }
        let entry = entries[index]
        let unit = entry.units.partitioningIndex {
            entry.top + $0.offset + $0.layout.height > anchor
        }
        let unitTop = unit < entry.units.count ? entry.units[unit].offset : 0
        return .inside(
            y: anchor,
            key: entry.key,
            version: entry.version,
            unit: unit < entry.units.count ? entry.firstUnitIndex + unit : nil,
            distance: anchor - entry.top - unitTop
        )
    }

    private func report(_ location: AnchorLocation?) {
        var shift: CGFloat = 0
        switch location {
        case nil:
            break
        case let .below(oldHeight):
            shift = height - oldHeight
        case let .inside(y, key, version, unit, distance):
            guard let index = positions[key], entries[index].version == version else {
                break
            }
            let entry = entries[index]
            if let unit, entry.units.indices.contains(unit - entry.firstUnitIndex) {
                let placed = entry.units[unit - entry.firstUnitIndex]
                shift = entry.top + placed.offset + min(distance, placed.layout.height) - y
            } else {
                shift = entry.top + min(distance, entry.height) - y
            }
        }
        onChange?(shift)
    }
}

extension Array {
    fileprivate subscript(safe index: Int) -> Element? {
        indices.contains(index) ? self[index] : nil
    }
}
