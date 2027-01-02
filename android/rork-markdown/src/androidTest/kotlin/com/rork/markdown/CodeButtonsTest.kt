package com.rork.markdown

import android.content.ClipboardManager
import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Rect
import android.graphics.RectF
import android.os.SystemClock
import android.view.InputDevice
import android.view.MotionEvent
import android.view.PointerIcon
import android.view.View
import android.view.WindowInsets
import com.rork.markdown.drawing.CodeRows
import com.rork.markdown.touch.Clock
import kotlin.math.roundToInt
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** The row above code, with the name of its language and the button that copies it. */
internal class CodeButtonsTest {
    @Test
    fun aTapOnTheButtonCopiesTheCodeAndShowsACheckMarkForAWhile() {
        lateinit var view: MarkdownView
        val clock = TestClock()
        onMainThread {
            view = viewOf("Text\n\n> ```js\n> a\n>\n>   b\n> ```\n")
            view.textTaps.codeButtons.clock = clock
        }
        TestScreen(view).use { screen ->
            val row = screen.onScreen { view.row() }
            fun symbol() = screen.pictureOf(view).pixelsIn(view.frame(row.symbol))
            screen.waitForFocus()
            val before = symbol()
            screen.onScreen {
                view.tapOn(row)
                clock.now += LONGEST_FADE
            }
            screen.rest()
            assertEquals("a\n\n  b", screen.onScreen { view.copiedText() })
            assertNotEquals(before, symbol())
            screen.frame { clock.runNext() }
            screen.onScreen { clock.now += LONGEST_FADE }
            screen.rest()
            assertEquals(before, symbol())

            screen.frame { view.document!!.text = "```js\n" }
            screen.onScreen { view.tapOn(view.row()) }
            assertEquals("a\n\n  b", screen.onScreen { view.copiedText() })
        }
    }

    @Test
    fun aCheckMarkMovesWithItsCodeAndGoesWithItsText() = onMainThread {
        val view = viewOf("```js\na")
        val clock = TestClock()
        view.textTaps.codeButtons.clock = clock
        fun symbol(row: CodeRows.Row) = view.picture().pixelsIn(view.frame(row.symbol))
        val before = symbol(view.row())
        view.tapOn(view.row())
        clock.now += LONGEST_FADE
        val copied = symbol(view.row())
        assertNotEquals(before, copied)
        view.document!!.append("b\nc")
        assertEquals(copied, symbol(view.layoutAt().row()))
        assertEquals("ab\nc", view.document!!.core.code(view.row().id))

        view.document!!.text = "```js\nab\nc\n```\n\nText"
        view.layoutAt()
        view.document!!.text = "Text\n\n```js\na\n```"
        assertEquals(before, symbol(view.layoutAt().row()))
    }

    /**
     * A scrolling view moves what the text drew before, and the text draws nothing for that.
     *
     * A bar of the system can cover the bottom of the window, so the button moves to just above it. A
     * longer way would let the text draw again.
     */
    @Test
    fun aButtonBelowTheScreenShowsOnceItIsScrolledThere() {
        lateinit var view: MarkdownView
        onMainThread {
            view = viewOf("```js\na\n```\n\n" + "Text\n\n".repeat(50))
        }
        TestScreen(view).use { screen ->
            screen.frame {
                val window = view.rootView.height
                view.setPadding(60, window, 60, 40)
                screen.scrollView.layoutParams.height = window
            }
            screen.rest()
            val window = view.rootView
            fun symbol(): Rect {
                val (left, top) = IntArray(2).also(view::getLocationInWindow)
                return view.frame(view.row().symbol).apply { offset(left, top) }
            }
            screen.frame {
                @Suppress("DEPRECATION")
                val bar = window.rootWindowInsets.systemWindowInsetBottom
                screen.scrollView.scrollTo(0, symbol().bottom + 20 - (window.height - bar))
            }
            val colors = screen.pictureOf(window).pixelsIn(screen.onScreen(::symbol))
            assertTrue(colors.distinct().size > 1, "The symbol does not show.")
        }
    }

