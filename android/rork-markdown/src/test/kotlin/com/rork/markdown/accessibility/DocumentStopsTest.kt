package com.rork.markdown.accessibility

import java.nio.ByteBuffer
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertIs
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** How the stops of a document lie in the nodes of its lists and tables. */
internal class DocumentStopsTest {
    /**
     * The list 9 has the items 1 and 5, and between them code and a table with the number 8. A view
     * of the app shows the code.
     */
    @Test
    fun aCardBetweenTwoItemsBelongsToTheirList() {
        val stops =
            stopsOf(
                groups = listOf(listOf(9, -1, 0, 2, 1), listOf(8, -1, 1, 1, 1), listOf(7, -1, 0, 0, 1)),
                stops = listOf(0 to -1, 1 to 9, 3 to -1, 4 to 8, 5 to 9, 6 to -1),
                codeViews = mapOf(3 to Long.MAX_VALUE),
            )
        assertEquals(listOf(0, 9, 6), stops.roots)
        assertEquals(listOf(1, 3, 8, 5), stops.group(9)?.children)
        assertEquals(listOf(4), stops.group(8)?.children)
        assertEquals(9, stops.parent(8))
        assertIs<DocumentStops.TextList>(stops.groupAround(3))
        assertIs<DocumentStops.Table>(stops.groupAround(4))
        assertNull(stops.group(7))
        assertEquals(9, stops.last)
        assertEquals(3, stops.index(4))
        assertNull(stops.index(2))
        assertEquals(mapOf(3 to Long.MAX_VALUE), stops.codeViews)
    }

    @Test
    fun aLongListAndALongDocumentHaveSections() {
        val items = List(1_000) { it * 2 + 1 to 0 }
        val paragraphs = List(1_000) { it * 2 + 2 to -1 }
        val stops =
            stopsOf(
                groups = listOf(listOf(0, -1, 0, 1_000, 1)),
                stops = paragraphs.reversed() + items,
            )
        val read = ArrayList<Int>()
        fun visit(numbers: List<Int>, parent: Int?) {
            assertTrue(numbers.size <= 200)
            for (number in numbers) {
                assertEquals(parent, stops.parent(number))
                val group = stops.group(number)
                if (group == null) read += number else visit(group.children, number)
            }
        }
        visit(stops.roots, null)
        assertEquals((paragraphs.reversed() + items).map { it.first }, read)
        assertEquals(1_000, assertIs<DocumentStops.TextList>(stops.groupAround(1_001)).itemCount)
        assertNull(stops.groupAround(1_000))
        assertEquals(List(2_000) { it }, read.map { stops.index(it) })
    }

    /** Returns the stops that the core describes with these numbers. */
    private fun stopsOf(
        groups: List<List<Int>>,
        stops: List<Pair<Int, Int>>,
        codeViews: Map<Int, Long> = emptyMap(),
    ): DocumentStops {
        val numbers =
            listOf(groups.size) + groups.flatten() + stops.size + stops.flatMap { it.toList() } +
                codeViews.size
        val viewSize = Int.SIZE_BYTES + Long.SIZE_BYTES
        val bytes = ByteBuffer.allocate(numbers.size * Int.SIZE_BYTES + codeViews.size * viewSize)
        for (number in numbers) bytes.putInt(number)
        for ((number, block) in codeViews) bytes.putInt(number).putLong(block)
        return DocumentStops(bytes.array())
    }
}
