package com.rork.markdown.patches

/** A block of the document, with its records in preorder and the block's root first. */
internal interface PatchBlock {
    /** The id, which is never 0 and stays the same for as long as the block lives. */
    val id: ULong

    val records: List<PatchRecord>
}

/** What a consumer did with a patch. */
internal sealed interface PatchOutcome {
    /** The patch passed every check, and the model now holds its changes. */
    data object Applied : PatchOutcome

    /** The patch belongs to a generation that a reset already replaced, so it was dropped. */
    data object DroppedOlderGeneration : PatchOutcome

    /** The patch is a full replacement older than the last applied revision, so it was dropped. */
    data object DroppedOlderRevision : PatchOutcome

    /** The patch is ordinary and arrived while the consumer waits for a snapshot. */
    data object IgnoredAwaitingSnapshot : PatchOutcome

    /** The patch is ordinary and does not start at the last applied revision. */
    data object Gap : PatchOutcome

    /** The patch failed a check, and the model stays as it was. */
    data class Rejected(val failure: PatchFailure) : PatchOutcome
}

/**
 * The result of delivering one patch to a consumer, with what the platform does next.
 *
 * @property requestsSnapshot Whether the platform asks the core for a snapshot.
 * @property showsPlainText Whether the platform now shows the document as plain text, because a
 *   full replacement failed.
 * @property replacedInput Whether an applied patch says that the core replaced malformed UTF-8 in
 *   its input with U+FFFD.
 * @property diagnostics The diagnostics of an applied patch, including those whose code the
 *   consumer does not know.
 */
internal data class PatchDelivery(
    val outcome: PatchOutcome,
    val requestsSnapshot: Boolean = false,
    val showsPlainText: Boolean = false,
    val replacedInput: Boolean = false,
    val diagnostics: List<PatchDiagnostic> = emptyList(),
)

/**
 * The platform side of patch format 1.0, which holds the source text and the model of one document.
 *
 * A consumer starts at generation 1 and revision 0, with no source text and no blocks. It applies
 * each patch whole or not at all, and reports the first check that the patch fails, in the order
 * that `docs/PatchFormat.md` gives. Every offset and range counts UTF-16 code units of the source.
 *
 * An ordinary patch changes the model in place and undoes its changes when one of its operations
 * fails, so its cost follows its own operations and not the length of the document. A full
 * replacement builds a new model aside and swaps it in whole. A consumer is not thread-safe.
 */
internal class PatchConsumer {
    private val units = StringBuilder()

    private var model = DocumentModel()

    /** The source text of the document, which the next [append] or [reset] changes. */
    val source: CharSequence
        get() = units

    /** The live generation, which a reset replaces with a newer one. */
    var generation: ULong = 1u
        private set

    /** The revision of the last applied patch, or 0 before the first patch of the generation. */
    var revision: ULong = 0u
        private set

    /** Whether the consumer ignores ordinary patches until a full replacement arrives. */
    var isAwaitingSnapshot: Boolean = false
        private set

    /**
     * Whether the platform shows the whole document as plain text.
     *
     * It starts when a full replacement fails or the core has no snapshot to send. It ends when a
     * full replacement applies or the consumer resets.
     */
    var showsPlainText: Boolean = false
        private set

    /** The blocks of the document in order, as a view that the next patch changes. */
    val blocks: List<PatchBlock>
        get() = model.blocks

    /**
     * The UTF-16 offset from which the platform shows the source as plain text, or `null` when the
     * model holds no Plain text from here.
     */
    val plainTextFrom: Long?
        get() = model.plainTextFrom

    /** Adds text to the end of the source. */
    fun append(text: CharSequence) {
        units.append(text)
    }

    /** Replaces the source, makes a newer [generation] live, and empties the model. */
    fun reset(generation: ULong, source: CharSequence) {
        units.setLength(0)
        units.append(source)
        this.generation = generation
        revision = 0u
        isAwaitingSnapshot = false
        showsPlainText = false
        model = DocumentModel()
    }

