/// A block of the reply, with its records in preorder.
package struct PatchBlock: Equatable, Sendable {
    /// The id, which is never 0 and stays the same for as long as the block lives.
    package let id: UInt64

    /// The records in preorder, with the block's root first.
    package var records: [PatchRecord]

    /// Creates a block.
    package init(id: UInt64, records: [PatchRecord]) {
        self.id = id
        self.records = records
    }

    /// The range of the block's root in UTF-16 code units of the source.
    var range: (start: UInt32, end: UInt32) {
        guard let root = records.first else {
            return (0, 0)
        }
        return (root.start, root.end)
    }
}

/// What a consumer did with a patch.
package enum PatchOutcome: Equatable, Sendable {
    /// The patch passed every check, and the model now holds its changes.
    case applied

    /// The patch belongs to a generation that a reset already replaced, so the consumer dropped it
    /// without a word.
    case droppedOlderGeneration

    /// The patch is a full replacement older than the last applied revision, so the consumer
    /// dropped it without a word.
    case droppedOlderRevision

    /// The patch is ordinary and arrived while the consumer waits for a snapshot, so the consumer
    /// ignored it.
    case ignoredAwaitingSnapshot

    /// The patch is ordinary and does not start at the last applied revision, so the consumer now
    /// waits for a snapshot.
    case gap

    /// The patch failed a check, and the model stays as it was.
    case rejected(PatchFailure)
}

/// The result of delivering one patch to a consumer, with what the platform does next.
package struct PatchDelivery: Equatable, Sendable {
    package var outcome: PatchOutcome

    /// Whether the platform asks the core for a snapshot.
    package var requestsSnapshot = false

    /// Whether the platform now shows the reply as plain text, because a full replacement failed.
    package var showsPlainText = false

    /// Whether an applied patch says that the core replaced malformed UTF-8 in its input with
    /// U+FFFD.
    package var replacedInput = false

    /// The diagnostics of an applied patch, including those whose code the consumer does not know.
    package var diagnostics: [PatchDiagnostic] = []

    /// What an applied patch changed in the model.
    ///
    /// It is empty for every other outcome.
    package var changes = PatchChanges()
}

/// The blocks that one applied patch inserted, changed or removed.
///
/// A renderer lays out again only what changed. If a block's records changed from some index on,
/// the records before that index still say the same thing, apart from the range ends and subtree
/// sizes of the records that hold the changed run. A Replace updates those in place, and they do
/// not count as changes.
package struct PatchChanges: Equatable, Sendable {
    /// Whether the patch replaced the whole model, in which case every block counts as changed.
    package var isFullReplacement = false

    /// Whether a reset made a newer generation live, so that a block id no longer names the block
    /// it named before.
    ///
    /// The changes then count as a full replacement too.
    package var startsNewGeneration = false

    /// For each block that the patch inserted or changed, the index of its first changed record.
    ///
    /// An inserted block maps to 0.
    package var changedBlocks: [UInt64: Int] = [:]

    /// The ids of the blocks that the patch removed and did not insert again.
    package var removedBlocks: Set<UInt64> = []

    /// Whether the patch started Plain text from here.
    package var startsPlainText = false

    /// Creates an empty set of changes.
    package init() {}

    mutating func record(_ operation: PatchOperation) {
        switch operation {
        case .insert(let block, _, _):
            changedBlocks[block] = 0
            removedBlocks.remove(block)
        case .replace(let block, let run):
            markChanged(block, from: Int(run.start))
        case .update(let block, let index, _, _, _, _):
            markChanged(block, from: Int(index))
        case .remove(let block):
            changedBlocks.removeValue(forKey: block)
            removedBlocks.insert(block)
        case .plainTextFromHere:
            startsPlainText = true
        }
    }

    private mutating func markChanged(_ block: UInt64, from index: Int) {
        changedBlocks[block] = min(changedBlocks[block] ?? index, index)
    }
}

