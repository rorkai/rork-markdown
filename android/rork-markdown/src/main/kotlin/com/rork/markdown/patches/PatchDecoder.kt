package com.rork.markdown.patches

/**
 * The header of a patch that passed the header checks.
 *
 * @property flags The flag bits. A reader ignores every bit other than bits 0 and 1.
 * @property length The length of the header in bytes, which is where the section table starts.
 * @property sectionCount The number of entries in the section table.
 */
internal class PatchHeader(
    val flags: Int,
    val generation: ULong,
    val baseRevision: ULong,
    val newRevision: ULong,
    val length: Int,
    val sectionCount: Long,
) {
    /** Whether the patch is a full replacement, which builds a new reply from an empty model. */
    val isFullReplacement: Boolean
        get() = flags and PatchFormat.FULL_REPLACEMENT_FLAG != 0

    /** Whether the core replaced malformed UTF-8 in its input with U+FFFD. */
    val replacedInput: Boolean
        get() = flags and PatchFormat.REPLACED_INPUT_FLAG != 0
}

/**
 * One record of a block, as a patch writes it.
 *
 * A range counts UTF-16 code units of the reply's source, from [start] up to but not including
 * [end]. A field that the format writes as an unsigned 32-bit number is a [Long] here, which holds
 * every such value and the sum of any two of them.
 *
 * @property depth The depth below the block's root, which is 0 for the root.
 * @property size The number of records in the record's subtree, counting the record itself.
 * @property values The four values, whose meaning depends on the kind.
 * @property strings The strings that the values reference, in the order of the values.
 */
internal data class PatchRecord(
    val kind: RecordKind,
    val flags: Int,
    val depth: Int,
    val size: Long,
    val start: Long,
    val end: Long,
    val values: List<Long>,
    val strings: List<String>,
)

/**
 * An ancestor entry of a Replace, which gives the ancestor's subtree after the change.
 *
 * @property index The index of the ancestor in its block.
 */
internal data class PatchAncestor(val index: Long, val size: Long, val end: Long)

/**
 * The records that a Replace removes from a block, and the records it inserts in their place.
 *
 * @property start The index in the block of the first record to remove. If the run removes
 *   nothing, the inserted records go before the record at this index, or after the parent's last
 *   child when the index is one past the end of the parent's subtree.
 * @property records The records to insert, which form whole subtrees.
 * @property ancestors The ancestor entries from the block's root down to the parent of the run.
 */
internal data class PatchRun(
    val start: Long,
    val removed: Long,
    val records: List<PatchRecord>,
    val ancestors: List<PatchAncestor>,
)

internal sealed interface PatchOperation {
    /** Adds a block after the block with the id [after], or first when [after] is 0. */
    data class Insert(val block: ULong, val after: ULong, val records: List<PatchRecord>) :
        PatchOperation

    /** Removes a run of records from a block and inserts new records in their place. */
    data class Replace(val block: ULong, val run: PatchRun) : PatchOperation

    /** Changes the kind, flags and values of one record, and leaves the tree and every range. */
    data class Update(
        val block: ULong,
        val index: Long,
        val kind: RecordKind,
        val flags: Int,
        val values: List<Long>,
        val strings: List<String>,
    ) : PatchOperation

    data class Remove(val block: ULong) : PatchOperation

    /** Shows the source as plain text from a UTF-16 offset on. */
    data class PlainTextFromHere(val offset: Long) : PatchOperation
}

/**
 * An entry of the diagnostics section, which tells the platform what the core did with its input.
 *
 * @property code The code, which a reader may not know.
 * @property start The start of the range the entry is about, in UTF-16 code units of the source.
 * @property end The end of the range the entry is about, in UTF-16 code units of the source.
 */
internal data class PatchDiagnostic(
    val code: Long,
    val value: Long,
    val start: Long,
    val end: Long,
) {
    companion object {
        /** The code which says that the core replaced malformed UTF-8 in the range with U+FFFD. */
        const val REPLACED_INPUT_CODE: Long = 1
    }
}

/**
 * The operations and diagnostics of a patch that passed every decoding check.
 *
 * @property diagnostics Every diagnostic in the patch, including those whose code the reader does
 *   not know.
 */
internal class PatchBody(
    val operations: List<PatchOperation>,
    val diagnostics: List<PatchDiagnostic>,
)

/**
 * The decoding stages of patch format 1.0, which turn the bytes of a patch into a header and a
 * body.
 *
 * The decoder reads every integer as little-endian from any byte offset, so the bytes need no
 * alignment. Each operation takes time in proportion to the number of records it names. The
 * decoder checks only what the bytes alone can show, and [PatchConsumer] runs the checks that need
 * the model.
 */
