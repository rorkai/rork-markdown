package com.rork.markdown

import android.graphics.Bitmap
import android.graphics.Color
import android.os.Build
import android.os.SystemClock
import android.view.ContextMenu
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.view.ViewGroup
import android.widget.FrameLayout
import androidx.test.platform.app.InstrumentationRegistry
import com.rork.markdown.drawing.DocumentPlaces.Card
import kotlin.math.abs
import kotlin.math.min
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotEquals
import kotlin.test.assertTrue
import org.junit.Assume.assumeTrue

/** Scrolls tables that are wider than the text around them with a finger. */
internal class TableCardsTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext
    private var time = SystemClock.uptimeMillis()
    private var downTime = time

    /**
     * The steps of a slow finger are shorter than what a scrolling view waits for. Those of a fast
     * one are longer in both directions, so a scrolling view that looked first would take them.
     */
    @Test
    fun aDragSidewaysScrollsTheTableAndOneUpwardsThePage() {
        val slop = ViewConfiguration.get(context).scaledTouchSlop
        for ((hasRows, steps) in listOf(false to 10, true to 10, false to 3, true to 3)) {
            val view = viewOf(TABLE + "\n\nText".repeat(60))
            val screen =
                TestScreen<ViewGroup> { if (hasRows) it.listViewOf(view) else it.scrollViewOf(view) }
            screen.use {
                fun top() = IntArray(2).also(view::getLocationInWindow).last()
                val top = screen.onScreen(::top)
                screen.drag(-9f * slop, -7f * slop, steps)
                screen.rest()
                val offset = screen.onScreen { view.offset() }
                assertTrue(offset > 0)
                assertEquals(top, screen.onScreen(::top))

                screen.drag(-7f * slop, -9f * slop, steps)
                screen.rest()
                assertTrue(screen.onScreen(::top) < top)
                assertEquals(offset, screen.onScreen { view.offset() })
            }
        }
    }

    @Test
    fun theTableFollowsTheFingerFromItsFirstStep() {
        val slop = ViewConfiguration.get(context).scaledTouchSlop
        val view = viewOf(TABLE)
        TestScreen(view).use { screen ->
            screen.frame {
                screen.send(MotionEvent.ACTION_DOWN, 500f, 40f)
                screen.send(MotionEvent.ACTION_MOVE, 380f, 40f)
                assertEquals(120 - slop, view.offset())
            }
            screen.touch(MotionEvent.ACTION_MOVE, 370f, 40f)
            assertEquals(130 - slop, screen.onScreen { view.offset() })
        }
    }

    /** The first step is too short for the scrolling view, so the view also gets the next ones. */
    @Test
    fun aFingerThatFirstMovesUpwardsNeverScrollsTheTable() {
        val slop = ViewConfiguration.get(context).scaledTouchSlop
        val view = viewOf(TABLE)
        TestScreen(view).use { screen ->
            screen.frame {
                screen.send(MotionEvent.ACTION_DOWN, 500f, 100f)
                for (step in 1..5) {
                    val x = 500f - step * 0.8f * slop
                    screen.send(MotionEvent.ACTION_MOVE, x, 100f - 0.9f * slop)
                }
            }
            assertEquals(0, screen.onScreen { view.offset() })
        }
    }

    @Test
    fun aTableThatGrowsKeepsWhatTheReaderSees() {
        for ((table, direction) in listOf(TABLE to 1, ARABIC_TABLE to -1)) {
            val view = viewOf(table)
            val workers = TestWorkers()
            onMainThread { view.document!!.withWorkers(workers) }
            TestScreen(view).use { screen ->
                screen.drag(-200f * direction, 0f)
                screen.rest()
                val offset = screen.onScreen { view.offset() }
                val range = screen.onScreen { view.card().offsets }
                assertTrue(offset * direction > 0)
                val seen = screen.onScreen { view.picture().rowsOf(view.card()) }

                screen.frame { view.document!!.append("| | | | | | ${"A long last cell ".repeat(3)}") }
                screen.frames { workers.runJob() }
                screen.onScreen {
                    assertNotEquals(range, view.card().offsets)
                    assertEquals(offset, view.offset())
                    val now = view.picture()
                    assertTrue(seen.sameAs(Bitmap.createBitmap(now, 0, 0, seen.width, seen.height)))
                }
            }
        }
    }

    @Test
    fun aDragGoesOnWithTheSameTextWhenAColumnBesideItGetsWider() {
        for ((table, direction) in listOf(TABLE to 1, ARABIC_TABLE to -1)) {
            val view = viewOf(table)
            val workers = TestWorkers()
            onMainThread { view.document!!.withWorkers(workers) }
            TestScreen(view).use { screen ->
                screen.touch(MotionEvent.ACTION_DOWN, 360f, 40f)
                screen.touch(MotionEvent.ACTION_MOVE, 360f - 300 * direction, 40f)
                val offset = screen.onScreen { view.offset() }
                val growth = screen.widenFirstColumn(view, workers)
                assertEquals(offset + growth * direction, screen.onScreen { view.offset() })

                screen.touch(MotionEvent.ACTION_MOVE, 360f - 310 * direction, 40f)
                val moved = screen.onScreen { view.offset() }
                assertEquals(offset + (growth + 10) * direction, moved)
            }
        }
    }

    /** The speed of the finger alone decides how far a fling goes, so two flings go equally far. */
    @Test
    fun aFlingGoesOnWithTheSameTextWhenAColumnBesideItGetsWider() {
        for ((table, direction) in listOf(TABLE to 1, ARABIC_TABLE to -1)) {
            fun end(grows: Boolean): Int {
                val view = viewOf(table)
                val workers = TestWorkers()
                onMainThread { view.document!!.withWorkers(workers) }
                TestScreen(view).use { screen ->
                    screen.drag(-200f * direction, 0f, steps = 40)
                    screen.rest()
                    screen.frame { screen.sendDrag(-60f * direction, 0f, steps = 4) }
                    val growth = if (grows) screen.widenFirstColumn(view, workers) else 0
                    screen.rest()
                    return screen.onScreen { view.offset() } - growth * direction
                }
            }
            assertEquals(end(grows = false), end(grows = true))
        }
    }

    /** One slow frame can end a fling, so what follows the lift of the finger shares its frame. */
    @Test
    fun aFlingGoesOnAndATouchStopsIt() {
        val view = viewOf(TABLE)
        TestScreen(view).use { screen ->
            var lifted = 0
            screen.frame {
                screen.sendDrag(-60f, 0f, steps = 3)
                lifted = view.offset()
            }
            screen.rest()
            assertTrue(screen.onScreen { view.offset() } > lifted)

            screen.frame {
                screen.sendDrag(-60f, 0f, steps = 3)
                screen.send(MotionEvent.ACTION_DOWN, 300f, 40f)
                lifted = view.offset()
            }
            screen.frames { it < 5 }
            assertEquals(lifted, screen.onScreen { view.offset() })
            screen.touch(MotionEvent.ACTION_UP, 300f, 40f)

            repeat(10) { screen.drag(-400f, 0f, steps = 3) }
            screen.rest()
            screen.onScreen { assertEquals(view.card().offsets.last, view.offset()) }
        }
    }

    @Test
    fun aTouchThatStopsTheTableCanScrollThePageButIsNoClick() {
        var clicks = 0
        val view = viewOf(TABLE + "\n\nText".repeat(60))
        onMainThread { view.setOnClickListener { clicks++ } }
        TestScreen(view).use { screen ->
            screen.frame {
                screen.sendDrag(-60f, 0f, steps = 3)
                screen.sendDrag(0f, 0f)
            }
            screen.rest()
            assertEquals(0, clicks)

            screen.frame {
                screen.sendDrag(-60f, 0f, steps = 3)
                screen.sendDrag(0f, -200f)
            }
            assertTrue(screen.onScreen { screen.scrollView.scrollY } > 0)
        }
    }

    @Test
    fun aTouchOnATableThatWentAwayScrollsThePage() {
        val text = TABLE + "\n\nText".repeat(60)
        val view = viewOf(text)
        TestScreen(view).use { screen ->
            screen.frame {
                screen.send(MotionEvent.ACTION_DOWN, 360f, 240f)
                view.document = MarkdownDocument(text)
            }
            for (y in listOf(160f, 80f, 10f)) screen.touch(MotionEvent.ACTION_MOVE, 360f, y)
            assertTrue(screen.onScreen { screen.scrollView.scrollY } > 0)
        }
    }

    @Test
    fun aFlingEndsWithItsDocument() {
        val view = viewOf(TABLE)
        TestScreen(view).use { screen ->
            screen.frame {
                screen.sendDrag(-60f, 0f, steps = 3)
                view.document = MarkdownDocument(TABLE)
            }
            screen.frames { it < 5 }
            assertEquals(0, screen.onScreen { view.offset() })
        }
    }

    /** The blocks of a text that starts over have the same ids as those of the text before. */
    @Test
    fun onlyATextThatStartsOverForgetsWhereItsTableIs() {
        val view = viewOf("")
        val text = "$TABLE\n- [ ] Pack"
        TestScreen(view).use { screen ->
            val document = screen.onScreen { view.document!! }
            screen.frame { text.chunked(7).forEach(document::append) }
            screen.drag(-200f, 0f)
            screen.rest()
            val offset = screen.onScreen { view.offset() }
            assertTrue(offset > 0)
            val changes =
                listOf<() -> Unit>(
                    { document.text += " and leave" },
                    { document.finish() },
                    { document.text = document.text.replace("[ ]", "[x]") },
                    { document.append(" soon") },
                    { document.finish() },
                    { document.text = document.text.replace("[x]", "[ ]") },
                    { document.text += " or later" },
                )
            for (change in changes) {
                screen.frame(change)
                assertEquals(offset, screen.onScreen { view.offset() })
            }

            val id = screen.onScreen { view.card().id }
            screen.frame {
                screen.sendDrag(-60f, 0f, steps = 3)
                document.text = TABLE.replace("Rapid", "Night")
            }
            screen.frames { it < 5 }
            assertEquals(id to 0, screen.onScreen { view.card().id to view.offset() })
        }
    }

    /** The finger rests until the view looks pressed, which would be a long press on a slow device. */
    @Test
    fun onlyATouchThatDoesNotScrollIsAClick() {
        var clicks = 0
        val view = viewOf(TABLE)
        onMainThread {
            view.isTextSelectable = false
            view.setOnClickListener { clicks++ }
        }
        TestScreen(view).use { screen ->
            screen.touch(MotionEvent.ACTION_DOWN, 500f, 40f)
            screen.frames { !view.isPressed }
            screen.touch(MotionEvent.ACTION_MOVE, 300f, 40f)
            assertFalse(screen.onScreen(view::isPressed))
            screen.touch(MotionEvent.ACTION_UP, 300f, 40f)
            screen.rest()
            screen.drag(0f, -100f, steps = 1)
            screen.rest()
            assertEquals(0, clicks)

            screen.drag(0f, 0f)
            screen.rest()
            assertEquals(1, clicks)
        }
    }

    /**
     * The page moves by more than a finger can during a tap, as when text follows below.
     *
     * The finger rests until the page moved, which would be a long press on a slow device.
     */
    @Test
    fun aFingerThatStaysTapsAndDragsAlsoWhenThePageMoves() {
        for (scale in listOf(1f, 0.5f)) {
            var clicks = 0
            val view = viewOf(TABLE + "\n\nText".repeat(60))
            onMainThread {
                view.isTextSelectable = false
                view.setOnClickListener { clicks++ }
                view.pivotX = 0f
                view.pivotY = 0f
                view.scaleX = scale
                view.scaleY = scale
            }
            TestScreen(view).use { screen ->
                fun scrollPage() = screen.frame { screen.scrollView.scrollBy(0, 40) }
                fun touch(action: Int, x: Float, y: Float) = screen.touch(action, x * scale, y * scale)

                touch(MotionEvent.ACTION_DOWN, 360f, 150f)
                scrollPage()
                touch(MotionEvent.ACTION_MOVE, 360f, 150f)
                touch(MotionEvent.ACTION_UP, 360f, 150f)
                screen.rest()
                assertEquals(1, clicks, "$scale")

                touch(MotionEvent.ACTION_DOWN, 360f, 100f)
                scrollPage()
                for (x in listOf(340f, 300f, 260f)) touch(MotionEvent.ACTION_MOVE, x, 100f)
                assertTrue(screen.onScreen { view.offset() } > 0, "$scale")
            }
        }
    }

    @Test
    fun theNextViewOfADocumentShowsTheTableAtItsPlace() {
        val view = viewOf(TABLE)
        TestScreen(view).use { screen ->
            screen.drag(-200f, 0f)
            screen.rest()
            val offset = screen.onScreen { view.offset() }
            val next = viewOf("")
            screen.onScreen { next.document = view.document }
            screen.show(width = 500) { it.scrollViewOf(next) }
            assertEquals(offset, screen.onScreen { next.offset() })
        }
    }

    /**
     * The scroll bar lies on the last pixels of the card, so the pictures leave these out. The long
     * table is higher than the largest bitmap that a device can stretch. The window has to come to
     * rest while the finger holds the stretch, and after a finger that took its stretch back.
     */
    @Test
    fun aDragPastTheEndStretchesTheTableUntilTheFingerLetsGo() = withAnimations {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.S)
        val longTable = TABLE.trimEnd() + "\n| Local | 7 | 19:10 | 20:02 | 21 | Yes |".repeat(400)
        for ((table, direction) in listOf(TABLE to 1, ARABIC_TABLE to -1, longTable to 1)) {
            val view = viewOf(table)
            TestScreen(view).use { screen ->
                screen.rest()
                val height = min(screen.onScreen { view.card() }.frame.bottom.toInt() - 60, 900)
                fun picture() =
                    screen.pictureOf(screen.scrollView).let {
                        Bitmap.createBitmap(it, 0, 0, it.width, height)
                    }
                repeat(4) { screen.drag(-700f * direction, 0f) }
                screen.rest()
                val end = screen.onScreen { view.offset() }
                val unstretched = picture()

                screen.frame {
                    screen.send(MotionEvent.ACTION_DOWN, 360f, 40f)
                    for (x in listOf(260f, 160f)) {
                        screen.send(MotionEvent.ACTION_MOVE, 360f + (x - 360f) * direction, 40f)
                    }
                }
                screen.rest()
                assertFalse(unstretched.sameAs(picture()))
                assertEquals(end, screen.onScreen { view.offset() })
                screen.touch(MotionEvent.ACTION_UP, 160f, 40f)
                screen.rest()
                assertTrue(unstretched.sameAs(picture()))

                screen.frame {
                    screen.send(MotionEvent.ACTION_DOWN, 360f, 40f)
                    for (x in listOf(260f, 460f)) {
                        screen.send(MotionEvent.ACTION_MOVE, 360f + (x - 360f) * direction, 40f)
                    }
                }
                screen.touch(MotionEvent.ACTION_UP, 460f, 40f)
                screen.rest()
                assertNotEquals(end, screen.onScreen { view.offset() })
            }
        }
    }

    /** The click comes while the table springs back, and its menu takes the rest of the touch. */
    @Test
    fun aRightClickLetsAStretchedTableGo() = withAnimations {
        val view = viewOf(TABLE)
        var menu: ContextMenu? = null
        onMainThread {
            view.setOnCreateContextMenuListener { opened, _, _ ->
                opened.add("Open")
                menu = opened
            }
        }
        TestScreen(view).use { screen ->
            fun picture() =
                screen.pictureOf(screen.scrollView).let { Bitmap.createBitmap(it, 0, 0, it.width, 200) }
            repeat(4) { screen.drag(-700f, 0f) }
            screen.rest()
            val unstretched = picture()
            screen.frame {
                screen.send(MotionEvent.ACTION_DOWN, 360f, 40f)
                for (x in listOf(260f, 160f)) screen.send(MotionEvent.ACTION_MOVE, x, 40f)
                screen.send(MotionEvent.ACTION_UP, 160f, 40f)
                val click = rightClick(160f, 40f)
                view.dispatchTouchEvent(click)
                click.recycle()
            }
            screen.onScreen { menu!!.close() }
            screen.rest()
            assertTrue(unstretched.sameAs(picture()))
        }
    }

    /**
     * The highlight is higher than the letters, so each column that it covers shows its color. The
     * word is in a row without a color of its own.
     */
    @Test
    fun theHighlightStretchesWithTheTable() = withAnimations {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.S)
        val view = viewOf(TABLE)
        TestScreen(view).use { screen ->
            fun highlight(): List<Int> {
                val picture = screen.pictureOf(screen.scrollView)
                val rows = 0 until min(picture.height, 400)
                return (0 until picture.width).filter { x ->
                    rows.any { y -> picture.getPixel(x, y) == Color.YELLOW }
                }
            }
            repeat(4) { screen.drag(-700f, 0f) }
            screen.rest()
            val row = 75 * view.resources.displayMetrics.density
            repeat(2) {
                screen.frame {
                    screen.send(MotionEvent.ACTION_DOWN, 600f, row)
                    screen.send(MotionEvent.ACTION_UP, 600f, row)
                }
            }
            screen.rest()
            val unstretched = highlight()
            assertTrue(unstretched.isNotEmpty())
            screen.frame {
                screen.send(MotionEvent.ACTION_DOWN, 360f, 40f)
                for (x in listOf(260f, 160f)) screen.send(MotionEvent.ACTION_MOVE, x, 40f)
            }
            screen.rest()
            assertNotEquals(unstretched, highlight())
        }
    }

    /** A software layer cannot stretch, and a stretch that never ends would take every later tap. */
    @Test
    fun aDragPastTheEndLeavesTapsToAViewWithASoftwareLayer() = withAnimations {
        var clicks = 0
        val view = viewOf(TABLE)
        onMainThread {
            view.setLayerType(View.LAYER_TYPE_SOFTWARE, null)
            view.setOnClickListener { clicks++ }
        }
        TestScreen(view).use { screen ->
            repeat(5) { screen.drag(-700f, 0f) }
            screen.rest()
            screen.drag(0f, 0f)
            screen.rest()
            assertEquals(1, clicks)
        }
    }

    @Test
    fun aViewAroundTheTextCanTakeADragPastTheEnd() {
        val slop = ViewConfiguration.get(context).scaledTouchSlop
        for (direction in listOf(1, -1)) {
            val view = viewOf(TABLE)
            var isTaken = false
            val screen =
                TestScreen<ViewGroup> {
                    object : FrameLayout(it) {
                        private var start = 0f

                        override fun onInterceptTouchEvent(event: MotionEvent): Boolean {
                            if (event.actionMasked == MotionEvent.ACTION_DOWN) start = event.x
                            isTaken = abs(event.x - start) > slop
                            return isTaken
                        }
                    }.apply { addView(it.scrollViewOf(view)) }
                }
            screen.use {
                screen.frame {
                    screen.send(MotionEvent.ACTION_DOWN, 360f, 40f)
                    for (step in 1..3) {
                        val x = 360f + 2f * step * slop * direction
                        screen.send(MotionEvent.ACTION_MOVE, x, 40f)
                    }
                }
                assertEquals(direction == 1, isTaken)
                assertEquals(direction == 1, screen.onScreen { view.offset() } == 0)
            }
        }
    }

    /** The bar lies at the bottom of a table, and below a formula where the text leaves the room. */
    @Test
    fun aCardThatMovesShowsAScrollBarForAMoment() {
        val sum = "x + ".repeat(60)
        val texts = listOf(TABLE to false, "$$\n$sum\n$$" to true, "A \$\\sqrt{$sum}\$" to true)
        for ((text, isBelow) in texts) {
            val view = viewOf(text)
            onMainThread { view.scrollBarDefaultDelayBeforeFade = 600_000 }
            TestScreen(view).use { screen ->
                screen.rest()
                val frame = screen.onScreen { view.card() }.frame
                screen.frame {
                    screen.send(MotionEvent.ACTION_DOWN, 500f, frame.centerY())
                    screen.send(MotionEvent.ACTION_MOVE, 300f, frame.centerY())
                }
                val withBar = screen.pictureOf(view)
                screen.frame {
                    view.scrollBarDefaultDelayBeforeFade = 0
                    view.scrollBarFadeDuration = 0
                    view.invalidate()
                }
                screen.rest()
                val withoutBar = screen.pictureOf(view)
                val changed = (0 until view.height).filter { y ->
                    (0 until view.width).any { withBar.getPixel(it, y) != withoutBar.getPixel(it, y) }
                }
                val size = view.scrollBarSize
                val bottom = frame.bottom.toInt() + if (isBelow) size else 0
                val end = min(bottom, view.height)
                assertEquals((end - size until end).toList(), changed, text)
            }
        }
    }

    @Test
    fun aWheelScrollsTheTableUntilItsEnd() {
        val view = viewOf(TABLE)
        TestScreen(view).use { screen ->
            fun turn(steps: Float, axis: Int, keys: Int = 0): Boolean {
                val event = wheelEvent(steps, axis, keys)
                return screen.onScreen { view.dispatchGenericMotionEvent(event) }
            }
            assertFalse(turn(-1f, MotionEvent.AXIS_HSCROLL))
            assertFalse(turn(-1f, MotionEvent.AXIS_VSCROLL))
            assertTrue(turn(1f, MotionEvent.AXIS_HSCROLL))
            val offset = screen.onScreen { view.offset() }
            assertTrue(offset > 0)
            assertTrue(turn(-1f, MotionEvent.AXIS_VSCROLL, KeyEvent.META_SHIFT_ON))
            assertEquals(2 * offset, screen.onScreen { view.offset() })
            assertTrue(turn(100f, MotionEvent.AXIS_HSCROLL, KeyEvent.META_SHIFT_ON))
            assertFalse(turn(1f, MotionEvent.AXIS_HSCROLL))
            screen.onScreen { assertEquals(view.card().offsets.last, view.offset()) }
        }
    }

    /** The color of the lines lets the background through, so it is darker where two overlap. */
    @Test
    fun theLinesOfATableNeverOverlap() = onMainThread {
        val table = "| | |\n| - | - |\n| | |\n| | |"
        val inAnItem = "- Item\n\n" + table.prependIndent("  ")
        for (text in listOf(table, inAnItem, table.prependIndent("> "))) {
            val view = brightView()
            view.document = MarkdownDocument(text).apply { finish() }
            val picture = view.layoutAt().picture()
            val places = view.document!!.core.places(0, view.height)
            val card = places.cards.single().frame
            val (left, right) = card.left.toInt() - 1 to card.right.toInt() + 1
            val border = picture.getPixel((left + right) / 2, card.top.toInt() - 1)
            val firstRow = places.fragments.first { it.card != null && it.top > card.top }
            val colors = (firstRow.top until view.height).flatMap { y ->
                (left until right).map { x -> picture.getPixel(x, y) }
            }
            assertNotEquals(Color.WHITE, border)
            assertEquals(border, colors.minBy(Color::red))
        }
    }

    private fun rightClick(left: Float, top: Float): MotionEvent {
        val pointer = MotionEvent.PointerProperties().apply {
            id = 0
            toolType = MotionEvent.TOOL_TYPE_MOUSE
        }
        val place = MotionEvent.PointerCoords().apply {
            x = left
            y = top
        }
        val now = SystemClock.uptimeMillis()
        return MotionEvent.obtain(
            now, now, MotionEvent.ACTION_DOWN, 1, arrayOf(pointer), arrayOf(place), 0,
            MotionEvent.BUTTON_SECONDARY, 1f, 1f, 0, 0, InputDevice.SOURCE_MOUSE, 0,
        )
    }

    /** Creates a turn of a wheel over the first row of the table. */
    private fun wheelEvent(steps: Float, axis: Int, keys: Int): MotionEvent {
        val pointer = MotionEvent.PointerProperties().apply { toolType = MotionEvent.TOOL_TYPE_MOUSE }
        val place = MotionEvent.PointerCoords().apply {
            x = 300f
            y = 40f
            setAxisValue(axis, steps)
        }
        val now = SystemClock.uptimeMillis()
        val (pointers, places) = arrayOf(pointer) to arrayOf(place)
        return MotionEvent.obtain(
            now, now, MotionEvent.ACTION_SCROLL, 1, pointers, places, keys, 0, 1f, 1f, 0, 0,
            InputDevice.SOURCE_MOUSE, 0,
        )
    }

    private fun viewOf(text: String): MarkdownView {
        lateinit var view: MarkdownView
        onMainThread { view = brightView().apply { document = MarkdownDocument(text) } }
        return view
    }

    /** Appends a row with a long first cell, and returns how many pixels wider the table gets. */
    private fun TestScreen<*>.widenFirstColumn(view: MarkdownView, workers: TestWorkers): Int {
        fun reach() = onScreen { view.card().offsets.run { last - first } }
        val before = reach()
        frame { view.document!!.append("| ${"A long first cell ".repeat(2)} |") }
        frames { workers.runJob() }
        return (reach() - before).also { assertTrue(it > 0) }
    }

    private fun MarkdownView.card(): Card = document!!.core.places(0, height).cards.first()

    private fun MarkdownView.offset(): Int = offset(card())

    /** Returns the rows of a table that a picture shows, without the last one. */
    private fun Bitmap.rowsOf(card: Card): Bitmap =
        Bitmap.createBitmap(this, 0, 0, width, (card.frame.bottom - 60).toInt())

    /**
     * Moves a finger from the first row of the table by a distance, all of it before the next frame.
     *
     * A long press waits for the time on the clock, so a slow device could start one in a drag that
     * takes several frames.
     */
    private fun TestScreen<*>.drag(right: Float, down: Float, steps: Int = 10) = frame {
        sendDrag(right, down, steps)
    }

    private fun TestScreen<*>.sendDrag(right: Float, down: Float, steps: Int = 10) {
        val (left, top) = 360f - right / 2 to 40f + abs(down)
        send(MotionEvent.ACTION_DOWN, left, top)
        for (step in 1..steps) {
            val part = step.toFloat() / steps
            send(MotionEvent.ACTION_MOVE, left + right * part, top + down * part)
        }
        send(MotionEvent.ACTION_UP, left + right, top + down)
    }

    /** Touches the screen, and returns after the frame that shows what changed. */
    private fun TestScreen<*>.touch(action: Int, x: Float, y: Float) = frame { send(action, x, y) }

    /** Sends a touch 10 ms after the touch before, however long the frames of the test take. */
    private fun TestScreen<*>.send(action: Int, x: Float, y: Float) {
        time += 10
        if (action == MotionEvent.ACTION_DOWN) downTime = time
        val event = MotionEvent.obtain(downTime, time, action, x, y, 0)
        scrollView.dispatchTouchEvent(event)
        event.recycle()
    }

    private companion object {
        val TABLE =
            """
            | Train | Platform | Leaves Kyoto | Arrives in Osaka | Stops | What to know |
            | --- | --- | --- | --- | --- | --- |
            | Rapid | 5 | 17:05 | 17:34 | 6 | It is full after work. |
            | Local | 7 | 19:10 | 20:02 | 21 | It runs until midnight. |

            """.trimIndent()

        val ARABIC_TABLE =
            """
            | القطار | الرصيف | المغادرة من الجيزة | الوصول إلى القاهرة | المحطات | ملاحظات |
            | --- | --- | --- | --- | --- | --- |
            | السريع | 5 | 17:05 | 17:34 | 6 | يزدحم بعد العمل. |
            | المحلي | 7 | 19:10 | 20:02 | 21 | يعمل حتى منتصف الليل. |

            """.trimIndent()
    }
}