/// The platform side of patch format 1.0, which holds the source text and the model of one reply.
///
/// A consumer starts at generation 1 and revision 0, with no source text and no blocks. It applies
/// each patch whole or not at all, and reports the first check that the patch fails, in the order
/// that `docs/PatchFormat.md` gives. Every offset and range counts UTF-16 code units of the source.
///
/// An ordinary patch changes the model in place and undoes its changes when one of its operations
/// fails, so its cost follows its own operations and not the length of the reply. A full
/// replacement builds a new model aside and swaps it in whole.
package struct PatchConsumer: Sendable {
    /// The source text of the reply as UTF-16 code units.
    package private(set) var source: [UInt16] = []

    /// The live generation, which a reset replaces with a newer one.
    package private(set) var generation: UInt64 = 1

    /// The revision of the last applied patch, or 0 before the first patch of the generation.
    package private(set) var revision: UInt64 = 0

    /// Whether the consumer ignores ordinary patches until a full replacement arrives.
    package private(set) var isAwaitingSnapshot = false

    /// Whether the platform shows the whole reply as plain text.
    ///
    /// It starts when a full replacement fails or the core has no snapshot to send. It ends when a
    /// full replacement applies or the consumer resets.
    package private(set) var showsPlainText = false

    private var model = ReplyModel()

    /// The blocks of the reply in document order.
    ///
    /// The next patch that changes the model copies the list once if the caller still holds a copy
    /// of it.
    package var blocks: [PatchBlock] {
        model.blocks
    }

    /// The UTF-16 offset from which the platform shows the source as plain text, or `nil` when the
    /// model holds no Plain text from here.
    package var plainTextFrom: UInt32? {
        model.plainTextFrom
    }

    /// Creates a consumer at generation 1 and revision 0, with no source text and no blocks.
    package init() {}

    /// Adds text to the end of the source.
    package mutating func append(_ text: String) {
        source.append(contentsOf: text.utf16)
    }

    /// Replaces the source, makes a newer generation live, and empties the model.
    ///
    /// - Parameters:
    ///   - generation: The new live generation.
    ///   - text: The source text of the new generation.
    package mutating func reset(generation: UInt64, source text: String) {
        self = Self()
        self.generation = generation
        source = Array(text.utf16)
    }

    /// Shows the text of a record that waits for the rest of a formula, until a patch sends the
    /// record again.
    ///
    /// - Parameters:
    ///   - record: The index of the record in its block.
    ///   - block: The index of the block in ``blocks``.
    mutating func showWaitingText(ofRecord record: Int, inBlock block: Int) {
        model.showWaitingText(ofRecord: record, inBlock: block)
    }

    /// Records that the core answered a snapshot request without a snapshot.
    ///
    /// The core serves at most one snapshot per revision. An answer without one changes nothing
    /// when an earlier request already brought a snapshot.
    ///
    /// - Returns: Whether the consumer was waiting for a snapshot. If it was, it now shows the reply
    ///   as plain text until a full replacement applies or the consumer resets, and the next
    ///   ordinary patch asks for a snapshot again.
    @discardableResult
    package mutating func receiveNoSnapshot() -> Bool {
        guard isAwaitingSnapshot else {
            return false
        }
        isAwaitingSnapshot = false
        showsPlainText = true
        return true
    }

    /// Checks a patch and applies it whole, or keeps the model as it was.
    ///
    /// Finding a block by its id takes constant time. An Insert or a Remove also moves the blocks
    /// after its position, so adding a block after the last one takes constant time on average. A
    /// Replace reads its run and its ancestor entries, at most the subtrees of the sibling before
    /// the run and of each ancestor's last child, and splices the run into the block in place. A
    /// splice before the end of a block also moves the records after it. The length of the source
    /// does not add to the time.
    ///
    /// - Parameter patch: The bytes of one patch, in the order the core wrote the patches.
    /// - Returns: The outcome, with whether the platform asks for a snapshot or shows plain text.
    package mutating func receive(_ patch: [UInt8]) -> PatchDelivery {
        let header: PatchHeader
        do throws(PatchFailure) {
            header = try PatchDecoder.header(of: patch)
        } catch {
            return reject(error, isFullReplacement: false)
        }
        let isFullReplacement = header.isFullReplacement
        if header.generation < generation {
            return PatchDelivery(outcome: .droppedOlderGeneration)
        }
        if header.generation > generation {
            return reject(.generation, isFullReplacement: isFullReplacement)
        }
        if isFullReplacement, header.newRevision < revision {
            return PatchDelivery(outcome: .droppedOlderRevision)
        }
        if !isFullReplacement {
            if isAwaitingSnapshot {
                return PatchDelivery(outcome: .ignoredAwaitingSnapshot)
            }
            if showsPlainText {
                isAwaitingSnapshot = true
                return PatchDelivery(outcome: .ignoredAwaitingSnapshot, requestsSnapshot: true)
            }
            if header.baseRevision != revision {
                isAwaitingSnapshot = true
                return PatchDelivery(outcome: .gap, requestsSnapshot: true)
            }
            if header.newRevision <= header.baseRevision {
                return reject(.revision, isFullReplacement: false)
            }
        }
        do throws(PatchFailure) {
            let body = try PatchDecoder.body(of: patch, header: header)
            let text = SourceText(units: source)
            if isFullReplacement {
                var replacement = ReplyModel()
                try replacement.apply(body.operations, source: text)
                model = replacement
            } else {
                try model.apply(body.operations, source: text)
            }
            var changes = PatchChanges()
            changes.isFullReplacement = isFullReplacement
            for operation in body.operations {
                changes.record(operation)
            }
            return commit(header: header, diagnostics: body.diagnostics, changes: changes)
        } catch {
            return reject(error, isFullReplacement: isFullReplacement)
        }
    }

    private mutating func commit(
        header: PatchHeader,
        diagnostics: [PatchDiagnostic],
        changes: PatchChanges
    ) -> PatchDelivery {
        revision = header.newRevision
        if header.isFullReplacement {
            isAwaitingSnapshot = false
            showsPlainText = false
        }
        return PatchDelivery(
            outcome: .applied,
            replacedInput: header.replacedInput,
            diagnostics: diagnostics,
            changes: changes
        )
    }

    private mutating func reject(
        _ failure: PatchFailure,
        isFullReplacement: Bool
    ) -> PatchDelivery {
        if isFullReplacement {
            isAwaitingSnapshot = false
            showsPlainText = true
            return PatchDelivery(outcome: .rejected(failure), showsPlainText: true)
        }
        isAwaitingSnapshot = true
        return PatchDelivery(outcome: .rejected(failure), requestsSnapshot: true)
    }
}