internal object PatchDecoder {
    /**
     * Runs the header checks and returns the header.
     *
     * @throws PatchRejection The first of the checks `truncated`, `magic`, `major-version`,
     *   `header-length` and `patch-length` that fails.
     */
    fun header(patch: ByteArray): PatchHeader {
        if (patch.size < PatchFormat.HEADER_LENGTH) {
            reject(PatchFailure.TRUNCATED)
        }
        if (PatchFormat.magic.indices.any { patch[it] != PatchFormat.magic[it] }) {
            reject(PatchFailure.MAGIC)
        }
        if (patch.u16(4) != PatchFormat.MAJOR_VERSION) {
            reject(PatchFailure.MAJOR_VERSION)
        }
        val headerLength = patch.u32(8)
        if (headerLength < PatchFormat.HEADER_LENGTH || headerLength > patch.size) {
            reject(PatchFailure.HEADER_LENGTH)
        }
        if (patch.u32(12) != patch.size.toLong()) {
            reject(PatchFailure.PATCH_LENGTH)
        }
        return PatchHeader(
            flags = patch.u32(16).toInt(),
            generation = patch.u64(24),
            baseRevision = patch.u64(32),
            newRevision = patch.u64(40),
            length = headerLength.toInt(),
            sectionCount = patch.u32(20),
        )
    }

    /**
     * Runs the section and operation checks on a patch whose header passed its checks.
     *
     * The operations come back decoded but not applied, so they can still fail the checks that
     * [PatchConsumer] runs against its model.
     *
     * @param header The header that [header] returned for the same bytes.
     * @throws PatchRejection The first section, operation or record check that fails, from
     *   `section-table` through `utf8`.
     */
    fun body(patch: ByteArray, header: PatchHeader): PatchBody {
        val sections = sections(patch, header)
        val diagnostics =
            List(sections.diagnostics.length / PatchFormat.DIAGNOSTIC_LENGTH) { entry ->
                val at = sections.diagnostics.offset + entry * PatchFormat.DIAGNOSTIC_LENGTH
                PatchDiagnostic(
                    code = patch.u32(at),
                    value = patch.u32(at + 4),
                    start = patch.u32(at + 8),
                    end = patch.u32(at + 12),
                )
            }
        val reader = OperationReader(patch, sections, header.isFullReplacement)
        return PatchBody(reader.operations(), diagnostics)
    }

    private fun sections(patch: ByteArray, header: PatchHeader): Sections {
        val tableEnd = header.length + header.sectionCount * PatchFormat.SECTION_ENTRY_LENGTH
        if (tableEnd > patch.size) {
            reject(PatchFailure.SECTION_TABLE)
        }
        val entries =
            List(header.sectionCount.toInt()) { entry ->
                val at = header.length + entry * PatchFormat.SECTION_ENTRY_LENGTH
                val offset = patch.u32(at + 8)
                val length = patch.u32(at + 12)
                if (offset < tableEnd || offset + length > patch.size) {
                    reject(PatchFailure.SECTION_BOUNDS)
                }
                patch.u32(at) to Section(offset.toInt(), length.toInt())
            }
        val ordered = entries.map { it.second }.filter { it.length > 0 }.sortedBy { it.offset }
        if (ordered.zipWithNext().any { (first, second) -> first.end > second.offset }) {
            reject(PatchFailure.SECTION_OVERLAP)
        }
        val found = arrayOfNulls<Section>(KNOWN_SECTION_KINDS)
        for ((kind, section) in entries) {
            if (kind < 1 || kind > KNOWN_SECTION_KINDS) {
                continue
            }
            val slot = kind.toInt() - 1
            if (found[slot] != null) {
                reject(PatchFailure.DUPLICATE_SECTION)
            }
            found[slot] = section
        }
        val sections = Sections(found.map { it ?: Section(0, 0) })
        if (sections.records.length % PatchFormat.RECORD_LENGTH != 0) {
            reject(PatchFailure.RECORDS)
        }
        if (sections.diagnostics.length % PatchFormat.DIAGNOSTIC_LENGTH != 0) {
            reject(PatchFailure.DIAGNOSTICS)
        }
        return sections
    }

    private const val KNOWN_SECTION_KINDS = 4
}

private class Section(val offset: Int, val length: Int) {
    val end: Int
        get() = offset + length
}

private class Sections(known: List<Section>) {
    val operations = known[0]
    val records = known[1]
    val strings = known[2]
    val diagnostics = known[3]
}

private enum class RunShape {
    BLOCK,
    SUBTREES,
}

private class OpenRecord(
    val endIndex: Long,
    val depth: Int,
    val start: Long,
    val end: Long,
    var lastChildEnd: Long,
)

