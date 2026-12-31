package com.rork.markdown

import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Rect
import android.os.LocaleList
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/** Gives headings, formulas and the lists of one level a look of their own. */
internal class BlockStyleTest {
    /** The line of the heading is 32 pixels high, and the box covers the padding around it. */
    @Test
    fun aHeadingHasABoxBehindItsTextAndItsPadding() = onMainThread {
        val plain = picture("# One\n\nText") {}
        val picture = picture("# One\n\nText") {
            heading(1).apply {
                backgroundColor = Color.MAGENTA
                horizontalPadding = 20f
                topPadding = 10f
                bottomPadding = 6f
            }
        }
        assertEquals(Rect(0, 0, VIEW_WIDTH, 48), picture.areaOf(Color.MAGENTA))
        val before = plain.areaOf(Color.BLUE)
        val after = picture.areaOf(Color.BLUE)
        assertEquals(10, after.top - before.top)
        assertEquals(16, after.bottom - before.bottom)
        val text = picture("# One") { heading(1).horizontalPadding = 20f }
        assertEquals(20, text.areaOf(Color.BLUE).left - picture("# One") {}.areaOf(Color.BLUE).left)
    }

    @Test
    fun aHeadingOrAFormulaInAListOrAQuoteHasNoBox() = onMainThread {
        val text = "- # One\n\n  $\$x$$\n\n> # Two\n>\n> $\$y$$"
        val boxes = picture(text) {
            heading(1).backgroundColor = Color.MAGENTA
            heading(1).horizontalPadding = 20f
            heading(1).topPadding = 20f
            mathBlock.borderWidth = 2f
            mathBlock.borderColor = Color.MAGENTA
            mathBlock.verticalPadding = 30f
        }
        assertTrue(boxes.sameAs(picture(text) {}))
    }

    /** The color has some transparency, which would show where the two lines lie on each other. */
    @Test
    fun aBorderCanLieOnSomeSides() = onMainThread {
        for ((language, start) in listOf("en" to 1, "ar" to VIEW_WIDTH - 2)) {
            fun box(radius: Float) = picture("# One", language) {
                heading(1).apply {
                    borderColor = Color.argb(128, 255, 0, 255)
                    borderWidth = 4f
                    horizontalPadding = 20f
                    borderSides = setOf(MarkdownSide.START, MarkdownSide.BOTTOM)
                    cornerRadius = radius
                }
            }
            val square = box(radius = 0f)
            val line = square.getPixel(start, 0)
            assertTrue(line != Color.WHITE)
            for (y in 0 until 32) assertEquals(line, square.getPixel(start, y), "$language, $y")
            for (y in 28 until 32) assertEquals(line, square.getPixel(VIEW_WIDTH / 2, y))
            assertEquals(Color.WHITE, square.getPixel(VIEW_WIDTH - 1 - start, 1), language)
            assertEquals(Color.WHITE, square.getPixel(VIEW_WIDTH / 2, 1), language)
            val round = box(radius = 16f)
            assertEquals(Color.WHITE, round.getPixel(start, 30), language)
            assertEquals(line, round.getPixel(start, 14), language)
        }
    }

    /** The line of the heading is 32 pixels high, so the padding makes the room for the text. */
    @Test
    fun aBorderOnAllSidesFollowsTheCorners() = onMainThread {
        fun box(radius: Float) = picture("# One") {
            heading(1).apply {
                backgroundColor = Color.CYAN
                borderColor = Color.MAGENTA
                borderWidth = 12f
                cornerRadius = radius
                horizontalPadding = 20f
                topPadding = 20f
                bottomPadding = 20f
            }
        }
        val square = box(radius = 0f)
        assertEquals(Rect(0, 0, VIEW_WIDTH, 72), square.areaOf(Color.MAGENTA))
        assertEquals(Rect(12, 12, VIEW_WIDTH - 12, 60), square.areaOf(Color.CYAN))
        assertEquals(Color.MAGENTA, square.getPixel(0, 0))
        assertEquals(Color.CYAN, square.getPixel(12, 12))
        val round = box(radius = 24f)
        assertEquals(Color.WHITE, round.getPixel(1, 1))
        assertEquals(Color.MAGENTA, round.getPixel(13, 13))
        assertEquals(Color.CYAN, round.getPixel(20, 20))
    }