/// The source text of a reply as UTF-16 code units.
private struct SourceText {
    let units: [UInt16]

    /// Returns whether a range ends inside the source and neither of its ends splits a surrogate
    /// pair.
    func holds(_ start: UInt32, _ end: UInt32) -> Bool {
        Int(end) <= units.count && !splitsSurrogatePair(at: start) && !splitsSurrogatePair(at: end)
    }

    private func splitsSurrogatePair(at offset: UInt32) -> Bool {
        let offset = Int(offset)
        guard offset > 0, offset < units.count else {
            return false
        }
        return UTF16.isLeadSurrogate(units[offset - 1]) && UTF16.isTrailSurrogate(units[offset])
    }
}

/// The blocks of a reply and its Plain text from here, with an index from each block's id to its
/// position.
private struct ReplyModel: Sendable {
    private(set) var blocks: [PatchBlock] = []
    private(set) var plainTextFrom: UInt32?
    private var positions: [UInt64: Int] = [:]

    /// A change that one operation made, with what it takes to undo it.
    private enum Change {
        case insertedBlock(at: Int)
        case removedBlock(PatchBlock, at: Int)
        case replacedRun(
            ofBlockAt: Int,
            start: Int,
            insertedCount: Int,
            removed: [PatchRecord],
            ancestors: [(index: Int, size: UInt32, end: UInt32)]
        )
        case updatedRecord(PatchRecord, at: Int, ofBlockAt: Int)
        case startedPlainText
    }