private class OperationReader(
    private val patch: ByteArray,
    private val sections: Sections,
    private val isFullReplacement: Boolean,
) {
    private val pooledStrings = HashMap<Long, String>()

    private companion object {
        const val MINIMUM_POOLED_LENGTH = 256L
    }

    fun operations(): List<PatchOperation> {
        val end = sections.operations.end
        var at = sections.operations.offset
        val operations = ArrayList<PatchOperation>()
        var followsPlainText = false
        while (at < end) {
            val opcode = PatchOpcode.of(field(at))
            val allowed =
                !isFullReplacement ||
                    opcode == PatchOpcode.INSERT ||
                    opcode == PatchOpcode.PLAIN_TEXT_FROM_HERE
            if (opcode == null || !allowed) {
                reject(PatchFailure.OPCODE)
            }
            if (followsPlainText) {
                reject(PatchFailure.PLAIN_TEXT_POSITION)
            }
            var ancestorCount = 0
            if (opcode == PatchOpcode.REPLACE) {
                ancestorCount = field(at + 2)
                if (ancestorCount !in 1..PatchFormat.MAXIMUM_ANCESTOR_COUNT) {
                    reject(PatchFailure.ANCESTOR_COUNT)
                }
            }
            val length = opcode.length(ancestorCount)
            if (at.toLong() + length > end) {
                reject(PatchFailure.OPERATION_BOUNDS)
            }
            operations.add(operation(opcode, at))
            followsPlainText = opcode == PatchOpcode.PLAIN_TEXT_FROM_HERE
            at += length
        }
        return operations
    }

    private fun field(at: Int): Int {
        if (at.toLong() + 2 > sections.operations.end) {
            reject(PatchFailure.OPERATION_BOUNDS)
        }
        return patch.u16(at)
    }

    private fun operation(opcode: PatchOpcode, at: Int): PatchOperation =
        when (opcode) {
            PatchOpcode.INSERT -> {
                val count = patch.u32(at + 4)
                if (count == 0L) {
                    reject(PatchFailure.RECORD_REFERENCE)
                }
                PatchOperation.Insert(
                    block = patch.u64(at + 8),
                    after = patch.u64(at + 16),
                    records = run(first = patch.u32(at + 24), count = count, RunShape.BLOCK),
                )
            }
            PatchOpcode.REPLACE -> {
                val ancestors =
                    List(patch.u16(at + 2)) { entry ->
                        val base =
                            at + PatchFormat.REPLACE_LENGTH +
                                entry * PatchFormat.ANCESTOR_ENTRY_LENGTH
                        PatchAncestor(
                            index = patch.u32(base),
                            size = patch.u32(base + 4),
                            end = patch.u32(base + 8),
                        )
                    }
                val records =
                    run(first = patch.u32(at + 24), count = patch.u32(at + 20), RunShape.SUBTREES)
                PatchOperation.Replace(
                    block = patch.u64(at + 8),
                    run =
                        PatchRun(
                            start = patch.u32(at + 4),
                            removed = patch.u32(at + 16),
                            records = records,
                            ancestors = ancestors,
                        ),
                )
            }
            PatchOpcode.UPDATE -> {
                val kind = RecordKind(patch.u16(at + 2))
                val values = values(at + 20)
                PatchOperation.Update(
                    block = patch.u64(at + 8),
                    index = patch.u32(at + 4),
                    kind = kind,
                    flags = patch.u16(at + 16),
                    values = values,
                    strings = strings(kind, values),
                )
            }
            PatchOpcode.REMOVE -> PatchOperation.Remove(block = patch.u64(at + 8))
            PatchOpcode.PLAIN_TEXT_FROM_HERE ->
                PatchOperation.PlainTextFromHere(offset = patch.u32(at + 4))
        }

    private fun run(first: Long, count: Long, shape: RunShape): List<PatchRecord> {
        val available = sections.records.length / PatchFormat.RECORD_LENGTH
        if (count > 0 && first + count > available) {
            reject(PatchFailure.RECORD_REFERENCE)
        }
        val records = ArrayList<PatchRecord>(count.toInt())
        val open = ArrayList<OpenRecord>()
        var lastTopEnd = 0L
        for (position in 0 until count.toInt()) {
            val index = first.toInt() + position
            var record = record(sections.records.offset + index * PatchFormat.RECORD_LENGTH)
            while (open.isNotEmpty() && open.last().endIndex <= position) {
                open.removeAt(open.lastIndex)
            }
            val parent = open.lastOrNull()
            checkSubtree(record, position, count, shape, parent)
            checkDepth(record, shape, parent, records.firstOrNull())
            if (parent == null) {
                lastTopEnd = checkTopLevelRange(record, lastTopEnd)
            } else {
                checkChildRange(record, parent)
            }
            if (record.kind.referenceCount > 0) {
                record = record.copy(strings = strings(record.kind, record.values))
            }
            open.add(
                OpenRecord(
                    endIndex = position + record.size,
                    depth = record.depth,
                    start = record.start,
                    end = record.end,
                    lastChildEnd = record.start,
                ),
            )
            records.add(record)
        }
        return records
    }

    private fun record(at: Int): PatchRecord =
        PatchRecord(
            kind = RecordKind(patch.u16(at)),
            flags = patch.u16(at + 2),
            depth = patch.u16(at + 4),
            size = patch.u32(at + 8),
            start = patch.u32(at + 12),
            end = patch.u32(at + 16),
            values = values(at + 20),
            strings = emptyList(),
        )

    private fun values(at: Int): List<Long> = List(4) { patch.u32(at + it * 4) }

    private fun strings(kind: RecordKind, values: List<Long>): List<String> {
        val pool = sections.strings
        for (reference in 0 until kind.referenceCount) {
            if (values[reference * 2] + values[reference * 2 + 1] > pool.length) {
                reject(PatchFailure.STRING_REFERENCE)
            }
        }
        return List(kind.referenceCount) { reference ->
            val offset = values[reference * 2]
            val length = values[reference * 2 + 1]
            if (length >= MINIMUM_POOLED_LENGTH) {
                pooledStrings.getOrPut((offset shl 32) or length) { string(pool, offset, length) }
            } else {
                string(pool, offset, length)
            }
        }
    }

    private fun string(pool: Section, offset: Long, length: Long): String {
        val from = pool.offset + offset.toInt()
        if (!isWellFormedUtf8(patch, from, from + length.toInt())) {
            reject(PatchFailure.UTF8)
        }
        return String(patch, from, length.toInt(), Charsets.UTF_8)
    }

    private fun checkSubtree(
        record: PatchRecord,
        position: Int,
        count: Long,
        shape: RunShape,
        parent: OpenRecord?,
    ) {
        val limit = parent?.endIndex ?: count
        val coversBlock = shape == RunShape.SUBTREES || position > 0 || record.size == count
        val segmentHasChildren = record.kind.isSegment && record.size != 1L
        val overruns = position + record.size > limit
        if (record.size == 0L || overruns || segmentHasChildren || !coversBlock) {
            reject(PatchFailure.SUBTREE)
        }
    }

    private fun checkDepth(
        record: PatchRecord,
        shape: RunShape,
        parent: OpenRecord?,
        first: PatchRecord?,
    ) {
        val expected =
            when {
                parent != null -> parent.depth + 1
                shape == RunShape.BLOCK -> 0
                first != null -> first.depth
                else -> record.depth
            }
        if (record.depth != expected) {
            reject(PatchFailure.DEPTH)
        }
    }

    private fun checkChildRange(record: PatchRecord, parent: OpenRecord) {
        val inside = record.start >= parent.start && record.end <= parent.end
        if (record.start > record.end || !inside || record.start < parent.lastChildEnd) {
            reject(PatchFailure.RANGE)
        }
        parent.lastChildEnd = record.end
    }

    private fun checkTopLevelRange(record: PatchRecord, previousEnd: Long): Long {
        if (record.start > record.end || record.start < previousEnd) {
            reject(PatchFailure.RANGE)
        }
        return record.end
    }
}