    @Test
    fun aTouchCountsUpToTheEdgeOfTheCardButNeitherOnTheTextAboveNorOnTheCode() = onMainThread {
        val density = brightView().resources.displayMetrics.density
        for (direction in listOf(View.LAYOUT_DIRECTION_LTR, View.LAYOUT_DIRECTION_RTL)) {
            val view = viewOf("Text\n\n```js\nlet a = 1\n```", direction)
            val row = view.row()
            val button = view.frame(row.button)
            val card = view.frame(row.card)
            val isRightToLeft = direction == View.LAYOUT_DIRECTION_RTL
            assertEquals(if (isRightToLeft) card.left else card.right, button.edge(isRightToLeft))
            assertTrue(button.width() >= (48 * density).roundToInt() - 1)
            for (x in listOf(button.left + 1, button.right - 1)) {
                assertTrue(view.copiesAt(x, button.top + 1))
                assertTrue(view.copiesAt(x, button.bottom - 1))
                assertTrue(view.copiesAt(x, button.bottom - (47 * density).toInt()))
                assertFalse(view.copiesAt(x, button.bottom + 1))
                assertFalse(view.copiesAt(x, view.paddingTop + 1))
            }
            val inside = if (isRightToLeft) button.right + 1 else button.left - 2
            assertFalse(view.copiesAt(inside, button.centerY()))
        }
    }

    @Test
    fun aPressedButtonIsMarkedAndSelectsNoText() = onMainThread {
        val view = viewOf("Text\n\n```js\nlet a = 1\n```")
        val button = view.frame(view.row().button)
        val before = view.picture().pixelsIn(button)
        view.touch(MotionEvent.ACTION_DOWN, button.centerX(), button.centerY())
        assertNotEquals(before, view.picture().pixelsIn(button))
        view.touch(MotionEvent.ACTION_MOVE, button.centerX(), button.centerY() + 200)
        assertEquals(before, view.picture().pixelsIn(button))
        view.touch(MotionEvent.ACTION_UP, button.centerX(), button.centerY() + 200)
        repeat(2) { view.tapOn(view.row()) }
        assertFalse(view.hasSelection())
        view.touch(MotionEvent.ACTION_DOWN, button.centerX(), button.centerY(), isMouse = true)
        view.touch(MotionEvent.ACTION_MOVE, 0, button.centerY(), isMouse = true)
        assertFalse(view.hasSelection())
        view.touch(MotionEvent.ACTION_CANCEL, 0, button.centerY(), isMouse = true)
        val hover = event(MotionEvent.ACTION_HOVER_MOVE, button.centerX(), button.centerY())
        val hand = PointerIcon.getSystemIcon(view.context, PointerIcon.TYPE_HAND)
        assertEquals(hand, view.onResolvePointerIcon(hover, 0))
    }

    @Test
    fun aNewTextUnderAFingerOnTheButtonEndsTheTouch() {
        var clicks = 0
        lateinit var view: MarkdownView
        onMainThread { view = viewOf("```js\na\n```").apply { setOnClickListener { clicks++ } } }
        TestScreen(view).use { screen ->
            screen.onScreen {
                val button = view.frame(view.row().button)
                view.touch(MotionEvent.ACTION_DOWN, button.centerX(), button.centerY())
                view.document!!.text = "Another text"
                view.touch(MotionEvent.ACTION_UP, button.centerX(), button.centerY())
            }
            assertEquals(0, screen.onScreen { clicks })
        }
    }

    @Test
    fun theSymbolStaysOnANarrowCard() = onMainThread {
        for (direction in listOf(View.LAYOUT_DIRECTION_LTR, View.LAYOUT_DIRECTION_RTL)) {
            val view = viewOf("```js\na\n```", direction)
            val side = view.row().symbol.width().roundToInt()
            view.layoutAt(view.paddingLeft + view.paddingRight + side + 2)
            val row = view.row()
            assertTrue(row.card.contains(row.symbol), "${row.symbol} on ${row.card}")

            view.layoutAt(view.paddingLeft + view.paddingRight + side / 2)
            val symbol = view.frame(view.row().symbol)
            symbol.left = view.frame(view.row().card).right
            assertEquals(1, view.picture().pixelsIn(symbol).distinct().size)
        }
    }

    @Test
    fun aLanguageShowsByItsNameAndAnUnknownOneByItsWord() = onMainThread {
        fun nameOf(word: String): List<Int> {
            val view = viewOf("```$word\na\n```")
            val row = view.row()
            val name = view.frame(row.card).apply { bottom = view.frame(row.button).bottom - 4 }
            return view.picture().pixelsIn(name)
        }
        assertEquals(nameOf("JavaScript"), nameOf("js title=app.js"))
        assertNotEquals(nameOf("js"), nameOf("jsx"))
        assertNotEquals(nameOf("acme"), nameOf(""))
        assertEquals(nameOf("acme".repeat(100)), nameOf("acme".repeat(101)))
    }