    /**
     * Records that the core answered a snapshot request without a snapshot.
     *
     * The core serves at most one snapshot per revision. An answer without one changes nothing
     * when an earlier request already brought a snapshot.
     *
     * @return Whether the consumer was waiting for a snapshot. If it was, it now shows the document
     *   as plain text until a full replacement applies or the consumer resets, and the next
     *   ordinary patch asks for a snapshot again.
     */
    fun receiveNoSnapshot(): Boolean {
        if (!isAwaitingSnapshot) {
            return false
        }
        isAwaitingSnapshot = false
        showsPlainText = true
        return true
    }

    /**
     * Checks a patch and applies it whole, or keeps the model as it was.
     *
     * Finding a block by its id takes constant time. An Insert or a Remove also moves the blocks
     * after its position, so adding a block after the last one takes constant time on average. A
     * Replace reads its run and its ancestor entries, at most the subtrees of the sibling before
     * the run and of each ancestor's last child, and splices the run into the block in place. A
     * splice before the end of a block also moves the records after it. The length of the source
     * does not add to the time.
     *
     * @param patch The bytes of one patch, in the order the core wrote the patches.
     * @return The outcome, with whether the platform asks for a snapshot or shows plain text.
     */
    fun receive(patch: ByteArray): PatchDelivery {
        val header =
            try {
                PatchDecoder.header(patch)
            } catch (rejection: PatchRejection) {
                return reject(rejection.failure, isFullReplacement = false)
            }
        val isFullReplacement = header.isFullReplacement
        if (header.generation < generation) {
            return PatchDelivery(PatchOutcome.DroppedOlderGeneration)
        }
        if (header.generation > generation) {
            return reject(PatchFailure.GENERATION, isFullReplacement)
        }
        if (isFullReplacement && header.newRevision < revision) {
            return PatchDelivery(PatchOutcome.DroppedOlderRevision)
        }
        if (!isFullReplacement) {
            if (isAwaitingSnapshot) {
                return PatchDelivery(PatchOutcome.IgnoredAwaitingSnapshot)
            }
            if (showsPlainText) {
                isAwaitingSnapshot = true
                return PatchDelivery(PatchOutcome.IgnoredAwaitingSnapshot, requestsSnapshot = true)
            }
            if (header.baseRevision != revision) {
                isAwaitingSnapshot = true
                return PatchDelivery(PatchOutcome.Gap, requestsSnapshot = true)
            }
            if (header.newRevision <= header.baseRevision) {
                return reject(PatchFailure.REVISION, isFullReplacement = false)
            }
        }
        return try {
            val body = PatchDecoder.body(patch, header)
            val text = SourceText(units)
            if (isFullReplacement) {
                val replacement = DocumentModel()
                replacement.apply(body.operations, text)
                model = replacement
            } else {
                model.apply(body.operations, text)
            }
            commit(header, body.diagnostics)
        } catch (rejection: PatchRejection) {
            reject(rejection.failure, isFullReplacement)
        }
    }

    private fun commit(header: PatchHeader, diagnostics: List<PatchDiagnostic>): PatchDelivery {
        revision = header.newRevision
        if (header.isFullReplacement) {
            isAwaitingSnapshot = false
            showsPlainText = false
        }
        return PatchDelivery(
            PatchOutcome.Applied,
            replacedInput = header.replacedInput,
            diagnostics = diagnostics,
        )
    }

    private fun reject(failure: PatchFailure, isFullReplacement: Boolean): PatchDelivery {
        if (isFullReplacement) {
            isAwaitingSnapshot = false
            showsPlainText = true
            return PatchDelivery(PatchOutcome.Rejected(failure), showsPlainText = true)
        }
        isAwaitingSnapshot = true
        return PatchDelivery(PatchOutcome.Rejected(failure), requestsSnapshot = true)
    }
}

