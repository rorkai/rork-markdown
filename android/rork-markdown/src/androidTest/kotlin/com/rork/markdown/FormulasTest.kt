package com.rork.markdown

import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Rect
import android.graphics.RectF
import android.os.Build
import android.os.SystemClock
import android.view.MotionEvent
import com.rork.markdown.drawing.DocumentPlaces.Card
import com.rork.markdown.drawing.Drawing.Layer
import com.rork.markdown.text.MathFont
import java.nio.ByteBuffer
import kotlin.math.abs
import kotlin.math.max
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotEquals
import kotlin.test.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before

/** Draws formulas and scrolls the ones that are wider than the text around them. */
internal class FormulasTest {
    private var time = SystemClock.uptimeMillis()

    @Before
    fun skipVersionsWithoutText() {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.S)
    }

    @Test
    fun aFormulaIsAsLargeAsTheTextAroundIt() = onMainThread {
        val (letter, formula) =
            listOf("x", "\$\\mathrm{x}\$").map { pictureOf(it, densityDpi = 1280).ink() }
        assertTrue(abs(letter.height() - formula.height()) <= 2)
        assertNotEquals(letter.width(), formula.width())
    }

    /** The bar is a rectangle, and the sign is a glyph that Android moves to a whole pixel. */
    @Test
    fun theBarOfARootMeetsItsSign() = onMainThread {
        for (mark in listOf("", "# ", "## ", "### ")) {
            for (root in listOf("\\sqrt{aa}", "\\sqrt{x_1^2}", "x^{\\sqrt{aa}}")) {
                val view = brightView()
                view.document = MarkdownDocument("$mark\$$root\$").apply { finish() }
                val picture = view.layoutAt().picture()
                val core = view.document!!.core
                val bar = barIn(core.drawing(core.places(0, view.height).fragments.single())[Layer.CONTENT])
                val heights = max(bar.top.toInt() - 3, 0)..bar.bottom.toInt() + 3
                val (signHeight, barHeight) =
                    listOf(-1, 4).map { picture.middleOfInk(bar.left.toInt() + it, heights) }
                assertTrue(abs(signHeight - barHeight) < 0.1, "$mark$root")
            }
        }
    }

    /** The view opens the font on another thread then, before its layout asks for it. */
    @Test
    fun aTextExpectsTheMathFontFromItsFirstFormulaOn() = onMainThread {
        for (formula in listOf("\$x\$", "\$x", "\\[x\\]", "| \$x\$ |\n|---|\n")) {
            MathFont.isExpected = false
            val document = MarkdownDocument("Tea costs \\$5.\n\n- `\$x\$`\n\n")
            assertFalse(MathFont.isExpected)
            document.append(formula)
            assertTrue(MathFont.isExpected, formula)
        }
    }

    /**
     * The delimiters also apply to a text that takes the place of another one, whatever the app does
     * with its set by then.
     */
    @Test
    fun aDocumentReadsOnlyItsOwnDelimitersAsMath() = onMainThread {
        val formulas =
            mapOf(
                MarkdownMathDelimiter.DOLLAR to "\$x\$",
                MarkdownMathDelimiter.DOUBLE_DOLLAR to "\$\$\nx\n\$\$",
                MarkdownMathDelimiter.PARENTHESES to "\\(x\\)",
                MarkdownMathDelimiter.BRACKETS to "\\[\nx\n\\]",
                MarkdownMathDelimiter.FENCE to "```math\nx\n```",
            )
        assertEquals(MarkdownMathDelimiter.ALL, formulas.keys)
        for (delimiters in formulas.keys.map(::setOf) + setOf(emptySet())) {
            for ((delimiter, formula) in formulas) {
                MathFont.isExpected = false
                val passed = delimiters.toMutableSet()
                val document = MarkdownDocument(formula, passed)
                passed += MarkdownMathDelimiter.ALL
                assertEquals(delimiter in delimiters, MathFont.isExpected, "$delimiter in $delimiters")
                document.text = "Text"
                MathFont.isExpected = false
                document.text = "New text\n\n$formula"
                assertEquals(delimiter in delimiters, MathFont.isExpected, "$delimiter in $delimiters")
            }
        }
    }

    /** Between the bar and the denominator, the underline would look like a second bar. */
    @Test
    fun theUnderlineOfAFractionLiesBelowItAndClearOfTheNextItem() = onMainThread {
        for ((tex, isLower) in listOf("\\frac{a}{b}" to true, "x_1" to false)) {
            val formula = "\$$tex\$"
            val (plain, linked) = listOf(formula, "[$formula](/a)").map { pictureOf(it).ink() }
            assertEquals(isLower, linked.bottom > plain.bottom, tex)
            val (plainItems, linkedItems) =
                listOf(formula, "[$formula](/a)").map { pictureOf("- $it\n- $formula").height }
            assertEquals(isLower, linkedItems > plainItems, tex)
        }
    }

    @Test
    fun aWideFormulaScrollsAndTheTextAroundItStays() {
        for (text in listOf("Above\n\n$$\n$SUM\n$$\n\nBelow", "Above \$\\sqrt{$SUM}\$ below")) {
            val view = viewOf(text)
            TestScreen(view).use { screen ->
                val card = screen.onScreen { view.card() }
                val before = screen.onScreen(view::picture)
                val y = card.frame.centerY()
                screen.frame {
                    screen.send(MotionEvent.ACTION_DOWN, 500f, y)
                    for (x in 480 downTo 300 step 20) {
                        screen.send(MotionEvent.ACTION_MOVE, x.toFloat(), y)
                    }
                    screen.send(MotionEvent.ACTION_CANCEL, 300f, y)
                }
                screen.rest()
                val offset = screen.onScreen { view.offset(view.card()) }
                assertTrue(offset > 0)
                val after = screen.onScreen(view::picture)
                val frame = Rect().also(card.frame::roundOut).apply { left = max(left, 0) }
                val inner = Rect(frame.left, frame.top, frame.right - offset, frame.bottom)
                assertFalse(after.part(inner).sameAs(before.part(inner)))
                assertTrue(after.part(inner).sameAs(before.part(Rect(inner).apply { offset(offset, 0) })))
                val above = Rect(0, 0, view.width, frame.top)
                assertTrue(after.part(above).sameAs(before.part(above)))
                val below = Rect(0, frame.bottom, view.width, view.height)
                assertTrue(after.part(below).sameAs(before.part(below)))
            }
        }
    }

    @Test
    fun aWideFormulaKeepsItsPlaceWhileItsParagraphGrows() {
        val workers = TestWorkers()
        val view = viewOf("A root \$\\sqrt{$SUM}\$")
        onMainThread { view.document!!.withWorkers(workers) }
        TestScreen(view).use { screen ->
            val height = view.height
            screen.onScreen { view.document!!.cardOffsets[view.card()] = 40 }
            screen.frame { view.document!!.append(" and a \$x\$ in the text after it. ".repeat(4)) }
            while (screen.onScreen(workers::runJob)) screen.idleFrame()
            screen.rest()
            assertTrue(view.height > height)
            assertEquals(40, screen.onScreen { view.offset(view.card()) })
        }
    }

    @Test
    fun aLongParagraphDrawsOnlyTheFormulasInSomeHeights() = onMainThread {
        val view = brightView()
        view.document = MarkdownDocument("\$\\sqrt{$SUM}\$ ".repeat(40)).apply { finish() }
        val core = view.layoutAt().document!!.core
        assertEquals(40, core.places(0, view.height).cards.size)
        assertTrue(core.places(0, view.height / 10).cards.size in 4..5)
    }

    private fun viewOf(text: String): MarkdownView {
        lateinit var view: MarkdownView
        onMainThread { view = brightView().apply { document = MarkdownDocument(text) } }
        return view
    }

    private fun pictureOf(
        text: String,
        densityDpi: Int = Configuration.DENSITY_DPI_UNDEFINED,
    ): Bitmap {
        val view = brightView(densityDpi = densityDpi)
        view.document = MarkdownDocument(text).apply { finish() }
        return view.layoutAt().picture()
    }

    /** Returns the first rectangle after the glyphs of a drawing. */
    private fun barIn(drawing: ByteBuffer): RectF {
        while (drawing.getInt() == 0) {
            repeat(2) { drawing.getInt() }
            repeat(3 * drawing.getInt()) { drawing.getInt() }
        }
        repeat(3) { drawing.getInt() }
        val (left, top, right, bottom) = List(4) { drawing.getFloat() }
        return RectF(left, top, right, bottom)
    }

    /** Returns the height around which the ink of a column lies. */
    private fun Bitmap.middleOfInk(x: Int, heights: IntRange): Float {
        val ink = heights.associateWith { y -> 255 - Color.red(getPixel(x, y)) }
        return ink.entries.sumOf { (y, amount) -> y * amount }.toFloat() / ink.values.sum()
    }

    private fun MarkdownView.card(): Card = document!!.core.places(0, height).cards.single()

    private fun Bitmap.part(box: Rect): Bitmap =
        Bitmap.createBitmap(this, box.left, box.top, box.width(), box.height())

    private fun TestScreen<*>.send(action: Int, x: Float, y: Float) {
        time += 10
        val event = MotionEvent.obtain(time, time, action, x, y, 0)
        scrollView.dispatchTouchEvent(event)
        event.recycle()
    }

    private companion object {
        val SUM = (1..30).joinToString(" + ") { "x_{$it}" }
    }
}
