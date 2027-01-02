package com.rork.markdown

import android.annotation.TargetApi
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.graphics.Color
import android.graphics.Rect
import android.os.Build
import android.os.SystemClock
import android.view.ActionMode
import android.view.ContextMenu
import android.view.InputDevice
import android.view.KeyEvent
import android.view.Menu
import android.view.MenuItem
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewGroup
import android.view.inspector.WindowInspector
import android.widget.ArrayAdapter
import android.widget.FrameLayout
import android.widget.ListView
import android.widget.ScrollView
import android.widget.TextView
import android.window.OnBackInvokedCallback
import android.window.OnBackInvokedDispatcher
import com.rork.markdown.selection.LONGEST_SHARED_TEXT
import com.rork.markdown.selection.SelectionHandle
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

    /** A third tap ends the selection and can start another double tap, as in a `TextView`. */
    @Test
    fun aFingerThatGoesOnTappingSelectsWithEverySecondTap() = onMainThread {
        val view = viewOf("One two")
        val line = view.line(0)
        val time = SystemClock.uptimeMillis()
        val selected = List(4) {
            view.tap(line.right - 4, line.centerY(), time)
            view.selectedText
        }
        assertEquals(listOf(null, "two", null, "two"), selected)
    }

    /** The word beside the block would otherwise be the closest one. */
    @Test
    fun aViewOfTheAppIsNoPartOfTheSelectedText() {
        val view = viewInWindow("One two\n\n```box\ncode\n```\n\nThree")
        view.onMain { codeBlockRenderers = listOf(TestBoxes) }
        TestScreen(view).use { screen ->
            screen.onScreen {
                val (place, box) = view.line(0) to view.getChildAt(0)
                repeat(2) { view.tap(place.left + 4, box.top + box.height / 2) }
                assertFalse(view.hasSelection())
                view.textSelection.selectAll()
                assertEquals("One two\n\nThree", view.selectedText)
            }
        }
    }

    /** The block has no view yet, because it is far below the screen. */
    @Test
    fun aCopyLeavesOutTheCodeOfAViewThatNobodySaw() {
        val text = "Text\n\n".repeat(200)
        val view = viewInWindow("$text```box\ncode\n```\n\nEnd")
        view.onMain { codeBlockRenderers = listOf(TestBoxes) }
        TestScreen(view).use { screen ->
            screen.onScreen {
                view.textSelection.selectAll()
                assertEquals("${text}End", view.selectedText)
                assertEquals(0, view.childCount)
            }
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
                screen.frame(view::requestLayout)
                assertEquals(first, screen.onScreen { view.selectedText?.take(26) })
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
        assertEquals("aaaa ", drag(4f))
        repeat(2) { assertEquals("aaaa bbbbbbbb", drag(10.7f)) }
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

    /** The mouse starts before a mark that is no word, and comes back after more text arrived. */
    @Test
    fun aMouseTakesBackWhatItSelectedAlsoAfterTextArrived() {
        val view = viewInWindow("!!!!aaaa")
        TestScreen(view).use { screen ->
            val line = screen.onScreen { view.line(0) }
            fun move(action: Int, x: Int): String? {
                screen.frame { view.touch(action, x, line.centerY(), InputDevice.SOURCE_MOUSE) }
                return screen.onScreen(view::selectedText)
            }
            move(MotionEvent.ACTION_DOWN, line.left)
            assertEquals("!!!!aaaa", move(MotionEvent.ACTION_MOVE, line.right))
            screen.frame { view.document!!.append("\n\nMore") }
            val part = move(MotionEvent.ACTION_MOVE, line.centerX())
            assertTrue(part!!.length < 8, part)
        }
    }

    /** The mouse moves down over a wide table, which neither the page nor the table follows. */
    @Test
    fun aMouseSelectsWhereAFingerScrolls() {
        val cells = "| ${"wide ".repeat(8)}".repeat(4) + "|"
        val rows = listOf(cells, "| - ".repeat(4) + "|") + List(20) { cells }
        for ((right, down) in listOf(-400 to 0, 0 to 200)) {
            val view = viewInWindow(rows.joinToString("\n"))
            TestScreen(view).use { screen ->
                screen.onScreen {
                    val actions = listOf(MotionEvent.ACTION_DOWN, MotionEvent.ACTION_MOVE)
                    for ((part, action) in actions.withIndex()) {
                        val (x, y) = 600 + part * right to 200 + part * down
                        val event = event(action, x, y, InputDevice.SOURCE_MOUSE)
                        screen.scrollView.dispatchTouchEvent(event)
                        event.recycle()
                    }
                }
                assertTrue(screen.onScreen(view::hasSelection))
                assertEquals(0, screen.onScreen { screen.scrollView.scrollY })
                assertTrue(screen.onScreen { view.scrolledCards() }.isEmpty())
            }
        }
    }

    /**
     * The toolbar opens with the second tap, and one of the selections ends before the next frame.
     *
     * A view that can take the focus from a touch would use the next tap for that alone.
     */
    @Test
    fun aSelectionLeavesNothingBehind() {
        for (hasFrame in listOf(false, true)) {
            val view = viewInWindow("One two")
            val callback = Commands()
            var clicks = 0
            view.onMain {
                setCustomSelectionActionModeCallback(callback)
                setOnClickListener { clicks++ }
            }
            TestScreen(view).use { screen ->
                val line = screen.onScreen { view.line(0) }
                screen.onScreen {
                    repeat(2) { view.tap(line.right - 4, line.centerY()) }
                    if (!hasFrame) view.clearSelection()
                }
                screen.rest()
                assertEquals(hasFrame, screen.onScreen(view::hasSelection))
                screen.frame(view::clearSelection)
                screen.rest()
                assertEquals(1, callback.closings)

                clicks = 0
                screen.onScreen { view.tap(line.right - 4, line.centerY()) }
                screen.rest()
                assertEquals(1, clicks)
            }
        }
    }

    /** A list that drops a row cuts it off before the row leaves the window. */
    @Test
    fun aRowThatItsListDropsGivesTheBackGestureBack() {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU)
        val view = viewInWindow("One")
        val other = viewInWindow("Two")
        lateinit var list: ListView
        val create = { context: Context ->
            list = context.listViewOf(view, other)
            Surroundings(context).apply { addView(list) }
        }
        TestScreen(create).use { screen ->
            val line = screen.onScreen { view.line(0) }
            screen.onScreen { repeat(2) { view.tap(line.centerX(), line.centerY()) } }
            screen.rest()
            assertEquals(1, screen.onScreen { screen.scrollView.backCallbacks.size })
            screen.frame {
                @Suppress("UNCHECKED_CAST")
                (list.adapter as ArrayAdapter<View>).remove(view)
            }
            screen.rest()
            assertFalse(screen.onScreen(view::isAttachedToWindow))
            assertEquals(0, screen.onScreen { screen.scrollView.backCallbacks.size })
        }
    }

    @Test
    fun theToolbarStaysAwayWhileNoneOfTheSelectionShows() {
        val view = viewInWindow("Text\n\n".repeat(200))
        lateinit var page: ScrollView
        val create = { context: Context ->
            page = context.scrollViewOf(view)
            Surroundings(context).apply { addView(page) }
        }
        TestScreen(create).use { screen ->
            fun showsToolbarAt(top: Int): Boolean {
                screen.frame { page.scrollTo(0, top) }
                screen.rest()
                return screen.onScreen {
                    val (frame, part) = screen.scrollView.toolbarFrame() to view.visiblePart()!!
                    frame.top <= part.bottom && part.top <= frame.bottom
                }
            }
            screen.frame { page.scrollTo(0, 10_000) }
            screen.rest()
            screen.onScreen { repeat(2) { view.tap(80, view.visiblePart()!!.centerY()) } }
            assertTrue(showsToolbarAt(10_100))
            assertFalse(showsToolbarAt(0))
        }
    }

    /** Twice as far from the corner of the view lies another word. */
    @Test
    fun aPressFindsItsWordInAViewThatIsScaled() {
        val view = viewInWindow("One two three")
        view.onMain {
            pivotX = 0f
            pivotY = 0f
            scaleX = 2f
            scaleY = 2f
        }
        TestScreen(view).use { screen ->
            val line = screen.onScreen { view.line(0) }
            screen.onScreen {
                val (left, top) = IntArray(2).also(view::getLocationOnScreen)
                val (x, y) = left + 2 * (line.left + 20) to top + 2 * line.centerY()
                val taps = List(2) { listOf(MotionEvent.ACTION_DOWN, MotionEvent.ACTION_UP) }
                for (action in taps.flatten()) {
                    val event = event(action, x, y, InputDevice.SOURCE_TOUCHSCREEN)
                    event.offsetLocation(-left.toFloat(), -top.toFloat())
                    screen.scrollView.dispatchTouchEvent(event)
                    event.recycle()
                }
            }
            assertEquals("One", screen.onScreen(view::selectedText))
        }
    }

    /** The finger that holds the handle lifts first, and the other one then moves away. */
    @Test
    fun aHandleStaysWithItsFinger() = onMainThread {
        val actions = mutableListOf<Int>()
        val handle = SelectionHandle(viewOf("One"), { true }) { action, _, _ -> actions += action }
        val places = listOf(20 to 20, 40 to 40)
        val second = 1 shl MotionEvent.ACTION_POINTER_INDEX_SHIFT
        val touches =
            listOf(
                MotionEvent.ACTION_DOWN to listOf(0),
                MotionEvent.ACTION_POINTER_DOWN or second to listOf(0, 1),
                MotionEvent.ACTION_POINTER_UP to listOf(0, 1),
                MotionEvent.ACTION_MOVE to listOf(1),
                MotionEvent.ACTION_UP to listOf(1),
            )
        for ((action, fingers) in touches) {
            val touched = fingers.map(places::get)
            val event = event(action, fingers, touched, InputDevice.SOURCE_TOUCHSCREEN)
            handle.dispatchTouchEvent(event)
            event.recycle()
        }
        assertEquals(1, actions.count { it == MotionEvent.ACTION_UP })
        assertEquals(MotionEvent.ACTION_UP, actions.last())
        assertFalse(MotionEvent.ACTION_MOVE in actions)
    }

    /** Android cancels a touch with an event about the first finger, also when another one is down. */
    @Test
    fun aHandleLetsGoWhenItsTouchIsCanceled() = onMainThread {
        val actions = mutableListOf<Int>()
        val handle = SelectionHandle(viewOf("One"), { true }) { action, _, _ -> actions += action }
        for ((action, finger) in listOf(MotionEvent.ACTION_DOWN to 1, MotionEvent.ACTION_CANCEL to 0)) {
            val place = listOf(20 to 20)
            val event = event(action, listOf(finger), place, InputDevice.SOURCE_TOUCHSCREEN)
            handle.dispatchTouchEvent(event)
            event.recycle()
        }
        assertEquals(listOf(MotionEvent.ACTION_DOWN, MotionEvent.ACTION_UP), actions)
    }

    /** The app scrolls the view itself, by less than what lies above the word. */
    @Test
    fun aHandleShowsInAViewThatIsScrolledItself() {
        val view = viewInWindow("Text\n\n".repeat(10))
        TestScreen(view).use { screen ->
            val line = screen.onScreen { view.line(6) }
            screen.frame { view.scrollTo(0, line.top - 100) }
            screen.onScreen { repeat(2) { view.tap(line.centerX(), 100 + line.height() / 2) } }
            screen.rest()
            assertEquals("Text", screen.onScreen(view::selectedText))
            assertEquals(2, screen.onScreen(::shownHandles).size)
        }
    }

    @Test
    fun aMouseThatIsLetGoSelectsUpToThere() = onMainThread {
        val view = viewOf("aaaaaaaa")
        val line = view.line(0)
        val mouse = InputDevice.SOURCE_MOUSE
        view.touch(MotionEvent.ACTION_DOWN, line.left, line.centerY(), mouse)
        view.touch(MotionEvent.ACTION_UP, line.right, line.centerY(), mouse)
        assertEquals("aaaaaaaa", view.selectedText)
    }

    @Test
    fun anAppCanCloseTheDocumentWhenItsSelectionEnds() {
        val view = viewInWindow("One two")
        val callback = Commands()
        view.onMain { setCustomSelectionActionModeCallback(callback) }
        TestScreen(view).use { screen ->
            val line = screen.onScreen { view.line(0) }
            val document = screen.onScreen { view.document!! }
            screen.onScreen { repeat(2) { view.tap(line.right - 4, line.centerY()) } }
            screen.rest()
            callback.onClose = document::close
            screen.frame { document.text = "Another text" }
            screen.rest()
            assertEquals(1, callback.closings)
        }
    }

    @Test
    fun clearingNoSelectionLeavesAPressAlone() {
        val view = viewInWindow("One")
        TestScreen(view).use { screen ->
            val line = screen.onScreen { view.line(0) }
            screen.onScreen {
                view.touch(MotionEvent.ACTION_DOWN, line.centerX(), line.centerY())
                view.clearSelection()
            }
            screen.waitFor(view::hasSelection)
        }
    }

    /** The first tap takes most of the time that Android allows for the pause after it. */
    @Test
    fun aDoubleTapCountsFromTheEndOfTheFirstTap() = onMainThread {
        val view = viewOf("One two")
        val line = view.line(0)
        val pause = ViewConfiguration.getDoubleTapTimeout().toLong()
        var time = SystemClock.uptimeMillis()
        val (down, up) = MotionEvent.ACTION_DOWN to MotionEvent.ACTION_UP
        for (action in listOf(down, up, down)) {
            val (x, y) = line.right - 4f to line.exactCenterY()
            val event = MotionEvent.obtain(time, time, action, x, y, 0)
            view.dispatchTouchEvent(event)
            event.recycle()
            time += pause - 100
        }
        assertEquals("two", view.selectedText)
    }

    /** The finger that selects lifts first, and the other one then moves away. */
    @Test
    fun anotherFingerDoesNotTakeOverTheSelection() {
        val view = viewInWindow("One two three")
        TestScreen(view).use { screen ->
            val line = screen.onScreen { view.line(0) }
            val (left, top) = screen.onScreen { IntArray(2).also(view::getLocationOnScreen) }
            val fingers = listOf(line.right - 4 to line.centerY(), line.left + 4 to 300)
            fun touch(action: Int, vararg touched: Int) = screen.onScreen {
                val places = touched.map { fingers[it].first + left to fingers[it].second + top }
                val event = event(action, touched.toList(), places, InputDevice.SOURCE_TOUCHSCREEN)
                event.offsetLocation(-left.toFloat(), -top.toFloat())
                view.dispatchTouchEvent(event)
                event.recycle()
            }
            val second = 1 shl MotionEvent.ACTION_POINTER_INDEX_SHIFT
            screen.onScreen { view.tap(line.right - 4, line.centerY()) }
            touch(MotionEvent.ACTION_DOWN, 0)
            assertEquals("three", screen.onScreen(view::selectedText))
            touch(MotionEvent.ACTION_POINTER_DOWN or second, 0, 1)
            touch(MotionEvent.ACTION_POINTER_UP, 0, 1)
            touch(MotionEvent.ACTION_MOVE, 1)
            touch(MotionEvent.ACTION_UP, 1)
            assertEquals("three", screen.onScreen(view::selectedText))
        }
    }

    /** The table is above the screen when the view draws its highlight ahead. */
    @Test
    fun theHighlightOfAScrolledTableIsInItsPlaceBeforeTheTableShows() {
        val cells = "| ${"wide ".repeat(8)}".repeat(4) + "|"
        val view = viewInWindow("$cells\n${"| - ".repeat(4)}|\n\n" + "Text\n\n".repeat(60))
        val callback = Commands()
        view.onMain { setCustomSelectionActionModeCallback(callback) }
        TestScreen(view).use { screen ->
            val card = screen.onScreen { view.document!!.core.places(0, view.height).cards.single() }
            val below = card.frame.bottom.toInt() + 300
            screen.frame {
                view.scroll(card, 200)
                screen.scrollView.scrollTo(0, below)
            }
            screen.rest()
            screen.onScreen { repeat(2) { view.tap(80, below + 500) } }
            screen.onScreen { callback.click(android.R.id.selectAll) }
            screen.rest()
            screen.frame { screen.scrollView.scrollTo(0, 0) }
            val ahead = screen.pictureOf(screen.scrollView)
            screen.frame(view::invalidate)
            assertTrue(screen.pictureOf(screen.scrollView).sameAs(ahead))
        }
    }

    /** The app gives every word a color behind it that hides all that lies below. */
    @Test
    fun theHighlightLiesOnTheBackgroundsOfTheApp() {
        val view = viewInWindow("`one`\n\n```\ntwo\n```\n\n| three |\n| --- |\n| four |")
        val callback = Commands()
        view.onMain {
            setCustomSelectionActionModeCallback(callback)
            style = MarkdownStyle {
                codeSpan.backgroundColor = Color.MAGENTA
                codeBlock.backgroundColor = Color.MAGENTA
                table.backgroundColor = Color.MAGENTA
                table.headerBackgroundColor = Color.CYAN
            }
        }
        TestScreen(view).use { screen ->
            val word = screen.onScreen { view.line(0) }
            screen.onScreen { repeat(2) { view.tap(word.left + 4, word.centerY()) } }
            screen.onScreen { callback.click(android.R.id.selectAll) }
            screen.rest()
            val frames =
                screen.onScreen {
                    val core = view.document!!.core
                    core.selectionAreas(0, core.height, ByteArray(0))!!.frames
                }
            assertEquals(4, frames.size)
            for (picture in listOf(screen.pictureOf(view), screen.onScreen { view.picture() })) {
                for (frame in frames) {
                    val x = view.paddingLeft + frame.centerX().toInt()
                    val y = view.textTop + frame.top.toInt() + 1
                    assertEquals(Color.YELLOW, picture.getPixel(x, y))
                }
            }
        }
    }

    /** What the test posts runs after the long press, because it waits as long and came later. */
    @Test
    fun aPressEndsWhenItsTextGoesAwayOrTheViewIsDisabled() {
        val changes =
            listOf<(MarkdownView) -> Unit>(
                { it.document = MarkdownDocument("Two") },
                { it.document!!.text = "Two" },
                { it.isEnabled = false },
                { view ->
                    view.setOnLongClickListener {
                        view.isTextSelectable = false
                        false
                    }
                },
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

    /** A narrow view has no room for the markers of all lists that the item starts with. */
    @Test
    fun aSelectionEndsWhenAnotherWidthShowsMoreMarkersBeforeIt() {
        val view = viewInWindow("- ".repeat(6) + "One")
        TestScreen(view).use { screen ->
            fun setWidth(width: Int) =
                screen.frame { view.layoutParams = view.layoutParams.apply { this.width = width } }
            val width = screen.onScreen { view.width }
            setWidth(width / 3)
            val line = screen.onScreen { view.line(0) }
            screen.onScreen { repeat(2) { view.tap(line.right - 4, line.centerY()) } }
            assertEquals("One", screen.onScreen(view::selectedText))
            setWidth(width)
            assertNull(screen.onScreen(view::selectedText))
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
            screen.waitForFocus()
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
    fun aSelectionWithoutTextOffersOnlyToSelectAll() {
        val view = viewInWindow("```\n```")
        view.onMain { selectionActions = listOf(MarkdownSelectionAction("Ask") {}) }
        TestScreen(view).use { screen ->
            val (copy, share, all) =
                listOf(android.R.string.copy, R.string.markdown_share, android.R.string.selectAll)
                    .map(view.context::getString)
            fun assertShows(vararg titles: String) {
                screen.waitFor { toolbarButtons().map { "${it.text}" } == titles.toList() }
            }
            screen.onScreen {
                view.context.copyText("Before", null)
                repeat(2) { view.tap(view.width / 2, view.height / 2) }
            }
            assertShows(all)
            assertEquals("", screen.onScreen(view::selectedText))
            screen.onScreen { view.onKeyDown(KeyEvent.KEYCODE_COPY, KeyEvent(0, 0)) }
            assertEquals("Before", screen.copiedText())

            screen.frame { view.document!!.append("\n\nOne") }
            screen.onScreen { (toolbarButtons().single().parent as View).performClick() }
            assertShows(copy, share, "Ask")
        }
    }

    @Test
    fun theToolbarLeavesOutACopyThatTheAppHid() {
        val view = viewInWindow("```\n```")
        val callback =
            object : ActionMode.Callback by Commands() {
                override fun onCreateActionMode(mode: ActionMode, menu: Menu): Boolean {
                    menu.findItem(android.R.id.copy).isVisible = false
                    return true
                }
            }
        view.onMain {
            selectionActions = listOf(MarkdownSelectionAction("Ask") {})
            setCustomSelectionActionModeCallback(callback)
        }
        TestScreen(view).use { screen ->
            val (share, all) =
                listOf(R.string.markdown_share, android.R.string.selectAll).map(view.context::getString)
            fun assertShows(vararg titles: String) {
                screen.waitFor { toolbarButtons().map { "${it.text}" } == titles.toList() }
            }
            screen.onScreen { repeat(2) { view.tap(view.width / 2, view.height / 2) } }
            assertShows(all)
            screen.frame { view.document!!.append("\n\nOne") }
            screen.onScreen { (toolbarButtons().single().parent as View).performClick() }
            assertShows(share, "Ask")
        }
    }

    @Test
    fun theToolbarPassesTheTextOnToOtherApps() = withTranslator {
        val view = viewInWindow("One **two**")
        val callback = Commands()
        view.onMain { setCustomSelectionActionModeCallback(callback) }
        val (share, translate) = passedOn {
            TestScreen(view).use { screen ->
                val line = screen.onScreen { view.line(0) }
                fun choose(title: String) {
                    callback.mode = null
                    screen.onScreen { repeat(2) { view.tap(line.right - 4, line.centerY()) } }
                    screen.waitFor { callback.mode != null }
                    screen.onScreen {
                        val menu = callback.mode!!.menu
                        val items = List(menu.size(), menu::getItem)
                        assertTrue(callback.click(items.single { "${it.title}" == title }.itemId))
                        assertFalse(view.hasSelection())
                    }
                    screen.rest()
                }
                choose(view.context.getString(R.string.markdown_share))
                choose("Test translator")
            }
        }
        assertEquals("two", share.sharedText)
        assertEquals(TranslatorActivity::class.java.name, translate.component?.className)
        assertEquals("two", translate.getStringExtra(Intent.EXTRA_PROCESS_TEXT))
        assertTrue(translate.getBooleanExtra(Intent.EXTRA_PROCESS_TEXT_READONLY, false))
    }

    @Test
    fun aTextThatIsTooLongForOtherAppsCanOnlyBeCopied() = withTranslator {
        val paragraph = "two three ".repeat(100).trim()
        val view = viewInWindow("One\n\n" + "$paragraph\n\n".repeat(LONGEST_SHARED_TEXT / 1_000))
        val callback = Commands()
        view.onMain {
            selectionActions = listOf(MarkdownSelectionAction("Ask") {})
            setCustomSelectionActionModeCallback(callback)
        }
        TestScreen(view).use { screen ->
            fun offers(): List<String> = screen.onScreen {
                val menu = callback.mode!!.menu
                List(menu.size(), menu::getItem).filter { it.isVisible }.map { "${it.title}" }
            }
            screen.onScreen {
                repeat(2) { view.tap(view.paddingLeft + 4, view.paddingTop + 20) }
                assertEquals("One", view.selectedText)
            }
            screen.waitFor { callback.mode != null }
            val (copy, share, all) =
                listOf(android.R.string.copy, R.string.markdown_share, android.R.string.selectAll)
                    .map(view.context::getString)
            val expected = listOf(copy, "Quote", share, all, "Ask", "Test translator")
            assertEquals(emptyList(), expected - offers().toSet())
            screen.onScreen { callback.click(android.R.id.selectAll) }
            assertEquals(setOf(copy, "Quote", "Ask"), offers().toSet())
        }
    }

    @Test
    fun theMenuOfARightClickPassesTheTextOnToOtherApps() = withTranslator {
        val view = viewInWindow("One two")
        var menu: ContextMenu? = null
        view.onMain { setOnCreateContextMenuListener { opened, _, _ -> menu = opened } }
        val intents = passedOn {
            TestScreen(view).use { screen ->
                val line = screen.onScreen { view.line(0) }
                screen.onScreen { repeat(2) { view.tap(line.right - 4, line.centerY()) } }
                screen.rest()
                screen.onScreen {
                    view.touch(MotionEvent.ACTION_DOWN, line.right - 4, line.centerY(), SECONDARY)
                    val items = menu!!.let { List(it.size(), it::getItem) }
                    val translate = items.single { "${it.title}" == "Test translator" }
                    menu!!.performIdentifierAction(translate.itemId, 0)
                    menu!!.close()
                    assertFalse(view.hasSelection())
                }
                screen.rest()
            }
        }
        val translate = intents.single()
        assertEquals(TranslatorActivity::class.java.name, translate.component?.className)
        assertEquals("two", translate.getStringExtra(Intent.EXTRA_PROCESS_TEXT))
    }

    /** A composable passes new actions many times in a second, also while the toolbar is open. */
    @Test
    fun theToolbarRunsTheNewestActionAndChangesOnlyWithATitle() {
        val view = viewInWindow("One **two**")
        val callback = Commands(hasShare = false)
        val chosen = mutableListOf<Pair<Int, MarkdownSelection>>()
        fun MarkdownView.offer(version: Int, vararg titles: String) {
            selectionActions = titles.map { MarkdownSelectionAction(it) { chosen += version to it } }
        }
        view.onMain {
            setCustomSelectionActionModeCallback(callback)
            offer(0, "Ask")
        }
        TestScreen(view).use { screen ->
            val line = screen.onScreen { view.line(0) }
            screen.onScreen { repeat(2) { view.tap(line.right - 4, line.centerY()) } }
            screen.waitFor { callback.mode != null }
            screen.rest()
            val (copy, all) =
                listOf(android.R.string.copy, android.R.string.selectAll).map(view.context::getString)
            fun assertShows(vararg titles: String) {
                screen.waitFor { toolbarButtons().map { "${it.text}" } == titles.toList() }
            }
            assertShows(copy, "Quote", all, "Ask")
            val buttons = screen.onScreen(::toolbarButtons)
            val preparations = callback.preparations
            screen.frame { for (version in 1..100) view.offer(version, "Ask") }
            screen.rest()
            assertEquals(preparations, callback.preparations)
            assertEquals(buttons, screen.onScreen(::toolbarButtons))

            screen.onScreen { view.offer(101, "Find", "Ask") }
            assertShows(copy, "Quote", all, "Find", "Ask")
            screen.onScreen { view.offer(102, "Look", "Ask") }
            assertShows(copy, "Quote", all, "Look", "Ask")
            screen.onScreen { view.offer(103, "Ask", "Look") }
            assertShows(copy, "Quote", all, "Ask", "Look")
            assertEquals(0, callback.closings)
            screen.onScreen { (toolbarButtons().last().parent as View).performClick() }
            assertEquals(listOf(103 to MarkdownSelection("two", "**two**")), chosen)
            assertFalse(screen.onScreen(view::hasSelection))
            screen.frame { }
            assertEquals(1, callback.closings)
        }
    }

    @Test
    fun theToolbarOffersToSelectTheTextThatArrives() {
        val view = viewInWindow("One two")
        val callback = Commands()
        val workers = TestWorkers()
        view.onMain {
            document!!.withWorkers(workers)
            setCustomSelectionActionModeCallback(callback)
        }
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
                screen.frames { workers.runJob() }
                screen.onScreen { callback.mode!!.menu.findItem(android.R.id.selectAll).isVisible }
            }
            assertEquals(listOf(false, true), offers)
        }
    }

    @Test
    fun aKeyboardSelectsAllCopiesAndEndsTheSelection() {
        val view = viewInWindow("One two")
        TestScreen(view).use { screen ->
            val line = screen.onScreen { view.line(0) }
            fun press(key: Int, keys: Int = 0): Boolean = screen.onScreen {
                val down = KeyEvent(0, 0, KeyEvent.ACTION_DOWN, key, 0, keys)
                val up = KeyEvent.changeAction(down, KeyEvent.ACTION_UP)
                listOf(down, up).map {
                    view.dispatchKeyEventPreIme(it) || view.dispatchKeyEvent(it) ||
                        view.dispatchKeyShortcutEvent(it)
                }.first()
            }
            val control = KeyEvent.META_CTRL_ON or KeyEvent.META_CTRL_LEFT_ON
            assertFalse(press(KeyEvent.KEYCODE_A, control))
            for (copy in listOf(KeyEvent.KEYCODE_C to control, KeyEvent.KEYCODE_COPY to 0)) {
                screen.onScreen { repeat(2) { view.tap(line.right - 4, line.centerY()) } }
                screen.rest()
                assertTrue(press(KeyEvent.KEYCODE_A, control))
                assertEquals("One two", screen.onScreen(view::selectedText))
                screen.onScreen { view.context.copyText("Before", null) }
                assertTrue(press(copy.first, copy.second))
                assertEquals("One two", screen.copiedText())
                screen.rest()
            }
            screen.onScreen { repeat(2) { view.tap(line.right - 4, line.centerY()) } }
            screen.rest()
            assertTrue(press(KeyEvent.KEYCODE_ESCAPE))
            assertFalse(screen.onScreen(view::hasSelection))
        }
    }

    /** A click beside the selection ends it, and a menu that a long press opens gets no commands. */
    @Test
    fun aRightClickOpensAMenuWithTheCommands() {
        val view = viewInWindow("One two")
        var menu: ContextMenu? = null
        val chosen = mutableListOf<String>()
        fun MarkdownView.offer(version: Int, vararg titles: String = arrayOf("Ask")) {
            selectionActions =
                titles.map { title ->
                    MarkdownSelectionAction(title) { chosen += "$title ${it.text} $version" }
                }
        }
        view.onMain {
            setOnCreateContextMenuListener { opened, _, _ -> menu = opened }
            offer(0)
        }
        val (copy, share, all) =
            listOf(android.R.id.copy, android.R.id.shareText, android.R.id.selectAll)
        TestScreen(view).use { screen ->
            val line = screen.onScreen { view.line(0) }
            fun click(x: Int): List<Int> {
                screen.onScreen {
                    val event = event(MotionEvent.ACTION_DOWN, x, line.centerY(), SECONDARY)
                    view.dispatchTouchEvent(event)
                    event.recycle()
                }
                return screen.onScreen { menu!!.let { List(it.size()) { item -> it.getItem(item).itemId } } }
            }
            fun last() = menu!!.getItem(menu!!.size() - 1)
            screen.onScreen {
                val (down, up) = MotionEvent.ACTION_DOWN to MotionEvent.ACTION_UP
                for (action in listOf(down, up, down, up)) {
                    view.touch(action, line.right - 4, line.centerY(), InputDevice.SOURCE_MOUSE)
                }
            }
            screen.rest()
            val offered = click(line.right - 4)
            assertEquals(listOf(copy, share, all, last().itemId), offered)
            screen.onScreen { menu!!.performIdentifierAction(copy, 0) }
            screen.onScreen { menu!!.close() }
            assertEquals("two", screen.copiedText())
            screen.rest()
            assertEquals(listOf(all), click(line.left + 4))
            assertFalse(screen.onScreen(view::hasSelection))
            screen.onScreen { menu!!.performIdentifierAction(all, 0) }
            assertEquals("One two", screen.onScreen(view::selectedText))
            screen.onScreen { menu!!.close() }
            screen.rest()
            assertEquals(3, click(line.right - 4).size)
            screen.onScreen {
                view.offer(1, "Find", "Ask")
                assertEquals(listOf("Find", "Ask"), (2..3).map { "${menu!!.getItem(it).title}" })
                menu!!.performIdentifierAction(last().itemId, 0)
                menu!!.close()
            }
            assertEquals(listOf("Ask One two 1"), chosen)
            assertFalse(screen.onScreen(view::hasSelection))
            screen.rest()
            screen.onScreen { view.showContextMenu(1f, 1f) }
            assertEquals(0, screen.onScreen { menu!!.size() })
            screen.onScreen { menu!!.close() }
            screen.onScreen(view::clearSelection)
            screen.rest()
            assertEquals(listOf(all), click(line.left + 4))
            screen.onScreen {
                view.isTextSelectable = false
                menu!!.performIdentifierAction(all, 0)
            }
            assertFalse(screen.onScreen(view::hasSelection))
            screen.onScreen { menu!!.close() }
        }
    }

    /** Android 14 and later show no toolbar for a mouse. */
    @Test
    fun aMouseTakesTheToolbarOfAFingerAway() {
        val view = viewInWindow("One two")
        val callback = Commands()
        view.onMain { setCustomSelectionActionModeCallback(callback) }
        TestScreen(view).use { screen ->
            val line = screen.onScreen { view.line(0) }
            screen.onScreen { repeat(2) { view.tap(line.right - 4, line.centerY()) } }
            screen.waitFor { callback.mode != null }
            screen.onScreen {
                val drag = listOf(MotionEvent.ACTION_DOWN, MotionEvent.ACTION_MOVE, MotionEvent.ACTION_UP)
                for ((action, x) in drag zip listOf(line.left, line.right + 4, line.right + 4)) {
                    view.touch(action, x, line.centerY(), InputDevice.SOURCE_MOUSE)
                }
            }
            screen.rest()
            assertEquals("One two", screen.onScreen(view::selectedText))
            val hasToolbar = Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE
            assertEquals(if (hasToolbar) 0 else 1, callback.closings)
        }
    }

    /**
     * It shows only once the finger moves, and never for a mouse. The end of a long word is far from
     * a finger in its middle.
     */
    @Test
    fun aMagnifierShowsWhileAFingerMovesTheSelection() {
        for (source in listOf(InputDevice.SOURCE_TOUCHSCREEN, InputDevice.SOURCE_MOUSE)) {
            val view = viewInWindow("Text\n\n".repeat(8) + "One ${"long".repeat(9)}")
            TestScreen(view).use { screen ->
                val line = screen.onScreen { view.line(8) }
                val middle = line.left + line.width() * 2 / 3
                val shown = listOf(
                    MotionEvent.ACTION_DOWN to line.left + 4,
                    MotionEvent.ACTION_UP to line.left + 4,
                    MotionEvent.ACTION_DOWN to line.left + 4,
                    MotionEvent.ACTION_MOVE to middle,
                    MotionEvent.ACTION_UP to middle,
                ).map { (action, x) ->
                    screen.frame { view.touch(action, x, line.centerY(), source) }
                    screen.onScreen { view.textSelection.magnifier.frame != null }
                }
                val isTouch = source == InputDevice.SOURCE_TOUCHSCREEN
                assertEquals(listOf(false, false, false, isTouch, false), shown)
            }
        }
    }

    @Test
    fun aMagnifierStaysAtTheTextWhenTheFingerGoesPastItsEnd() {
        val view = viewInWindow("Text\n\n".repeat(8) + "One two three")
        TestScreen(view).use { screen ->
            val line = screen.onScreen { view.line(8) }
            fun middleWithFingerAt(action: Int, x: Int): Int? {
                screen.frame { view.touch(action, x, line.centerY(), InputDevice.SOURCE_TOUCHSCREEN) }
                return screen.onScreen { view.textSelection.magnifier.frame?.centerX() }
            }
            screen.onScreen { view.tap(line.left + 4, line.centerY()) }
            middleWithFingerAt(MotionEvent.ACTION_DOWN, line.left + 4)
            val middle = middleWithFingerAt(MotionEvent.ACTION_MOVE, line.right + 20)
            assertNotNull(middle)
            assertEquals(middle, middleWithFingerAt(MotionEvent.ACTION_MOVE, line.right + 40))
        }
    }

    /** The start of the selection is then closer to the finger than the end of the long word. */
    @Test
    fun aMagnifierShowsTheLineOfTheFingerAtTheStartOfALongWord() {
        val view = viewInWindow("Text\n\n".repeat(7) + "One\n\n" + "long".repeat(6))
        TestScreen(view).use { screen ->
            val (line, below) = screen.onScreen { view.line(7) to view.line(8) }
            fun middleWithFingerAt(action: Int, x: Int, y: Int): Int? {
                screen.frame { view.touch(action, x, y, InputDevice.SOURCE_TOUCHSCREEN) }
                return screen.onScreen { view.textSelection.magnifier.frame?.centerY() }
            }
            screen.onScreen { view.tap(line.left + 4, line.centerY()) }
            middleWithFingerAt(MotionEvent.ACTION_DOWN, line.left + 4, line.centerY())
            val middle = middleWithFingerAt(MotionEvent.ACTION_MOVE, line.right, line.centerY())
            val x = below.left + below.width() * 5 / 8
            val far = middleWithFingerAt(MotionEvent.ACTION_MOVE, x, below.centerY())
            val near = middleWithFingerAt(MotionEvent.ACTION_MOVE, below.left + 8, below.centerY())
            assertTrue(assertNotNull(far) > assertNotNull(middle))
            assertEquals(far, near)
        }
    }

    /** The view around the text takes the touch for itself and cancels it here. */
    @Test
    fun aFingerThatScrollsGivesTheSelectionOfAMouseNoHandles() {
        val view = viewInWindow("One two")
        TestScreen(view).use { screen ->
            val line = screen.onScreen { view.line(0) }
            fun touch(source: Int, vararg actions: Int) = screen.onScreen {
                for (action in actions) view.touch(action, line.right - 4, line.centerY(), source)
            }
            val (down, up) = MotionEvent.ACTION_DOWN to MotionEvent.ACTION_UP
            touch(InputDevice.SOURCE_MOUSE, down, up, down, up)
            screen.rest()
            touch(InputDevice.SOURCE_TOUCHSCREEN, down, MotionEvent.ACTION_CANCEL)
            screen.frame { }
            assertEquals("two", screen.onScreen(view::selectedText))
            assertEquals(emptyList(), screen.onScreen(::shownHandles))
        }
    }

    /** Another app can come to the front while the finger is down. */
    @Test
    fun aMagnifierGoesAwayWithItsWindow() {
        val view = viewInWindow("Text\n\n".repeat(8) + "One two three")
        TestScreen(view).use { screen ->
            val line = screen.onScreen { view.line(8) }
            fun isShownAfter(action: Int, x: Int, visibility: Int = View.VISIBLE): Boolean {
                screen.frame {
                    view.rootView.visibility = visibility
                    view.touch(action, x, line.centerY(), InputDevice.SOURCE_TOUCHSCREEN)
                }
                return screen.onScreen { view.textSelection.magnifier.frame != null }
            }
            screen.onScreen { view.tap(line.left + 4, line.centerY()) }
            isShownAfter(MotionEvent.ACTION_DOWN, line.left + 4)
            assertTrue(isShownAfter(MotionEvent.ACTION_MOVE, line.centerX()))
            assertFalse(isShownAfter(MotionEvent.ACTION_MOVE, line.right, View.INVISIBLE))
        }
    }

    @Test
    fun aHandleMakesRoomForTheMagnifier() {
        val view = viewInWindow("Text\n\n".repeat(10))
        TestScreen(view).use { screen ->
            val (line, below) = screen.onScreen { view.line(7) to view.line(8) }
            screen.onScreen { repeat(2) { view.tap(line.centerX(), line.centerY()) } }
            screen.rest()
            val (start, end) = screen.onScreen(::shownHandles)
            fun isStartVisibleAfter(action: Int, y: Int): Boolean {
                screen.frame {
                    val event = event(action, line.right, y, InputDevice.SOURCE_TOUCHSCREEN)
                    end.dispatchTouchEvent(event)
                    event.recycle()
                }
                return screen.onScreen(start::isShown)
            }
            assertTrue(isStartVisibleAfter(MotionEvent.ACTION_DOWN, line.bottom))
            assertFalse(isStartVisibleAfter(MotionEvent.ACTION_MOVE, below.bottom))
            assertTrue(isStartVisibleAfter(MotionEvent.ACTION_UP, below.bottom))
        }
    }

    /** Android refuses to pass on that much text, with and without its formatting. */
    @Test
    fun aTextThatIsTooLongLeavesTheClipboardAlone() {
        val view = viewInWindow("One")
        TestScreen(view).use { screen ->
            screen.waitForFocus()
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

    /** A view around the others that notes what a selection asks of the window. */
    private class Surroundings(context: Context) : FrameLayout(context) {
        val backCallbacks = mutableListOf<Any>()
        private var toolbar: Pair<ActionMode, ActionMode.Callback2>? = null

        fun toolbarFrame(): Rect {
            val (mode, callback) = toolbar!!
            return Rect().also { callback.onGetContentRect(mode, this, it) }
        }

        override fun startActionModeForChild(
            originalView: View,
            callback: ActionMode.Callback,
            type: Int,
        ): ActionMode? {
            val mode = super.startActionModeForChild(originalView, callback, type)
            toolbar = mode!! to callback as ActionMode.Callback2
            return mode
        }

        @TargetApi(Build.VERSION_CODES.TIRAMISU)
        override fun findOnBackInvokedDispatcherForChild(child: View, requester: View) =
            object : OnBackInvokedDispatcher {
                override fun registerOnBackInvokedCallback(
                    priority: Int,
                    callback: OnBackInvokedCallback,
                ) {
                    backCallbacks += callback
                }

                override fun unregisterOnBackInvokedCallback(callback: OnBackInvokedCallback) {
                    backCallbacks -= callback
                }
            }
    }

    private fun TestScreen<*>.copiedText(): CharSequence? {
        waitForFocus()
        return onScreen {
            val clipboard = scrollView.context.getSystemService(ClipboardManager::class.java)
            clipboard.primaryClip?.getItemAt(0)?.text
        }
    }

    /** Returns the handles that have a window, the one at the start of the selection first. */
    private fun shownHandles(): List<SelectionHandle> =
        WindowInspector.getGlobalWindowViews()
            .filterIsInstance<ViewGroup>()
            .flatMap { it.children() }
            .filterIsInstance<SelectionHandle>()

    private fun ViewGroup.children(): List<View> = List(childCount, ::getChildAt)

    /** Returns the texts of the buttons that the toolbar shows, which is a window of its own. */
    private fun toolbarButtons(): List<TextView> {
        fun texts(view: View): List<TextView> =
            when (view) {
                is TextView -> listOf(view).filter { it.isShown && it.text.isNotEmpty() }
                is ViewGroup -> view.children().flatMap(::texts)
                else -> emptyList()
            }
        val windows = WindowInspector.getGlobalWindowViews().filter { "Popup" in it.javaClass.name }
        return windows.filter { it.isAttachedToWindow }.flatMap(::texts)
    }

    /** Commands that an app adds to the toolbar, from which it can take "Share". */
    private class Commands(private val hasShare: Boolean = true) : ActionMode.Callback {
        var mode: ActionMode? = null
        var quotes = 0
        var preparations = 0
        var closings = 0
        var onClose: () -> Unit = {}

        fun click(item: Int): Boolean = mode!!.menu.performIdentifierAction(item, 0)

        override fun onCreateActionMode(mode: ActionMode, menu: Menu): Boolean {
            this.mode = mode
            menu.add(Menu.NONE, QUOTE, Menu.NONE, "Quote")
            if (!hasShare) menu.removeItem(android.R.id.shareText)
            return true
        }

        override fun onPrepareActionMode(mode: ActionMode, menu: Menu): Boolean {
            preparations++
            return false
        }

        override fun onActionItemClicked(mode: ActionMode, item: MenuItem): Boolean {
            if (item.itemId != QUOTE) return false
            quotes++
            return true
        }

        override fun onDestroyActionMode(mode: ActionMode) {
            closings++
            onClose()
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

    private fun MarkdownView.tap(x: Int, y: Int, time: Long = SystemClock.uptimeMillis()) {
        touch(MotionEvent.ACTION_DOWN, x, y, time = time)
        touch(MotionEvent.ACTION_UP, x, y, time = time)
    }

    /** Sends a touch at a point of the view, whose place on the screen the event has too. */
    private fun MarkdownView.touch(
        action: Int,
        x: Int,
        y: Int,
        source: Int = InputDevice.SOURCE_TOUCHSCREEN,
        time: Long = SystemClock.uptimeMillis(),
    ): Boolean {
        val (left, top) = IntArray(2).also(::getLocationOnScreen)
        val event = event(action, listOf(0), listOf(x + left to y + top), source, time)
        event.offsetLocation(-left.toFloat(), -top.toFloat())
        return dispatchTouchEvent(event).also { event.recycle() }
    }

    /** Creates a touch or a movement with the main button of a mouse. */
    private fun event(action: Int, x: Int, y: Int, source: Int): MotionEvent =
        event(action, listOf(0), listOf(x to y), source)

    private fun event(
        action: Int,
        fingers: List<Int>,
        places: List<Pair<Int, Int>>,
        source: Int,
        time: Long = SystemClock.uptimeMillis(),
    ): MotionEvent {
        val pointers = fingers.map { MotionEvent.PointerProperties().apply { id = it } }
        val points = places.map { (left, top) ->
            MotionEvent.PointerCoords().apply {
                x = left.toFloat()
                y = top.toFloat()
            }
        }
        val button =
            when (source) {
                InputDevice.SOURCE_MOUSE -> MotionEvent.BUTTON_PRIMARY
                SECONDARY -> MotionEvent.BUTTON_SECONDARY
                else -> 0
            }
        val device = if (source == SECONDARY) InputDevice.SOURCE_MOUSE else source
        return MotionEvent.obtain(
            time, time, action, fingers.size, pointers.toTypedArray(), points.toTypedArray(), 0,
            button, 1f, 1f, 0, 0, device, 0,
        )
    }

    /** Steps through frames until the main thread finds a condition true. */
    private fun TestScreen<*>.waitFor(condition: () -> Boolean) = frames { !condition() }

    private companion object {
        const val QUOTE = 1

        /** The source of an event that comes from the second button of a mouse. */
        const val SECONDARY = -1

        /** The least room in pixels between two paragraphs. */
        const val LINE_GAP = 12
    }
}