    @Test
    fun aStyleSetsTheRowOrLeavesItOut() = onMainThread {
        val text = "```js\na\n```"
        val standard = viewOf(text)
        val hidden = viewOf(text)
        hidden.style = MarkdownStyle { codeBlock.isHeaderVisible = false }
        hidden.layoutAt()
        assertNull(hidden.document!!.core.codeRows(0, hidden.height))
        assertEquals(standard.row().button.height().roundToInt(), standard.height - hidden.height)

        val styled = viewOf(text)
        styled.style = MarkdownStyle {
            codeBlock.headerSize = 26f
            codeBlock.headerColor = Color.RED
            codeBlock.headerBorderColor = Color.BLUE
            codeBlock.headerBorderWidth = 3f
        }
        styled.layoutAt()
        assertTrue(styled.height > standard.height)
        val picture = styled.picture()
        assertTrue(Color.RED in picture.pixelsIn(styled.frame(styled.row().symbol)))
        assertEquals(1, picture.linesIn(Color.BLUE))

        styled.style = MarkdownStyle { codeBlock.headerBorderWidth = 100f }
        val card = styled.layoutAt().frame(styled.row().card)
        val above = Rect(card.left, 0, card.right, card.top)
        assertEquals(1, styled.picture().pixelsIn(above).distinct().size)
    }

    private fun viewOf(
        text: String,
        direction: Int = View.LAYOUT_DIRECTION_LTR,
    ): MarkdownView {
        val view = brightView()
        view.layoutDirection = direction
        view.setPadding(60, 40, 60, 40)
        view.document = MarkdownDocument(text)
        return view.layoutAt()
    }

    private fun MarkdownView.row(): CodeRows.Row =
        assertNotNull(document!!.core.codeRows(0, height), "The text has no code.").rows.single()

    /** Returns where a part of the text lies in the view. */
    private fun MarkdownView.frame(part: RectF): Rect =
        Rect().also(part::roundOut).apply { offset(paddingLeft, textTop) }

    private fun Rect.edge(isLeft: Boolean): Int = if (isLeft) left else right

    /** Returns whether a tap at a point of the view replaces what the clipboard has. */
    private fun MarkdownView.copiesAt(x: Int, y: Int): Boolean {
        val reacts = event(MotionEvent.ACTION_HOVER_MOVE, x, y).let { onResolvePointerIcon(it, 0) }
        return reacts == PointerIcon.getSystemIcon(context, PointerIcon.TYPE_HAND)
    }

    private fun MarkdownView.tapOn(row: CodeRows.Row) {
        val button = frame(row.button)
        touch(MotionEvent.ACTION_DOWN, button.centerX(), button.centerY())
        touch(MotionEvent.ACTION_UP, button.centerX(), button.centerY())
    }

    /** Returns what the clipboard has, which Android tells only to a window with the focus. */
    private fun MarkdownView.copiedText(): CharSequence? {
        val clipboard = context.getSystemService(ClipboardManager::class.java)
        return clipboard.primaryClip?.getItemAt(0)?.text
    }

    private fun Bitmap.pixelsIn(frame: Rect): List<Int> {
        val pixels = IntArray(frame.width() * frame.height())
        getPixels(pixels, 0, frame.width(), frame.left, frame.top, frame.width(), frame.height())
        return pixels.toList()
    }

    private fun MarkdownView.touch(action: Int, x: Int, y: Int, isMouse: Boolean = false) {
        val event = event(action, x, y, isMouse)
        dispatchTouchEvent(event)
        event.recycle()
    }

    private fun event(action: Int, x: Int, y: Int, isMouse: Boolean = false): MotionEvent {
        val time = SystemClock.uptimeMillis()
        val pointer = MotionEvent.PointerProperties().apply { id = 0 }
        val point =
            MotionEvent.PointerCoords().apply {
                this.x = x.toFloat()
                this.y = y.toFloat()
            }
        val button = if (isMouse) MotionEvent.BUTTON_PRIMARY else 0
        val source = if (isMouse) InputDevice.SOURCE_MOUSE else InputDevice.SOURCE_TOUCHSCREEN
        return MotionEvent.obtain(
            time, time, action, 1, arrayOf(pointer), arrayOf(point), 0, button, 1f, 1f, 0, 0,
            source, 0,
        )
    }
}

/** A clock that stands still until a test moves it, on the main thread. */
private class TestClock : Clock {
    override var now = 0L

    /** The work that waits, each with its time. */
    private val waiting = mutableListOf<Pair<Long, () -> Unit>>()

    override fun runAfter(milliseconds: Long, work: () -> Unit) {
        waiting += now + milliseconds to work
    }

    /** Moves to the time of the work that comes next, and runs it. */
    fun runNext() {
        val next = waiting.minBy { it.first }
        waiting -= next
        now = next.first
        next.second()
    }
}

/** A time in milliseconds after which one symbol is certain to have become the other. */
private const val LONGEST_FADE = 1_000L
