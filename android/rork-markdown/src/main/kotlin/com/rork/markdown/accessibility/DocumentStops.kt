package com.rork.markdown.accessibility

import java.nio.ByteBuffer
import kotlin.math.ceil
import kotlin.math.max
import kotlin.math.sqrt

/**
 * The stops of a screen reader in a document, and the lists and the tables around them.
 *
 * Each stop, each list and each table has a number, which it keeps as long as the document has it.
 * A card in an item, such as that of code, has no list in the core. While the list goes on below it,
 * the card belongs to that list here, because the nodes of a list hold all that lies between them.
 *
 * `Document::stops` in `crates/rork-markdown-android/src/document/accessibility.rs` describes the
 * bytes.
 */
internal class DocumentStops(bytes: ByteArray) {
    /** Some stops that belong together. */
    sealed class Group {
        /** The numbers of the stops and the groups in it, in the order of the text. */
        var children: List<Int> = emptyList()
    }

    /**
     * A list.
     *
     * @property level The number of lists around its items, which is 1 for a list in no other one.
     */
    class TextList(val itemCount: Int, val level: Int) : Group()

    /** A table, whose rows count the header. */
    class Table(val rowCount: Int, val columnCount: Int) : Group()

    /**
     * A part of a long document, list or table, which means nothing to the reader.
     *
     * Android compares each child of a node with all others, so the time for a long row of children
     * grows with the square of their number.
     */
    class Section : Group()

    /** The numbers of the stops and the groups outside of others, in their order. */
    val roots: List<Int>

    /** The ids of the blocks of code that views of the app show, by the numbers of their stops. */
    val codeViews: Map<Int, Long>

    /** The largest number of all, or -1 without any. */
    val last: Int

    /** The numbers of the stops by their index. */
    private val stops: IntArray

    /** The numbers of the groups around the stops by the index of the stop, or [NONE]. */
    private val around: IntArray

    /** The number and the index of each stop in one value, sorted by the numbers. */
    private val sorted: LongArray
    private val groups = HashMap<Int, Group>()

    /** The numbers of the groups around the groups that the document has. */
    private val parents = HashMap<Int, Int?>()

    init {
        val rest = ByteBuffer.wrap(bytes)
        fun number() = rest.getInt().takeIf { it >= 0 }
        val outer = HashMap<Int, Int?>()
        repeat(rest.getInt()) {
            val number = rest.getInt()
            outer[number] = number()
            val isTable = rest.getInt() == TABLE
            val (first, second) = rest.getInt() to rest.getInt()
            groups[number] = if (isTable) Table(first, second) else TextList(first, second)
        }
        val count = rest.getInt()
        stops = IntArray(count)
        around = IntArray(count)
        val ends = HashMap<Int, Int>()
        for (index in stops.indices) {
            stops[index] = rest.getInt()
            around[index] = rest.getInt()
            var group = around[index].takeIf { it >= 0 }
            while (group != null) {
                ends[group] = index
                group = outer[group]
            }
        }
        codeViews = (0 until rest.getInt()).associate { rest.getInt() to rest.getLong() }
        sorted = LongArray(count) { (stops[it].toLong() shl Int.SIZE_BITS) or it.toLong() }
        sorted.sort()

        val open = ArrayDeque<Int>()
        val outermost = ArrayList<Int>()
        val children = HashMap<Int, ArrayList<Int>>()
        fun childrenOf(group: Int?) =
            if (group == null) outermost else children.getOrPut(group, ::ArrayList)
        fun open(group: Int) {
            if (group in parents) return
            outer[group]?.let(::open)
            val parent = outer[group] ?: open.lastOrNull()
            parents[group] = parent
            childrenOf(parent) += group
            open += group
        }
        for ((index, number) in stops.withIndex()) {
            while (open.isNotEmpty() && ends.getValue(open.last()) < index) open.removeLast()
            if (around[index] >= 0) open(around[index]) else around[index] = open.lastOrNull() ?: NONE
            childrenOf(around[index].takeIf { it >= 0 }) += number
        }
        last = max(stops.maxOrNull() ?: -1, parents.keys.maxOrNull() ?: -1)
        for ((number, list) in children) groups.getValue(number).children = inSections(list, number)
        roots = inSections(outermost, null)
    }

    /**
     * Returns the numbers of children, or those of sections with all of them when there are many.
     *
     * The number of a section is negative and comes from that of its first child, so it stays the
     * same while text arrives.
     */
    private fun inSections(children: List<Int>, parent: Int?): List<Int> {
        if (children.size <= SECTION_SIZE) return children
        val size = max(SECTION_SIZE, ceil(sqrt(children.size.toFloat())).toInt())
        return children.chunked(size) { part ->
            val section = FIRST_SECTION - part.first()
            for (number in part) {
                val index = index(number)
                if (index == null) parents[number] = section else around[index] = section
            }
            groups[section] = Section().apply { this.children = part.toList() }
            parents[section] = parent
            section
        }
    }

    /** Returns the index of a stop in the document, or `null` for any other number. */
    fun index(number: Int): Int? {
        val place = sorted.binarySearch(number.toLong() shl Int.SIZE_BITS)
        val next = sorted.getOrNull(if (place < 0) place.inv() else place) ?: return null
        return next.toInt().takeIf { (next shr Int.SIZE_BITS).toInt() == number }
    }

    /** Returns the number of the stop at an index. */
    fun number(index: Int): Int = stops[index]

    /** Returns the group with a number, or `null` for any other number. */
    fun group(number: Int): Group? = groups[number]?.takeIf { number in parents }

    /** Returns the number of the group around another number, or `null` without one. */
    fun parent(number: Int): Int? {
        val index = index(number) ?: return parents[number]
        return around[index].takeIf { it != NONE }
    }

    /** Returns the list or the table around a stop, or `null` outside of both. */
    fun groupAround(number: Int): Group? {
        val groups = generateSequence(parent(number), ::parent).mapNotNull(::group)
        return groups.firstOrNull { it !is Section }
    }

    private companion object {
        /** The number for no group, which no section has. */
        const val NONE = -1

        /** The number that a table has in place of the 0 of a list. */
        const val TABLE = 1

        /** The most children of a node, unless there are more than the square of this. */
        const val SECTION_SIZE = 200

        /** The number of a section whose first child has the number 0. No node may have the id -1. */
        const val FIRST_SECTION = -2
    }
}
