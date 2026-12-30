package com.rork.markdown

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertNotEquals
import kotlin.test.assertNull

internal class MarkdownStyleTest {
    @Test
    fun `styles with the same values are equal`() {
        fun style(size: Float) = MarkdownStyle {
            text.size = size
            heading(2).color = 7
            blockSpacing = 4f
        }
        assertEquals(style(17f), style(17f))
        assertEquals(style(17f).hashCode(), style(17f).hashCode())
        assertNotEquals(style(17f), style(18f))
        assertNotEquals(style(17f), MarkdownStyle {})
        assertEquals(MarkdownStyle {}, MarkdownStyle { text.size = 17f; text.size = null })
    }

    @Test
    fun `a builder starts with a style and does not change it`() {
        val style = MarkdownStyle { quote.indentation = 9f }
        val builder = MarkdownStyle.Builder(style)
        assertEquals(style, builder.build())
        val before = builder.build()
        builder.quote.indentation = 10f
        builder.heading(6).weight = 500
        assertEquals(style, before)
        assertEquals(9f, MarkdownStyle.Builder(style).quote.indentation)
        assertNotEquals(style, builder.build())
    }

    @Test
    fun `a number that makes no sense counts as zero or as not set`() {
        val part = MarkdownStyle.Builder().codeBlock
        for (number in listOf(-1f, 0f, Float.NaN, Float.NEGATIVE_INFINITY)) {
            part.size = 17f
            part.size = number
            assertNull(part.size, "$number")
            part.cornerRadius = number
            assertEquals(0f, part.cornerRadius, "$number")
        }
        for (number in listOf(Float.POSITIVE_INFINITY, Float.MAX_VALUE)) {
            part.size = number
            part.cornerRadius = number
            assertEquals(listOf(1e6f, 1e6f), listOf(part.size, part.cornerRadius))
        }
        part.weight = Int.MAX_VALUE
        assertEquals(1000, part.weight)
        part.weight = 0
        assertEquals(1, part.weight)
    }

    @Test
    fun `headings have six levels`() {
        val style = MarkdownStyle.Builder()
        for (level in listOf(0, 7)) {
            assertFailsWith<IllegalArgumentException> { style.heading(level) }
        }
    }
}