    /// Applies operations in order, and undoes every change they made if one of them fails.
    mutating func apply(_ operations: [PatchOperation], source: SourceText) throws(PatchFailure) {
        var changes: [Change] = []
        do throws(PatchFailure) {
            for operation in operations {
                changes.append(try apply(operation, source: source))
            }
        } catch {
            for change in changes.reversed() {
                undo(change)
            }
            throw error
        }
    }

    private mutating func apply(
        _ operation: PatchOperation,
        source: SourceText
    ) throws(PatchFailure) -> Change {
        switch operation {
        case .insert(let block, let after, let records):
            return try insert(block, after: after, records: records, source: source)
        case .replace(let block, let run):
            return try replace(run, inBlock: block, source: source)
        case .update(let block, let index, let kind, let flags, let values, let strings):
            let at = try position(of: block)
            let index = Int(index)
            guard blocks[at].records.indices.contains(index) else {
                throw .recordIndex
            }
            let previous = blocks[at].records[index]
            guard !kind.isSegment || previous.size == 1 else {
                throw .segment
            }
            blocks[at].records[index].kind = kind
            blocks[at].records[index].flags = flags
            blocks[at].records[index].values = values
            blocks[at].records[index].strings = strings
            return .updatedRecord(previous, at: index, ofBlockAt: at)
        case .remove(let block):
            let at = try position(of: block)
            return .removedBlock(removeBlock(at: at), at: at)
        case .plainTextFromHere(let offset):
            let lastEnd = blocks.last?.range.end ?? 0
            guard plainTextFrom == nil, offset >= lastEnd, source.holds(offset, offset) else {
                throw .plainTextOffset
            }
            plainTextFrom = offset
            return .startedPlainText
        }
    }

    mutating func showWaitingText(ofRecord record: Int, inBlock block: Int) {
        blocks[block].records[record].showsWaitingText = true
    }

    private mutating func undo(_ change: Change) {
        switch change {
        case .insertedBlock(let at):
            removeBlock(at: at)
        case .removedBlock(let block, let at):
            insertBlock(block, at: at)
        case .replacedRun(let at, let start, let insertedCount, let removed, let ancestors):
            blocks[at].records.replaceSubrange(start..<start + insertedCount, with: removed)
            for ancestor in ancestors {
                blocks[at].records[ancestor.index].size = ancestor.size
                blocks[at].records[ancestor.index].end = ancestor.end
            }
        case .updatedRecord(let record, let index, let at):
            blocks[at].records[index] = record
        case .startedPlainText:
            plainTextFrom = nil
        }
    }

    private mutating func insert(
        _ id: UInt64,
        after: UInt64,
        records: [PatchRecord],
        source: SourceText
    ) throws(PatchFailure) -> Change {
        var at = 0
        if after != 0 {
            at = try position(of: after) + 1
        }
        guard id != 0, positions[id] == nil else {
            throw .duplicateBlock
        }
        let block = PatchBlock(id: id, records: records)
        try checkNeighbors(of: block.range, at: at, replacesBlock: false)
        guard records.allSatisfy({ source.holds($0.start, $0.end) }) else {
            throw .sourceRange
        }
        try checkPlainText(end: block.range.end)
        insertBlock(block, at: at)
        return .insertedBlock(at: at)
    }

    private mutating func replace(
        _ run: PatchRun,
        inBlock id: UInt64,
        source: SourceText
    ) throws(PatchFailure) -> Change {
        let at = try position(of: id)
        try checkReplace(run, of: blocks[at].records, blockAt: at, source: source)
        let start = Int(run.start)
        let end = start + Int(run.removed)
        let removed = Array(blocks[at].records[start..<end])
        let ancestors = run.ancestors.map { ancestor in
            let index = Int(ancestor.index)
            let record = blocks[at].records[index]
            return (index: index, size: record.size, end: record.end)
        }
        blocks[at].records.replaceSubrange(start..<end, with: run.records)
        for ancestor in run.ancestors {
            let index = Int(ancestor.index)
            blocks[at].records[index].size = ancestor.size
            blocks[at].records[index].end = ancestor.end
        }
        return .replacedRun(
            ofBlockAt: at,
            start: start,
            insertedCount: run.records.count,
            removed: removed,
            ancestors: ancestors
        )
    }

