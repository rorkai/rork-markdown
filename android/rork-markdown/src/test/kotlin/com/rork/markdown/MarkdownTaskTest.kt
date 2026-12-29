package com.rork.markdown

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNotEquals
import kotlin.test.assertSame

internal class MarkdownTaskTest {
    private val text = "Lunch 🍜\n\n- [ ] Milk\n- [X] Tea"
    private val milk = MarkdownTask(12..14, text)
    private val tea = MarkdownTask(23..25, text)

    @Test
    fun `a task changes only its own box, also after the text grew`() {
        assertEquals(listOf(false, true), listOf(milk.isChecked, tea.isChecked))
        assertEquals("Lunch 🍜\n\n- [x] Milk\n- [X] Tea", milk.toggleIn(text))
        assertEquals("Lunch 🍜\n\n- [ ] Milk\n- [ ] Tea, green", tea.toggleIn("$text, green"))
    }

    @Test
    fun `a text that differs up to the end of the marker stays the same`() {
        for (other in listOf("", "Dinner", milk.toggleIn(text), text.replace("Lunch", "Snack"))) {
            assertSame(other, tea.toggleIn(other))
        }
    }

    @Test
    fun `a range without a marker is no task`() {
        for (range in listOf(12..13, 11..13, 13..12, -1..1, 28..32, IntRange.EMPTY)) {
            assertFailsWith<IllegalArgumentException>("$range") { MarkdownTask(range, text) }
        }
    }

    @Test
    fun `a marker whose bracket has an accent is no task`() {
        assertFailsWith<IllegalArgumentException> { MarkdownTask(2..4, "- [ ]\u0301 Milk") }
        val open = MarkdownTask(2..4, "- [ ]")
        assertEquals("- [x]", open.toggleIn("- [ ]"))
        assertEquals("- [ ]\u0301", open.toggleIn("- [ ]\u0301"))
    }

    @Test
    fun `tasks are equal when their texts are the same up to the end of the marker`() {
        val grown = MarkdownTask(12..14, "$text, green")
        assertEquals(milk, grown)
        assertEquals(milk.hashCode(), grown.hashCode())
        assertNotEquals(milk, MarkdownTask(12..14, milk.toggleIn(text)))
        assertNotEquals(milk, tea)
    }
}