    /**
     * Only numbered lists show, so the space between the items of others does not count. No worker
     * lays out what lies below the screen.
     */
    @Test
    fun theHeightOfAListIsEstimatedWithoutTheSpaceOfOthers() {
        val text = List(2_000) { "1. Item" }.joinToString("\n\n")
        fun estimate(look: MarkdownStyle.Builder.() -> Unit): Int {
            lateinit var view: MarkdownView
            onMainThread {
                view = brightView(densityDpi = 160)
                view.document = MarkdownDocument(text).withWorkers(TestWorkers())
                view.style = MarkdownStyle(look)
            }
            return TestScreen(view).use { screen -> screen.onScreen { view.height } }
        }
        val usual = estimate {}
        assertEquals(usual, estimate { list(1, isOrdered = false).paragraphSpacing = 90f })
        assertTrue(usual < estimate { list.paragraphSpacing = 90f })
    }

    /** The heading is 32 pixels high. */
    @Test
    fun aBorderThatIsTooWideFillsTheBox() = onMainThread {
        val picture = picture("# One\n\nText") {
            heading(1).borderColor = Color.MAGENTA
            heading(1).borderWidth = 80f
        }
        assertEquals(Rect(0, 0, VIEW_WIDTH, 32), picture.areaOf(Color.MAGENTA))
        for (y in 0 until 32) assertEquals(Color.MAGENTA, picture.getPixel(VIEW_WIDTH / 2, y))
    }

    @Test
    fun aFormulaHasABoxAsWideAsTheView() = onMainThread {
        val picture = picture("$\$x$$") {
            mathBlock.apply {
                backgroundColor = Color.CYAN
                borderColor = Color.MAGENTA
                borderWidth = 3f
                verticalPadding = 12f
            }
        }
        assertEquals(Rect(0, 0, VIEW_WIDTH, picture.height), picture.areaOf(Color.MAGENTA))
        assertEquals(Rect(3, 3, VIEW_WIDTH - 3, picture.height - 3), picture.areaOf(Color.CYAN))
    }

    /** Each color is that of one list. The numbers of all other lists have the color of `list`. */
    @Test
    fun theListsOfALevelHaveALookOfTheirOwn() = onMainThread {
        val look: MarkdownStyle.Builder.() -> Unit = {
            list.markerColor = Color.GREEN
            list.tint = Color.BLACK
            list(level = 1, isOrdered = false).markerColor = Color.MAGENTA
            list(level = 1, isOrdered = false).tint = Color.YELLOW
            list(level = 2, isOrdered = true).markerColor = Color.CYAN
            list(level = 10, isOrdered = false).markerColor = Color.RED
        }
        val all = listOf(Color.GREEN, Color.MAGENTA, Color.CYAN, Color.RED)
        fun colors(text: String) = picture(text, look = look).colors()
        for ((text, color) in mapOf("- One" to Color.MAGENTA, "1. One" to Color.GREEN)) {
            assertEquals(listOf(color), all.filter { it in colors(text) }, text)
        }
        val nested = colors("- One\n  1. Two")
        assertEquals(listOf(Color.MAGENTA, Color.CYAN), all.filter { it in nested })
        assertTrue(Color.YELLOW in colors("- [x] Done"))
        assertFalse(Color.YELLOW in colors("1. [x] Done"))
        val deep = (0 until 12).joinToString("\n") { "${"  ".repeat(it)}- Level ${it + 1}" }
        val picture = picture(deep, look = look)
        val lines = picture.areaOf(Color.RED)
        assertEquals(2, lines.height() / (picture.height / 12), "$lines of ${picture.height}")
    }

    private fun picture(
        text: String,
        language: String = "en",
        look: MarkdownStyle.Builder.() -> Unit,
    ): Bitmap {
        val view = brightView(LocaleList.forLanguageTags(language), densityDpi = 160)
        view.layoutDirection = view.resources.configuration.layoutDirection
        view.document = MarkdownDocument(text).apply { finish() }
        view.style = MarkdownStyle(look)
        return view.layoutAt().picture()
    }

    /** Returns the smallest box that holds all pixels of a color. */
    private fun Bitmap.areaOf(color: Int): Rect {
        val box = Rect()
        for (y in 0 until height) {
            for (x in 0 until width) {
                if (getPixel(x, y) == color) box.union(Rect(x, y, x + 1, y + 1))
            }
        }
        return box
    }
}