    /// Runs the checks of a Replace against the records of its block before they change, in the
    /// order of the format's checks.
    private func checkReplace(
        _ run: PatchRun,
        of records: [PatchRecord],
        blockAt at: Int,
        source: SourceText
    ) throws(PatchFailure) {
        try Self.checkRunIndexes(of: run, in: records)
        try Self.checkAncestors(of: run, in: records)
        guard let root = run.ancestors.first, let parent = run.ancestors.last else {
            throw .ancestor
        }
        if records[Int(parent.index)].kind.isSegment {
            throw .segment
        }
        guard Self.rangesNest(afterReplacing: run, in: records) else {
            throw .range
        }
        try checkNeighbors(of: (records[0].start, root.end), at: at, replacesBlock: true)
        let changedInsideSource =
            run.records.allSatisfy { source.holds($0.start, $0.end) }
            && run.ancestors.allSatisfy { source.holds($0.end, $0.end) }
        guard changedInsideSource else {
            throw .sourceRange
        }
        try checkPlainText(end: root.end)
    }

    private func position(of id: UInt64) throws(PatchFailure) -> Int {
        guard let position = positions[id] else {
            throw .missingBlock
        }
        return position
    }

    private mutating func insertBlock(_ block: PatchBlock, at index: Int) {
        blocks.insert(block, at: index)
        for position in index..<blocks.count {
            positions[blocks[position].id] = position
        }
    }

    @discardableResult
    private mutating func removeBlock(at index: Int) -> PatchBlock {
        let block = blocks.remove(at: index)
        positions.removeValue(forKey: block.id)
        for position in index..<blocks.count {
            positions[blocks[position].id] = position
        }
        return block
    }

    private func checkNeighbors(
        of range: (start: UInt32, end: UInt32),
        at index: Int,
        replacesBlock: Bool
    ) throws(PatchFailure) {
        let next = replacesBlock ? index + 1 : index
        let afterPrevious = index == 0 || blocks[index - 1].range.end <= range.start
        let beforeNext = next >= blocks.count || range.end <= blocks[next].range.start
        guard afterPrevious, beforeNext else {
            throw .range
        }
    }

    private func checkPlainText(end: UInt32) throws(PatchFailure) {
        if let offset = plainTextFrom, end > offset {
            throw .plainTextOffset
        }
    }

    private static func checkRunIndexes(
        of run: PatchRun,
        in records: [PatchRecord]
    ) throws(PatchFailure) {
        let start = Int(run.start)
        guard start != 0, start <= records.count, start + Int(run.removed) <= records.count else {
            throw .recordIndex
        }
    }

    private static func checkAncestors(
        of run: PatchRun,
        in records: [PatchRecord]
    ) throws(PatchFailure) {
        func depth(_ index: Int) -> Int? {
            records.indices.contains(index) ? Int(records[index].depth) : nil
        }
        func subtreeEnd(_ index: UInt32) -> Int {
            let index = Int(index)
            return index + (records.indices.contains(index) ? Int(records[index].size) : 0)
        }
        let chainHolds =
            run.ancestors.first?.index == 0
            && zip(run.ancestors, run.ancestors.dropFirst()).allSatisfy { parent, child in
                child.index > parent.index && Int(child.index) < subtreeEnd(parent.index)
                    && depth(Int(child.index)) == depth(Int(parent.index)).map { $0 + 1 }
            }
        guard chainHolds, let parent = run.ancestors.last else {
            throw .ancestor
        }
        let childDepth = depth(Int(parent.index)).map { $0 + 1 }
        let parentEnd = subtreeEnd(parent.index)
        let start = Int(run.start)
        let end = start + Int(run.removed)
        func isBoundary(_ index: Int) -> Bool {
            index == parentEnd || depth(index) == childDepth
        }
        let runHolds =
            start > Int(parent.index) && end <= parentEnd && isBoundary(start) && isBoundary(end)
            && (run.records.first.map { Int($0.depth) == childDepth } ?? true)
        let sizesHold = run.ancestors.allSatisfy { ancestor in
            let old = subtreeEnd(ancestor.index) - Int(ancestor.index)
            return old + run.records.count == Int(ancestor.size) + Int(run.removed)
        }
        guard runHolds, sizesHold else {
            throw .ancestor
        }
    }

