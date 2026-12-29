package com.rork.markdown

import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.graphics.Color
import android.graphics.Rect
import android.os.Build
import android.os.SystemClock
import android.view.ActionMode
import android.view.InputDevice
import android.view.KeyEvent
import android.view.Menu
import android.view.MenuItem
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewGroup
import com.rork.markdown.selection.SelectionUnit
import com.rork.markdown.selection.copyText
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before

/** Selections with a finger, whose text has blue letters and a yellow highlight. */
internal class TextSelectionTest {
    @Before
    fun skipVersionsWithoutText() {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.S)
    }

    @Test
    fun aLongPressSelectsAWordAndTheFingerGoesOnByWords() {
        val view = viewInWindow("One two three\n\nfour five")
        TestScreen(view).use { screen ->
            val (first, last) = screen.onScreen { view.line(0) to view.line(1) }
            screen.onScreen {
                view.touch(MotionEvent.ACTION_DOWN, first.left + 4, first.centerY())
                view.touch(MotionEvent.ACTION_MOVE, first.left + 5, first.centerY())
            }
            screen.waitFor(view::hasSelection)
            assertEquals("One", screen.onScreen(view::selectedText))
            screen.onScreen {
                view.touch(MotionEvent.ACTION_MOVE, first.left + 90, first.centerY())
                view.touch(MotionEvent.ACTION_MOVE, last.left + 4, last.centerY())
            }
            assertEquals("One two three\n\nfour", screen.onScreen(view::selectedText))
            screen.onScreen { view.touch(MotionEvent.ACTION_UP, last.left + 4, last.centerY()) }
            screen.frame { }
            assertTrue(screen.onScreen { view.hasTransientState() })
            assertTrue(Color.YELLOW in screen.onScreen { view.picture().colors() })

            screen.onScreen { view.tap(first.left + 4, first.centerY()) }
            assertFalse(screen.onScreen(view::hasSelection))
            screen.frame { }
            assertFalse(screen.onScreen { view.hasTransientState() })
        }
    }

    @Test
    fun aWordInALinkSelectsTheWholeLink() = onMainThread {
        val view = viewOf("One [two *three* four](/a) five")
        val line = view.line(0)
        val core = view.document!!.core
        val cards = ByteArray(0)
        val selected = listOf(line.left + 2, line.right - 2, line.centerX()).map { x ->
            core.select(x.toFloat(), line.centerY().toFloat(), SelectionUnit.WORD, cards)
            view.selectedText
        }
        assertEquals(listOf("One", "five", "two three four"), selected)
    }

    /**
     * The finger rests a little above the lower edge of the screen, and then below the upper one.
     *
     * The list has padding, as for the bars of the system. It takes the focus for a moment each time
     * it lays out its rows.
     */
    @Test
    fun aFingerThatRestsAtAnEdgeGoesOnWithTheText() {
        val text = (1..60).joinToString("\n\n") { "Paragraph $it" }
        val containers =
            listOf<(Context, View) -> ViewGroup>(
                { context, view -> context.scrollViewOf(view) },
                { context, view -> context.listViewOf(view).apply { setPadding(0, 40, 0, 40) } },
            )
        for (container in containers) {
            val view = viewInWindow(text)
            TestScreen { container(it, view) }.use { screen ->
                val line = screen.onScreen { view.line(2) }
                val x = line.left + 4
                screen.onScreen {
                    view.tap(x, line.centerY())
                    view.touch(MotionEvent.ACTION_DOWN, x, line.centerY())
                    view.touch(MotionEvent.ACTION_MOVE, x, line.centerY() + 100)
                    view.touch(MotionEvent.ACTION_MOVE, x, view.visiblePart()!!.bottom - 4)
                }
                screen.waitFor { !screen.scrollView.canScrollVertically(1) }
                screen.frame(view::requestLayout)
                val selected = screen.onScreen { view.selectedText!! }
                assertTrue(selected.startsWith("Paragraph 3\n\nParagraph 4\n\n"))
                assertTrue(selected.length > text.length * 9 / 10)

                screen.onScreen {
                    view.touch(MotionEvent.ACTION_MOVE, x, view.visiblePart()!!.top + 4)
                }
                screen.waitFor { !screen.scrollView.canScrollVertically(-1) }
                val first = screen.onScreen { view.selectedText?.take(26) }
                assertEquals("Paragraph 1\n\nParagraph 2\n\n", first)
                screen.onScreen { view.touch(MotionEvent.ACTION_UP, x, 4) }
            }
        }
    }

    /** The end of a word is past its middle, and the finger then moves back by three letters. */
    @Test
    fun aHandleJumpsToTheEndOfAWordAndGoesBackByLetters() = onMainThread {
        val view = viewOf("aaaa bbbbbbbb cc")
        val line = view.line(0)
        val letter = line.width() / "aaaa bbbbbbbb cc".length
        val core = view.document!!.core
        val y = line.centerY().toFloat()
        val cards = ByteArray(0)
        assertTrue(core.select(line.left + 2f, y, SelectionUnit.WORD, cards))
        core.grabHandle(isEnd = true)
        fun drag(letters: Float): String? {
            core.dragSelection(line.left + letters * letter, y, cards)
            return view.selectedText
        }
        assertEquals("aaaa ", drag(6f)?.take(5))
        assertEquals("aaaa bbbbbbbb", drag(10f))
        assertEquals("aaaa bbbbbbbb", drag(10f))
        assertEquals("aaaa bbbbb", drag(7f))
        assertEquals(1, drag(-20f)?.length)
        core.grabHandle(isEnd = false)
        assertEquals(1, drag(40f)?.length)
    }

    /** At the place where it was pressed, the mouse selects nothing for the length of a frame. */
    @Test
    fun aMouseGoesOnPastThePlaceWhereItWasPressed() {
        val view = viewInWindow("aaaaaaaa")
        TestScreen(view).use { screen ->
            val line = screen.onScreen { view.line(0) }
            val (down, move) = MotionEvent.ACTION_DOWN to MotionEvent.ACTION_MOVE
            val middle = line.centerX()
            val steps = listOf(down to middle, move to line.right, move to middle, move to line.left)
            val selected = steps.map { (action, x) ->
                screen.frame { view.touch(action, x, line.centerY(), InputDevice.SOURCE_MOUSE) }
                screen.onScreen(view::selectedText)
            }
            assertEquals(listOf(null, "aaaa", null, "aaaa"), selected)
        }
    }

    /** What the test posts runs after the long press, because it waits as long and came later. */
    @Test
    fun aPressEndsWhenTheViewGetsAnotherDocumentOrIsDisabled() {
        val changes =
            listOf<(MarkdownView) -> Unit>(
                { it.document = MarkdownDocument("Two") },
                { it.isEnabled = false },
            )
        for (change in changes) {
            val view = viewInWindow("One")
            TestScreen(view).use { screen ->
                val line = screen.onScreen { view.line(0) }
                var isOver = false
                screen.onScreen {
                    view.touch(MotionEvent.ACTION_DOWN, line.centerX(), line.centerY())
                    val time = ViewConfiguration.getLongPressTimeout().toLong()
                    view.postDelayed({ isOver = true }, time)
                    change(view)
                }
                screen.waitFor { isOver }
                assertNull(screen.onScreen(view::selectedText))
            }
        }
    }

    /** The end of the text is laid out only when the test says so. */
    @Test
    fun aHandleWaitsForTheLayoutOfItsText() {
        val view = viewInWindow("")
        val workers = TestWorkers()
        TestScreen(view).use { screen ->
            screen.frame {
                view.document = MarkdownDocument("Text\n\n".repeat(200)).withWorkers(workers)
            }
            fun handles() = screen.onScreen {
                val core = view.document!!.core
                core.select(0f, 0f, SelectionUnit.DOCUMENT, ByteArray(0))
                val areas = core.selectionAreas(0, core.height, ByteArray(0))!!
                areas.start.isShown to areas.end.isShown
            }
            assertEquals(true to false, handles())
            screen.onScreen { while (workers.runJob()) Unit }
            assertEquals(true to true, handles())
        }
    }

    @Test
    fun aSelectionStaysWhileTextArrivesAndEndsWithAnotherText() {
        val view = viewInWindow("One two")
        TestScreen(view).use { screen ->
            val line = screen.onScreen { view.line(0) }
            screen.onScreen {
                view.tap(line.right - 4, line.centerY())
                view.tap(line.right - 4, line.centerY())
            }
            assertEquals("two", screen.onScreen(view::selectedText))
            screen.frame { view.document!!.append("three\n\nFour") }
            screen.rest()
            assertEquals("two", screen.onScreen(view::selectedText))
            screen.frame { view.document!!.text = "Another text" }
            screen.rest()
            assertNull(screen.onScreen(view::selectedText))
            assertFalse(screen.onScreen { view.hasTransientState() })
        }
    }

    @Test
    fun aSelectionEndsWithTheBackKeyAndInTheViewThatWasSelectedBefore() {
        val views = listOf("One", "Two").map(::viewInWindow)
        TestScreen(*views.toTypedArray()).use { screen ->
            for (view in views) {
                val line = screen.onScreen { view.line(0) }
                screen.onScreen { repeat(2) { view.tap(line.centerX(), line.centerY()) } }
                screen.rest()
            }
            assertEquals(listOf(null, "Two"), screen.onScreen { views.map { it.selectedText } })
            screen.onScreen {
                for (action in listOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP)) {
                    val event = KeyEvent(action, KeyEvent.KEYCODE_BACK)
                    assertTrue(views[1].dispatchKeyEventPreIme(event))
                }
            }
            assertFalse(screen.onScreen(views[1]::hasSelection))
        }
    }

    @Test
    fun theToolbarCopiesWithTheFormattingAndTakesCommandsOfTheApp() {
        val view = viewInWindow("One **two**")
        val callback = Commands()
        view.onMain { setCustomSelectionActionModeCallback(callback) }
        TestScreen(view).use { screen ->
            val line = screen.onScreen { view.line(0) }
            screen.onScreen { repeat(2) { view.tap(line.right - 4, line.centerY()) } }
            screen.waitFor { callback.mode != null }
            assertEquals("**two**", screen.onScreen(view::selectedMarkdown))
            screen.onScreen { callback.click(android.R.id.selectAll) }
            assertEquals("One **two**", screen.onScreen(view::selectedMarkdown))
            assertTrue(screen.onScreen { callback.click(QUOTE) })
            assertEquals(1, callback.quotes)
            screen.onScreen { callback.click(android.R.id.copy) }
            screen.onScreen {
                val clipboard = view.context.getSystemService(ClipboardManager::class.java)
                val copy = assertNotNull(clipboard.primaryClip)
                assertTrue(copy.description.hasMimeType(ClipDescription.MIMETYPE_TEXT_HTML))
                assertEquals("One two", copy.getItemAt(0).text)
                assertEquals("One <strong>two</strong>", copy.getItemAt(0).htmlText)
                assertFalse(view.hasSelection())
            }
            screen.frame { }
            assertEquals(1, callback.closings)
        }
    }

    @Test
    fun theToolbarOffersToSelectTheTextThatArrives() {
        val view = viewInWindow("One two")
        val callback = Commands()
        view.onMain { setCustomSelectionActionModeCallback(callback) }
        TestScreen(view).use { screen ->
            val line = screen.onScreen { view.line(0) }
            screen.onScreen { repeat(2) { view.tap(line.right - 4, line.centerY()) } }
            screen.waitFor { callback.mode != null }
            val changes =
                listOf(
                    { callback.click(android.R.id.selectAll) },
                    { view.document!!.append(" three") },
                )
            val offers = changes.map { change ->
                screen.frame { change() }
                screen.rest()
                screen.onScreen { callback.mode!!.menu.findItem(android.R.id.selectAll).isVisible }
            }
            assertEquals(listOf(false, true), offers)
        }
    }

    /** Android refuses to pass on that much text, with and without its formatting. */
    @Test
    fun aTextThatIsTooLongLeavesTheClipboardAlone() {
        val view = viewInWindow("One")
        TestScreen(view).use { screen ->
            screen.onScreen {
                val context = view.context
                assertTrue(context.copyText("One", "<b>One</b>"))
                assertFalse(context.copyText("a".repeat(2_000_000), null))
                assertTrue(context.copyText("Two", "a".repeat(2_000_000)))
                val clipboard = context.getSystemService(ClipboardManager::class.java)
                assertEquals("Two", clipboard.primaryClip?.getItemAt(0)?.text)
            }
        }
    }

    @Test
    fun aViewWhoseTextCannotBeSelectedLeavesATouchToTheViewsAroundIt() = onMainThread {
        val view = viewOf("One two")
        val line = view.line(0)
        assertTrue(view.touch(MotionEvent.ACTION_DOWN, line.centerX(), line.centerY()))
        view.touch(MotionEvent.ACTION_CANCEL, line.centerX(), line.centerY())
        view.isTextSelectable = false
        assertFalse(view.touch(MotionEvent.ACTION_DOWN, line.centerX(), line.centerY()))
    }

    /** Commands that an app adds to the toolbar. */
    private class Commands : ActionMode.Callback {
        var mode: ActionMode? = null
        var quotes = 0
        var closings = 0

        fun click(item: Int): Boolean = mode!!.menu.performIdentifierAction(item, 0)

        override fun onCreateActionMode(mode: ActionMode, menu: Menu): Boolean {
            this.mode = mode
            menu.add(Menu.NONE, QUOTE, Menu.NONE, "Quote")
            return true
        }

        override fun onPrepareActionMode(mode: ActionMode, menu: Menu): Boolean = false

        override fun onActionItemClicked(mode: ActionMode, item: MenuItem): Boolean {
            if (item.itemId != QUOTE) return false
            quotes++
            return true
        }

        override fun onDestroyActionMode(mode: ActionMode) {
            closings++
        }
    }

    private fun viewInWindow(text: String): MarkdownView {
        lateinit var view: MarkdownView
        onMainThread { view = viewOf(text) }
        return view
    }

    private fun viewOf(text: String): MarkdownView {
        val view = brightView()
        view.setPadding(60, 40, 60, 40)
        view.document = MarkdownDocument(text)
        return view.layoutAt()
    }

    private fun MarkdownView.onMain(change: MarkdownView.() -> Unit) = onMainThread { change() }

    /** Returns the ink of a paragraph of one line. */
    private fun MarkdownView.line(index: Int): Rect {
        val picture = picture()
        val hasInk = { x: Int, y: Int -> picture.getPixel(x, y) == Color.BLUE }
        val rows = (0 until height).map { y -> (0 until width).any { x -> hasInk(x, y) } }
        val starts = rows.indices.filter { rows[it] && !rows.getOrElse(it - 1) { false } }
        val gaps =
            starts.filter { start ->
                (start - LINE_GAP until start).none { rows.getOrElse(it) { false } }
            }
        val top = gaps[index]
        val bottom = (gaps.getOrNull(index + 1) ?: height) - 1
        val ink = Rect()
        for (y in top until bottom) {
            for (x in 0 until width) {
                if (hasInk(x, y)) ink.union(Rect(x, y, x + 1, y + 1))
            }
        }
        return ink
    }

    private fun MarkdownView.tap(x: Int, y: Int) {
        touch(MotionEvent.ACTION_DOWN, x, y)
        touch(MotionEvent.ACTION_UP, x, y)
    }

    /** Sends a touch at a point of the view, whose place on the screen the event has too. */
    private fun MarkdownView.touch(
        action: Int,
        x: Int,
        y: Int,
        source: Int = InputDevice.SOURCE_TOUCHSCREEN,
    ): Boolean {
        val time = SystemClock.uptimeMillis()
        val (left, top) = IntArray(2).also(::getLocationOnScreen)
        val pointer = arrayOf(MotionEvent.PointerProperties())
        val place = MotionEvent.PointerCoords()
        place.x = (x + left).toFloat()
        place.y = (y + top).toFloat()
        val button = if (source == InputDevice.SOURCE_MOUSE) MotionEvent.BUTTON_PRIMARY else 0
        val places = arrayOf(place)
        val event =
            MotionEvent.obtain(
                time, time, action, 1, pointer, places, 0, button, 1f, 1f, 0, 0, source, 0,
            )
        event.offsetLocation(-left.toFloat(), -top.toFloat())
        return dispatchTouchEvent(event).also { event.recycle() }
    }

    /** Steps through frames until the main thread finds a condition true. */
    private fun TestScreen<*>.waitFor(condition: () -> Boolean) = frames { !condition() }

    private companion object {
        const val QUOTE = 1

        /** The least room in pixels between two paragraphs. */
        const val LINE_GAP = 12
    }
}