private fun ByteArray.u16(at: Int): Int =
    (this[at].toInt() and 0xFF) or ((this[at + 1].toInt() and 0xFF) shl 8)

private fun ByteArray.u32(at: Int): Long = u16(at).toLong() or (u16(at + 2).toLong() shl 16)

private fun ByteArray.u64(at: Int): ULong = u32(at).toULong() or (u32(at + 4).toULong() shl 32)

/**
 * Returns whether the bytes from [from] up to [to] are well-formed UTF-8, as table 3-7 of the
 * Unicode Standard defines it.
 *
 * The check follows the table instead of a platform decoder, so every runtime rejects the same
 * bytes.
 */
private fun isWellFormedUtf8(bytes: ByteArray, from: Int, to: Int): Boolean {
    var index = from
    while (index < to) {
        val lead = bytes[index].toInt() and 0xFF
        index += 1
        if (lead < 0x80) {
            continue
        }
        val continuationCount =
            when (lead) {
                in 0xC2..0xDF -> 1
                in 0xE0..0xEF -> 2
                in 0xF0..0xF4 -> 3
                else -> return false
            }
        if (index + continuationCount > to) {
            return false
        }
        val secondLow =
            when (lead) {
                0xE0 -> 0xA0
                0xF0 -> 0x90
                else -> 0x80
            }
        val secondHigh =
            when (lead) {
                0xED -> 0x9F
                0xF4 -> 0x8F
                else -> 0xBF
            }
        for (offset in 0 until continuationCount) {
            val byte = bytes[index + offset].toInt() and 0xFF
            val low = if (offset == 0) secondLow else 0x80
            val high = if (offset == 0) secondHigh else 0xBF
            if (byte !in low..high) {
                return false
            }
        }
        index += continuationCount
    }
    return true
}