    /// Returns whether the ranges of a block nest after a Replace, given that they nested before it
    /// and that the decoder already checked the ranges inside the run.
    ///
    /// The ancestor entries give every range that a Replace changes, so the check reads the run,
    /// the ancestors and the sibling after each of them. Finding the sibling before the run or the
    /// last child of an ancestor also reads that one record's subtree. The rest of the block is not
    /// read.
    private static func rangesNest(afterReplacing run: PatchRun, in records: [PatchRecord]) -> Bool
    {
        let start = Int(run.start)
        let removed = Int(run.removed)
        let inserted = run.records.count
        func record(at index: Int) -> PatchRecord {
            if index < start {
                return records[index]
            }
            if index < start + inserted {
                return run.records[index - start]
            }
            return records[index - inserted + removed]
        }
        func lastChild(of parent: Int, before end: Int) -> PatchRecord? {
            let childDepth = Int(record(at: parent).depth) + 1
            var candidate = end - 1
            while candidate > parent {
                let child = record(at: candidate)
                if Int(child.depth) == childDepth {
                    return child
                }
                candidate -= 1
            }
            return nil
        }
        guard let parent = run.ancestors.last else {
            return false
        }
        let parentIndex = Int(parent.index)
        if let first = run.records.first {
            let childDepth = Int(records[parentIndex].depth) + 1
            guard let last = run.records.last(where: { Int($0.depth) == childDepth }) else {
                return false
            }
            let previousEnd =
                lastChild(of: parentIndex, before: start)?.end ?? records[parentIndex].start
            let next = start + inserted
            if first.start < previousEnd || last.end > parent.end {
                return false
            }
            if next < parentIndex + Int(parent.size), record(at: next).start < last.end {
                return false
            }
        }
        for (level, ancestor) in run.ancestors.enumerated() {
            let index = Int(ancestor.index)
            let end = index + Int(ancestor.size)
            if records[index].start > ancestor.end {
                return false
            }
            if level > 0 {
                let above = run.ancestors[level - 1]
                if ancestor.end > above.end {
                    return false
                }
                if end < Int(above.index) + Int(above.size), record(at: end).start < ancestor.end {
                    return false
                }
            }
            if level + 1 < run.ancestors.count {
                let below = run.ancestors[level + 1]
                if Int(below.index) + Int(below.size) == end {
                    continue
                }
            }
            if let child = lastChild(of: index, before: end), child.end > ancestor.end {
                return false
            }
        }
        return true
    }
}

extension PatchChanges {
    /// Adds the changes of a later patch.
    ///
    /// A block keeps the earliest changed record that either patch names, and a later full
    /// replacement makes the sum one too. The sum starts a new generation if either part does.
    package mutating func merge(_ later: PatchChanges) {
        if later.isFullReplacement {
            let startsNewGeneration = startsNewGeneration || later.startsNewGeneration
            self = later
            self.startsNewGeneration = startsNewGeneration
            return
        }
        for (id, record) in later.changedBlocks {
            changedBlocks[id] = min(changedBlocks[id] ?? record, record)
            removedBlocks.remove(id)
        }
        for id in later.removedBlocks {
            changedBlocks[id] = nil
            removedBlocks.insert(id)
        }
        startsPlainText = startsPlainText || later.startsPlainText
    }
}
