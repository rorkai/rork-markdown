package com.rork.markdown

import android.graphics.Bitmap
import android.graphics.RectF
import android.os.Build
import android.os.SystemClock
import android.view.MotionEvent
import com.rork.markdown.drawing.DocumentPlaces.Card
import com.rork.markdown.selection.CopyFormat
import com.rork.markdown.selection.SelectionUnit
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before

/** Scrolls lines of code that are wider than the text around them. */
internal class CodeCardsTest {
    @Before
    fun skipVersionsWithoutText() {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.S)
    }

    @Test
    fun aLongLineScrollsWhileTheRowAboveItStays() {
        val view = viewOf("```js\n$LONG_LINE\n\nshort\n```\n\n" + "Text\n\n".repeat(60))
        TestScreen(view).use { screen ->
            val card = screen.onScreen { view.card() }
            val before = screen.pictureOf(screen.scrollView)
            screen.drag(from = 500f to card.frame.top + 60, to = 300f to card.frame.top + 80)
            screen.rest()
            assertTrue(screen.onScreen { view.offset(card) } > 0)
            screen.frame { view.scroll(card, 100) }
            val scrolled = screen.pictureOf(screen.scrollView)
            val row = 0 until card.frame.top.toInt()
            assertTrue(scrolled.rows(row).sameAs(before.rows(row)))
            val code = row.last + 1 until card.frame.bottom.toInt()
            assertFalse(scrolled.rows(code).sameAs(before.rows(code)))

            screen.drag(from = 300f to card.frame.top + 80, to = 280f to card.frame.top - 200)
            screen.rest()
            assertTrue(screen.onScreen { screen.scrollView.scrollY } > 0)
            assertEquals(100, screen.onScreen { view.offset(card) })
        }
    }

    /** The last word ends as far from the edge as the first one starts. */
    @Test
    fun aFingerAtTheEndOfAScrolledLineFindsItsLastWord() {
        val view = viewOf("```\n$LONG_LINE\n```")
        onMainThread {
            val core = view.layoutAt().document!!.core
            val (frame, offsets) = view.card().frame to view.card().offsets
            fun wordAt(x: Float): String {
                assertTrue(core.select(x, frame.centerY(), SelectionUnit.WORD, view.scrolledCards()))
                return core.selectedText(CopyFormat.PLAIN_TEXT)
            }
            val space = 30 * view.resources.displayMetrics.density
            assertEquals("word10", wordAt(frame.left + space))
            view.scroll(view.card(), offsets.last)
            assertEquals("word49", wordAt(frame.right - space))
            core.dragSelection(0f, frame.centerY(), view.scrolledCards())
            val selected = core.selectedText(CopyFormat.PLAIN_TEXT)
            assertTrue(selected.endsWith("word48 word49"), selected)
        }
    }

    @Test
    fun aBorderWiderThanTheSpaceAroundCodeHidesNoneOfIt() {
        val view = viewOf("```\n$LONG_LINE\n```")
        onMainThread {
            view.style = MarkdownStyle {
                codeBlock.isHeaderVisible = false
                codeBlock.horizontalPadding = 0f
                codeBlock.verticalPadding = 0f
                codeBlock.borderWidth = 4f
            }
            val frame = view.layoutAt().card().frame
            val (width, height) = view.width - view.paddingLeft - view.paddingRight to
                view.document!!.core.height
            assertEquals(RectF(0f, 0f, width.toFloat(), height.toFloat()), frame)
        }
    }

    /** The widest line is far below the screen, where another thread lays it out again. */
    @Test
    fun scrolledCodeKeepsItsPlaceWhileALongerLineHasNoLayout() {
        val view = viewOf("```\n${"short\n".repeat(2_000)}$LONG_LINE\n```")
        TestScreen(view).use { screen ->
            screen.rest()
            val last = screen.onScreen { view.card().offsets.last }
            screen.frame { view.scroll(view.card(), last) }
            val places = mutableListOf<Pair<Boolean, Int>>()
            screen.afterDrawing = {
                val card = view.card()
                places += card.lacksLines to view.offset(card)
            }
            screen.frame { screen.setWidth(VIEW_WIDTH - 100) }
            screen.rest()
            assertEquals(true, places.firstOrNull()?.first)
            assertEquals(setOf(last), places.map { it.second }.toSet())
            assertFalse(screen.onScreen { view.card() }.lacksLines)
            assertEquals(last, screen.onScreen { view.offset(view.card()) })
        }
    }

    /** Only the lines on the screen are back, so neither the first line nor the widest one is. */
    @Test
    fun aBlockWithoutItsFirstAndItsWidestLinesKeepsItsCardAndItsPlace() {
        val short = "short\n".repeat(400)
        val view = viewOf("```\n$short$LONG_LINE\n$short$short```")
        val workers = TestWorkers()
        onMainThread { view.document!!.withWorkers(workers) }
        TestScreen(view).use { screen ->
            screen.frames { workers.runJob() }
            screen.frame { screen.scrollView.scrollTo(0, view.height * 3 / 4) }
            screen.frame { view.scroll(view.card(), 20) }
            screen.rest()
            val shown = screen.pictureOf(screen.scrollView)
            screen.frame {
                view.document!!.core.discardLines()
                view.requestLayout()
                view.invalidate()
            }
            assertTrue(screen.onScreen { view.card() }.lacksLines)
            assertTrue(screen.pictureOf(screen.scrollView).sameAs(shown))
            screen.frame { view.scroll(view.card(), 300) }
            screen.drag(from = 300f to 300f, to = 340f to 300f)
            assertTrue(screen.onScreen { view.offset(view.card()) } > 200)
        }
    }

    /** The code can only scroll less far in the wider view. */
    @Test
    fun aPlaceFromANarrowerViewDoesNotComeBackWithoutTheLines() {
        val view = viewOf("```\n${"short\n".repeat(400)}$LONG_LINE\n```")
        val workers = TestWorkers()
        onMainThread { view.document!!.withWorkers(workers) }
        TestScreen(view).use { screen ->
            screen.frame { screen.setWidth(VIEW_WIDTH - 200) }
            screen.frames { workers.runJob() }
            screen.frame { view.scroll(view.card(), view.card().offsets.last) }
            screen.frame { screen.setWidth(VIEW_WIDTH) }
            screen.frames { workers.runJob() }
            val last = screen.onScreen { view.card() }.offsets.last
            assertEquals(last, screen.onScreen { view.offset(view.card()) })
            screen.frame {
                view.document!!.core.discardLines()
                view.requestLayout()
                view.invalidate()
            }
            assertTrue(screen.onScreen { view.card() }.lacksLines)
            assertEquals(last, screen.onScreen { view.offset(view.card()) })
        }
    }

    private fun viewOf(text: String): MarkdownView {
        lateinit var view: MarkdownView
        onMainThread { view = brightView().apply { document = MarkdownDocument(text) } }
        return view
    }

    private fun MarkdownView.card(): Card = document!!.core.places(0, height).cards.single()

    private fun Bitmap.rows(rows: IntRange): Bitmap =
        Bitmap.createBitmap(this, 0, rows.first, width, rows.count())

    /** Moves a finger from one place of the window to another before the next frame. */
    private fun TestScreen<*>.drag(from: Pair<Float, Float>, to: Pair<Float, Float>) = frame {
        val start = SystemClock.uptimeMillis()
        fun send(action: Int, step: Int) {
            val part = step / 10f
            val x = from.first + (to.first - from.first) * part
            val y = from.second + (to.second - from.second) * part
            val event = MotionEvent.obtain(start, start + step * 10, action, x, y, 0)
            scrollView.dispatchTouchEvent(event)
            event.recycle()
        }
        send(MotionEvent.ACTION_DOWN, 0)
        for (step in 1..10) send(MotionEvent.ACTION_MOVE, step)
        send(MotionEvent.ACTION_UP, 10)
    }

    private companion object {
        val LONG_LINE = (10..49).joinToString(" ") { "word$it" }
    }
}