private class SourceText(private val units: CharSequence) {
    /** Returns whether a range ends inside the source and neither end splits a surrogate pair. */
    fun holds(start: Long, end: Long): Boolean =
        end <= units.length && !splitsSurrogatePair(start) && !splitsSurrogatePair(end)

    private fun splitsSurrogatePair(offset: Long): Boolean {
        if (offset <= 0 || offset >= units.length) {
            return false
        }
        val index = offset.toInt()
        return units[index - 1].isHighSurrogate() && units[index].isLowSurrogate()
    }
}

private class ModelBlock(
    override val id: ULong,
    override val records: ArrayList<PatchRecord>,
) : PatchBlock {
    val start: Long
        get() = records.firstOrNull()?.start ?: 0L

    val end: Long
        get() = records.firstOrNull()?.end ?: 0L
}

/** A change that one operation made to a [DocumentModel], with what it takes to undo it. */
private sealed interface Change {
    class InsertedBlock(val at: Int) : Change

    class RemovedBlock(val block: ModelBlock, val at: Int) : Change

    class ReplacedRun(
        val blockAt: Int,
        val start: Int,
        val insertedCount: Int,
        val removed: List<PatchRecord>,
        val ancestors: List<IndexedValue<PatchRecord>>,
    ) : Change

    class UpdatedRecord(val record: PatchRecord, val index: Int, val blockAt: Int) : Change

    data object StartedPlainText : Change
}

/**
 * The blocks of a document and its Plain text from here, with an index from each id to a position.
 */
private class DocumentModel {
    val blocks = ArrayList<ModelBlock>()

    var plainTextFrom: Long? = null
        private set

    private val positions = HashMap<ULong, Int>()

    /** Applies operations in order, and undoes every change they made if one of them fails. */
    fun apply(operations: List<PatchOperation>, source: SourceText) {
        val changes = ArrayList<Change>(operations.size)
        try {
            for (operation in operations) {
                changes.add(apply(operation, source))
            }
        } catch (rejection: PatchRejection) {
            for (change in changes.asReversed()) {
                undo(change)
            }
            throw rejection
        }
    }

    private fun apply(operation: PatchOperation, source: SourceText): Change =
        when (operation) {
            is PatchOperation.Insert -> insert(operation, source)
            is PatchOperation.Replace -> replace(operation, source)
            is PatchOperation.Update -> update(operation)
            is PatchOperation.Remove -> {
                val at = position(operation.block)
                Change.RemovedBlock(removeBlock(at), at)
            }
            is PatchOperation.PlainTextFromHere -> {
                val offset = operation.offset
                val lastEnd = blocks.lastOrNull()?.end ?: 0L
                if (plainTextFrom != null || offset < lastEnd || !source.holds(offset, offset)) {
                    reject(PatchFailure.PLAIN_TEXT_OFFSET)
                }
                plainTextFrom = offset
                Change.StartedPlainText
            }
        }

    private fun undo(change: Change) {
        when (change) {
            is Change.InsertedBlock -> removeBlock(change.at)
            is Change.RemovedBlock -> insertBlock(change.block, change.at)
            is Change.ReplacedRun -> {
                val records = blocks[change.blockAt].records
                records.subList(change.start, change.start + change.insertedCount).clear()
                records.addAll(change.start, change.removed)
                for ((index, record) in change.ancestors) {
                    records[index] = record
                }
            }
            is Change.UpdatedRecord -> blocks[change.blockAt].records[change.index] = change.record
            Change.StartedPlainText -> plainTextFrom = null
        }
    }

    private fun insert(operation: PatchOperation.Insert, source: SourceText): Change {
        val at = if (operation.after == 0uL) 0 else position(operation.after) + 1
        if (operation.block == 0uL || positions.containsKey(operation.block)) {
            reject(PatchFailure.DUPLICATE_BLOCK)
        }
        val block = ModelBlock(operation.block, ArrayList(operation.records))
        checkNeighbors(block.start, block.end, at, replacesBlock = false)
        if (!operation.records.all { source.holds(it.start, it.end) }) {
            reject(PatchFailure.SOURCE_RANGE)
        }
        checkPlainText(block.end)
        insertBlock(block, at)
        return Change.InsertedBlock(at)
    }

    private fun replace(operation: PatchOperation.Replace, source: SourceText): Change {
        val run = operation.run
        val at = position(operation.block)
        val records = blocks[at].records
        checkReplace(run, records, at, source)
        val start = run.start.toInt()
        val end = start + run.removed.toInt()
        val removed = ArrayList(records.subList(start, end))
        val ancestors =
            run.ancestors.map { ancestor ->
                val index = ancestor.index.toInt()
                IndexedValue(index, records[index])
            }
        records.subList(start, end).clear()
        records.addAll(start, run.records)
        for (ancestor in run.ancestors) {
            val index = ancestor.index.toInt()
            records[index] = records[index].copy(size = ancestor.size, end = ancestor.end)
        }
        return Change.ReplacedRun(at, start, run.records.size, removed, ancestors)
    }

    private fun update(operation: PatchOperation.Update): Change {
        val at = position(operation.block)
        val records = blocks[at].records
        if (operation.index >= records.size) {
            reject(PatchFailure.RECORD_INDEX)
        }
        val index = operation.index.toInt()
        val previous = records[index]
        if (operation.kind.isSegment && previous.size != 1L) {
            reject(PatchFailure.SEGMENT)
        }
        records[index] =
            previous.copy(
                kind = operation.kind,
                flags = operation.flags,
                values = operation.values,
                strings = operation.strings,
            )
        return Change.UpdatedRecord(previous, index, at)
    }

    /** Runs the checks of a Replace against the records of its block before they change. */
    private fun checkReplace(
        run: PatchRun,
        records: List<PatchRecord>,
        at: Int,
        source: SourceText,
    ) {
        checkRunIndexes(run, records)
        checkAncestors(run, records)
        val root = run.ancestors.first()
        if (records[run.ancestors.last().index.toInt()].kind.isSegment) {
            reject(PatchFailure.SEGMENT)
        }
        if (!rangesNest(run, records)) {
            reject(PatchFailure.RANGE)
        }
        checkNeighbors(records[0].start, root.end, at, replacesBlock = true)
        val changedInsideSource =
            run.records.all { source.holds(it.start, it.end) } &&
                run.ancestors.all { source.holds(it.end, it.end) }
        if (!changedInsideSource) {
            reject(PatchFailure.SOURCE_RANGE)
        }
        checkPlainText(root.end)
    }

    private fun position(id: ULong): Int = positions[id] ?: reject(PatchFailure.MISSING_BLOCK)

    private fun insertBlock(block: ModelBlock, at: Int) {
        blocks.add(at, block)
        for (position in at until blocks.size) {
            positions[blocks[position].id] = position
        }
    }

    private fun removeBlock(at: Int): ModelBlock {
        val block = blocks.removeAt(at)
        positions.remove(block.id)
        for (position in at until blocks.size) {
            positions[blocks[position].id] = position
        }
        return block
    }

    private fun checkNeighbors(start: Long, end: Long, at: Int, replacesBlock: Boolean) {
        val next = if (replacesBlock) at + 1 else at
        val afterPrevious = at == 0 || blocks[at - 1].end <= start
        val beforeNext = next >= blocks.size || end <= blocks[next].start
        if (!afterPrevious || !beforeNext) {
            reject(PatchFailure.RANGE)
        }
    }

    private fun checkPlainText(end: Long) {
        val offset = plainTextFrom
        if (offset != null && end > offset) {
            reject(PatchFailure.PLAIN_TEXT_OFFSET)
        }
    }
}

private fun checkRunIndexes(run: PatchRun, records: List<PatchRecord>) {
    if (run.start == 0L || run.start > records.size || run.start + run.removed > records.size) {
        reject(PatchFailure.RECORD_INDEX)
    }
}

private fun checkAncestors(run: PatchRun, records: List<PatchRecord>) {
    fun depth(index: Long): Int? = if (index < records.size) records[index.toInt()].depth else null

    fun subtreeEnd(index: Long): Long =
        index + if (index < records.size) records[index.toInt()].size else 0L

    val ancestors = run.ancestors
    val chainHolds =
        ancestors.firstOrNull()?.index == 0L &&
            ancestors.zipWithNext().all { (parent, child) ->
                child.index > parent.index &&
                    child.index < subtreeEnd(parent.index) &&
                    depth(child.index) == depth(parent.index)?.plus(1)
            }
    val parent = ancestors.lastOrNull()
    if (!chainHolds || parent == null) {
        reject(PatchFailure.ANCESTOR)
    }
    val childDepth = depth(parent.index)?.plus(1)
    val parentEnd = subtreeEnd(parent.index)
    val start = run.start
    val end = start + run.removed

    fun isBoundary(index: Long): Boolean = index == parentEnd || depth(index) == childDepth

    val runHolds =
        start > parent.index &&
            end <= parentEnd &&
            isBoundary(start) &&
            isBoundary(end) &&
            (run.records.firstOrNull()?.let { it.depth == childDepth } ?: true)
    val sizesHold =
        ancestors.all { ancestor ->
            val old = subtreeEnd(ancestor.index) - ancestor.index
            old + run.records.size == ancestor.size + run.removed
        }
    if (!runHolds || !sizesHold) {
        reject(PatchFailure.ANCESTOR)
    }
}

/**
 * Returns whether the ranges of a block nest after a Replace, given that they nested before it and
 * that the decoder already checked the ranges inside the run.
 *
 * The ancestor entries give every range that a Replace changes, so the check reads the run, the
 * ancestors and the sibling after each of them. Finding the sibling before the run or the last
 * child of an ancestor also reads that one record's subtree. The rest of the block is not read.
 */
private fun rangesNest(run: PatchRun, records: List<PatchRecord>): Boolean {
    val start = run.start.toInt()
    val removed = run.removed.toInt()
    val inserted = run.records.size

    fun record(index: Int): PatchRecord =
        when {
            index < start -> records[index]
            index < start + inserted -> run.records[index - start]
            else -> records[index - inserted + removed]
        }

    fun lastChild(parent: Int, end: Int): PatchRecord? {
        val childDepth = record(parent).depth + 1
        var candidate = end - 1
        while (candidate > parent) {
            val child = record(candidate)
            if (child.depth == childDepth) {
                return child
            }
            candidate -= 1
        }
        return null
    }

    val parent = run.ancestors.last()
    val parentIndex = parent.index.toInt()
    val first = run.records.firstOrNull()
    if (first != null) {
        val childDepth = records[parentIndex].depth + 1
        val last = run.records.lastOrNull { it.depth == childDepth } ?: return false
        val previousEnd = lastChild(parentIndex, start)?.end ?: records[parentIndex].start
        val next = start + inserted
        if (first.start < previousEnd || last.end > parent.end) {
            return false
        }
        if (next < parentIndex + parent.size && record(next).start < last.end) {
            return false
        }
    }
    for ((level, ancestor) in run.ancestors.withIndex()) {
        val index = ancestor.index.toInt()
        val end = (index + ancestor.size).toInt()
        if (records[index].start > ancestor.end) {
            return false
        }
        if (level > 0) {
            val above = run.ancestors[level - 1]
            if (ancestor.end > above.end) {
                return false
            }
            if (end < above.index + above.size && record(end).start < ancestor.end) {
                return false
            }
        }
        val below = run.ancestors.getOrNull(level + 1)
        if (below != null && below.index + below.size == index + ancestor.size) {
            continue
        }
        val child = lastChild(index, end)
        if (child != null && child.end > ancestor.end) {
            return false
        }
    }
    return true
}
