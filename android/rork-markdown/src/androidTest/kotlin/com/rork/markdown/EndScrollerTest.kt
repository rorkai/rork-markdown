package com.rork.markdown

import android.content.Context
import android.os.Build
import android.os.SystemClock
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.BaseAdapter
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.ScrollView
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import androidx.test.platform.app.InstrumentationRegistry
import com.rork.markdown.frames.ScrollAnchor
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import org.junit.Assume.assumeTrue

/** Shows texts that grow at the end of each kind of scrolling view. */
internal class EndScrollerTest {
    private val workers = TestWorkers()

    @Test
    fun aReaderAtTheEndFollowsATextThatGrows() = forEachKind(Kind.entries) { rows, screen ->
        val text = rows.addText(numbers(1))
        val pieces = 25
        val places = rows.grow(text, pieces)
        assertTrue(rows.isAtEnd, "${rows.kind}")
        val moves = places.zipWithNext { earlier, later -> earlier - later }
        assertTrue(moves.all { it >= 0 }, "${rows.kind}: $moves")
        assertTrue(moves.sum() > TestScreen.SCREEN_HEIGHT, "${rows.kind}: $moves")
        assertTrue(moves.count { it > 0 } > pieces, "${rows.kind}: $moves")
    }

    @Test
    fun withoutAnimationsTheReaderIsThereInEachFrame() = forEachKind(Kind.entries, glides = false) { rows, screen ->
        val text = rows.addText(numbers(1))
        screen.afterDrawing = { assertTrue(rows.isAtEndNow, "${rows.kind}") }
        val places = rows.grow(text)
        screen.afterDrawing = {}
        assertTrue(places.last() < 0, "${rows.kind}: $places")
    }

    @Test
    fun withoutAnimationsANewRowShowsItsEndInItsFirstFrame() = forEachKind(LISTS, glides = false) { rows, screen ->
        rows.addText("A line")
        rows.add(TestScreen.SCREEN_HEIGHT - 300)
        val text = screen.onScreen { MarkdownDocument("1\n\n2\n\n3\n\n4").withWorkers(workers) }
        screen.afterDrawing = { assertTrue(rows.isAtEndNow, "${rows.kind}") }
        rows.add(text)
        screen.afterDrawing = {}
    }

    @Test
    fun aReaderAboveTheEndStays() = forEachKind(WITH_REVERSED) { rows, screen ->
        val text = rows.addText(numberedText(2))
        screen.frame { rows.scrollBy(if (rows.kind.startsAtEnd) -200 else 200) }
        val places = rows.grow(text, pieces = 3)
        assertEquals(1, places.toSet().size, "${rows.kind}: $places")
    }

    @Test
    fun aReaderWhomTheAppTakesToTheEndFollowsATextThatGrowsMeanwhile() = forEachKind(WITH_REVERSED) { rows, screen ->
        val text = rows.addTextBelowOthers()
        rows.grow(text, pieces = 9, interval = 8) { if (it == 1) rows.glideToEnd() }
        assertTrue(rows.isAtEnd, "${rows.kind}")
    }

    @Test
    fun rowsAboveCanTakeOtherHeightsMeanwhile() = forEachKind { rows, screen ->
        val above = rows.addText(numbers(1))
        rows.add(300)
        val view = screen.onScreen { rows.shownViews.last() }
        val text = rows.addTextBelowOthers()
        screen.frame { rows.scrollBy(200) }
        rows.grow(text, interval = 8) {
            if (it == 1) rows.glideToEnd()
            if (it == 4) above.append("\n\nMore words\n\nMore words")
            if (it == 4) view.minimumHeight = 500
        }
        assertTrue(rows.isAtEnd, "${rows.kind}")
    }

    /** It is content of the app like a row of its own, as `docs/TextEngine.md` describes. */
    @Test
    fun aViewInTheTextThatGetsHigherKeepsTheEndUntilATouch() = forEachKind { rows, screen ->
        val text = rows.addText(numbers(1))
        val view = screen.onScreen { text.shownBy!! }
        screen.onScreen { view.codeBlockRenderers = listOf(TestBoxes) }
        rows.grow(text)
        screen.frame { text.append("\n\n```box\n```\n\nA line below") }
        rows.grow(text, pieces = 1)
        val box = screen.onScreen { view.getChildAt(0) }
        screen.frame { box.minimumHeight = 300 }
        screen.rest()
        assertTrue(rows.isAtEnd, "${rows.kind}")
        screen.onScreen { for (action in 0..1) rows.touch(action) }
        val place = screen.onScreen { rows.topOf(text) }
        screen.frame { box.minimumHeight = 500 }
        screen.rest()
        assertEquals(500, screen.onScreen { box.height }, "${rows.kind}")
        assertFalse(rows.isAtEnd, "${rows.kind}")
        assertEquals(place, screen.onScreen { rows.topOf(text) }, "${rows.kind}")
    }

    @Test
    fun aReaderWhomTheAppTakesElsewhereStaysThere() = forEachKind { rows, screen ->
        val text = rows.addTextBelowOthers()
        rows.grow(text) { if (it == 1) rows.glideBy(300) }
        assertEquals(300, screen.onScreen { -rows.topOfFirst() }, "${rows.kind}")
    }

    @Test
    fun aFingerOnTheTextHoldsTheContent() = forEachKind(WITH_REVERSED) { rows, screen ->
        val text = rows.addText(numbers(1))
        rows.grow(text)
        screen.onScreen {
            text.shownBy!!.setOnLongClickListener { true }
            rows.touch(MotionEvent.ACTION_DOWN)
        }
        val places = rows.grow(text, pieces = 3)
        assertEquals(1, places.toSet().size, "${rows.kind}: $places")
        screen.onScreen { rows.touch(MotionEvent.ACTION_UP) }
        screen.rest()
        assertTrue(rows.isAtEnd, "${rows.kind}")
    }

    @Test
    fun theLastOfTwoFingersLetsTheContentGo() = forEachKind { rows, screen ->
        val earlier = rows.addText("A line")
        val text = rows.addText("A line")
        rows.grow(text, pieces = 9)
        val (first, second) = screen.onScreen { earlier.shownBy!! to text.shownBy!! }
        screen.onScreen {
            for (view in listOf(first, second)) view.setOnLongClickListener { true }
            first.touch(MotionEvent.ACTION_DOWN)
            second.touch(MotionEvent.ACTION_DOWN)
            first.touch(MotionEvent.ACTION_UP)
        }
        val places = rows.grow(text, pieces = 3)
        assertEquals(1, places.toSet().size, "${rows.kind}: $places")
        screen.onScreen { second.touch(MotionEvent.ACTION_UP) }
        screen.rest()
        assertTrue(rows.isAtEnd, "${rows.kind}")
    }

    /** The key with Shift goes to a link, and the other one scrolls because no link is near. */
    @Test
    fun aKeyThatGoesUpEndsTheFollowing() = withoutTouch {
        val shiftTab = KeyEvent.KEYCODE_TAB to KeyEvent.META_SHIFT_ON
        for ((key, meta) in listOf(shiftTab, KeyEvent.KEYCODE_DPAD_UP to 0)) {
            forEachKind { rows, screen ->
                val text = rows.addText("[One](/1)\n\n[Two](/2)\n\n${numberedText(5)}")
                screen.onScreen { text.shownBy!!.requestFocus(View.FOCUS_BACKWARD) }
                rows.grow(text, pieces = 1)
                while (!rows.isAtEnd) screen.frame { rows.scrollBy(TestScreen.SCREEN_HEIGHT / 2) }
                rows.grow(text, pieces = 3)
                assertTrue(rows.isAtEnd, "${rows.kind}, before the key")
                screen.pressUp(key, meta)
                rows.assertStaysWhile(text)
            }
        }
    }

    /**
     * Android counts a place behind the padding of a `ScrollView` as in sight, so the view brings the
     * link from there itself.
     */
    @Test
    fun aKeyThatShowsALinkBehindThePaddingEndsTheFollowing() = withoutTouch {
        forEachKind { rows, screen ->
            if (rows.kind != Kind.SCROLL_VIEW) return@forEachKind
            screen.frame { screen.scrollView.setPadding(0, 300, 0, 0) }
            val text = rows.addText("[One](/1)\n\n[Two](/2)")
            screen.onScreen { text.shownBy!!.requestFocus(View.FOCUS_BACKWARD) }
            while (screen.onScreen { rows.topOfFirst() } == 0) rows.grow(text, pieces = 1)
            assertTrue(screen.onScreen { rows.topOfFirst() } > -300)
            screen.pressUp(KeyEvent.KEYCODE_TAB, KeyEvent.META_SHIFT_ON)
            assertEquals(0, screen.onScreen { rows.topOfFirst() })
            rows.assertStaysWhile(text)
        }
    }

    @Test
    fun aScrollUpEndsTheGlideInItsFrame() = forEachKind { rows, screen ->
        val text = rows.addText(numbers(1))
        rows.grow(text)
        val places = ArrayList<Int>()
        screen.frames { step ->
            if (step == 10) assertTrue(screen.isGliding, "${rows.kind}: $places")
            text.append("\n\nMore words")
            while (workers.runJob()) Unit
            if (step == 10) rows.scrollBy(-TestScreen.SCREEN_HEIGHT / 4)
            places += rows.topOf(text)
            step < 20
        }
        val moves = places.zipWithNext { earlier, later -> earlier - later }
        assertTrue(moves.take(9).sum() > 0, "${rows.kind}: $moves")
        assertTrue(moves[9] < 0, "${rows.kind}: $moves")
        assertTrue(moves.drop(10).all { it == 0 }, "${rows.kind}: $moves")
    }

    /** A page waits for a later text once other content fills it, and a list for any text after a new row. */
    @Test
    fun otherContentMovesTheReaderOnlyAfterATextGrew() = forEachKind(WITH_REVERSED) { rows, screen ->
        val text = rows.addText(numbers(1))
        rows.add(TestScreen.SCREEN_HEIGHT - 300)
        assertFalse(rows.isAtEnd, "${rows.kind}")
        val place = screen.onScreen { rows.topOf(text) }
        rows.add(100)
        assertEquals(place, screen.onScreen { rows.topOf(text) }, "${rows.kind}")

        rows.grow(text, pieces = 1)
        if (rows.kind == Kind.SCROLL_VIEW) {
            val later = rows.addText(numbers(1))
            assertEquals(place, screen.onScreen { rows.topOf(text) }, "${rows.kind}")
            rows.grow(later, pieces = 1)
        }
        assertTrue(rows.isAtEnd, "${rows.kind}")
        rows.add(100)
        rows.add(100)
        assertTrue(rows.isAtEnd, "${rows.kind}")
    }

    /** A picture that loads gets higher, for example. The wait begins again with a touch. */
    @Test
    fun aViewThatGetsHigherLeavesTheReaderAtTheTop() = forEachKind { rows, screen ->
        rows.addText("A line")
        val text = rows.addText(numbers(1))
        rows.add(100)
        screen.onScreen {
            rows.touch(MotionEvent.ACTION_DOWN)
            rows.touch(MotionEvent.ACTION_UP)
        }
        val place = screen.onScreen { rows.topOf(text) }
        screen.frame { rows.shownViews.last().minimumHeight = TestScreen.SCREEN_HEIGHT }
        screen.rest()
        rows.grow(text, pieces = 1)
        assertFalse(rows.isAtEnd, "${rows.kind}")
        assertEquals(place, screen.onScreen { rows.topOf(text) }, "${rows.kind}")

        screen.onScreen(rows::glideToEnd)
        screen.rest()
        assertTrue(rows.isAtEnd, "${rows.kind}")
        rows.grow(text, pieces = 1)
        assertTrue(rows.isAtEnd, "${rows.kind}")
    }

    @Test
    fun aTextThatGrowsAsTheAppScrollsToTheEndIsFollowed() = forEachKind { rows, screen ->
        rows.add(100)
        val text = rows.addText("A line")
        screen.frame { rows.shownViews.last().minimumHeight = TestScreen.SCREEN_HEIGHT - 50 }
        screen.rest()
        assertFalse(rows.isAtEnd, "${rows.kind}")
        screen.frame {
            rows.scrollBy(5_000)
            text.append("\n\n" + numbers(1))
        }
        screen.onScreen { while (workers.runJob()) Unit }
        screen.rest()
        assertTrue(rows.isAtEnd, "${rows.kind}")
    }

    @Test
    fun theFirstTextOfAnEmptyDocumentLeavesTheReaderAtTheTop() = forEachKind { rows, screen ->
        val text = rows.addText("")
        screen.frame { text.append((1..20).joinToString("\n\n", transform = ::numbers)) }
        screen.rest()
        rows.grow(text, pieces = 1)
        assertFalse(rows.isAtEnd, "${rows.kind}")
        assertEquals(0, screen.onScreen { rows.topOf(text) }, "${rows.kind}")
    }

    @Test
    fun aTouchEndsTheFollowingOfOtherContent() = forEachKind { rows, screen ->
        val text = rows.addText(numbers(1))
        rows.grow(text)
        screen.onScreen {
            rows.touch(MotionEvent.ACTION_DOWN)
            rows.touch(MotionEvent.ACTION_UP)
        }
        rows.add(100)
        assertFalse(rows.isAtEnd, "${rows.kind}")
    }

    @Test
    fun aRowWithAFinishedTextDoesNotMoveTheReader() = forEachKind(WITH_REVERSED) { rows, screen ->
        val text = rows.addText(numbers(1))
        rows.add(TestScreen.SCREEN_HEIGHT - screen.onScreen { text.shownBy!!.height })
        val place = screen.onScreen { rows.topOf(text) }
        val finished = screen.onScreen { MarkdownDocument(numbers(2)).apply { finish() } }
        rows.add(finished)
        assertEquals(place, screen.onScreen { rows.topOf(text) }, "${rows.kind}")
    }

    @Test
    fun selectedTextStays() = forEachKind(WITH_REVERSED) { rows, screen ->
        val text = rows.addText(numbers(1))
        rows.grow(text)
        screen.frame { text.shownBy!!.textSelection.selectAll() }
        val places = rows.grow(text, pieces = 3)
        assertEquals(1, places.toSet().size, "${rows.kind}: $places")
    }

    @Test
    fun aReaderAtTheEndIsThereAgainAtAnotherSize() = forEachKind(WITH_REVERSED) { rows, screen ->
        val text = rows.addText(numbers(1))
        rows.grow(text)
        for ((width, height) in listOf(VIEW_WIDTH to 600, VIEW_WIDTH / 2 to 600, VIEW_WIDTH to 1_000)) {
            screen.afterDrawing = {
                assertTrue(rows.isAtEndNow, "${rows.kind}: $width, $height")
                assertFalse(text.shownBy!!.showsEstimate(), "${rows.kind}: $width, $height")
            }
            screen.frame { screen.setSize(width, height) }
            screen.onScreen { while (workers.runJob()) Unit }
            screen.rest()
            screen.afterDrawing = {}
        }
    }

    @Test
    fun aReaderAtTheEndIsThereAgainAfterATurn() = forEachKind(WITH_REVERSED) { rows, screen ->
        val text = rows.addText(numbers(1))
        rows.grow(text)
        for (width in listOf(VIEW_WIDTH / 2, VIEW_WIDTH)) {
            screen.afterDrawing = { assertTrue(rows.isAtEndNow, "${rows.kind}: $width") }
            screen.turn(width, rows::create)
            screen.onScreen { while (workers.runJob()) Unit }
            screen.rest()
            screen.afterDrawing = {}
        }
    }

    @Test
    fun aTextThatFitTheScreenShowsItsStartAfterATurn() = forEachKind { rows, screen ->
        val text = screen.onScreen { MarkdownDocument(numbers(1)).withWorkers(workers) }
        screen.onScreen(text::finish)
        rows.add(text)
        screen.turn(VIEW_WIDTH / 4, rows::create)
        screen.onScreen { while (workers.runJob()) Unit }
        screen.rest()
        assertFalse(rows.isAtEnd, "${rows.kind}")
        assertEquals(0, screen.onScreen { rows.topOf(text) }, "${rows.kind}")
    }

    @Test
    fun aGlideAndAFadeAskForFewerFramesTogether() {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.VANILLA_ICE_CREAM)
        forEachKind { rows, screen ->
            val text = rows.addText(numbers(1))
            val view = screen.onScreen { text.shownBy!! }
            screen.onScreen { view.contentTransition = MarkdownContentTransition.FADE_IN }
            rows.grow(text) {
                if (it < 40) return@grow
                assertEquals(60f, view.requestedFrameRate, "${rows.kind}: $it")
                assertEquals(60f, screen.scrollView.requestedFrameRate, "${rows.kind}: $it")
            }
            screen.rest()
            screen.onScreen {
                assertTrue(view.requestedFrameRate.isNaN(), "${rows.kind}")
                assertTrue(screen.scrollView.requestedFrameRate.isNaN(), "${rows.kind}")
            }
        }
    }

    @Test
    fun anAppCanFollowTheEndItself() = forEachKind { rows, screen ->
        val text = rows.addText(numbers(1))
        val scrollAdjustment = MarkdownScrollAdjustment.SCROLL_POSITION
        screen.onScreen { text.shownBy!!.scrollAdjustment = scrollAdjustment }
        val places = rows.grow(text)
        assertEquals(1, places.toSet().size, "${rows.kind}: $places")
    }

    /** Such a list keeps its lower edge, so the text goes up by its lines. */
    @Test
    fun anAppThatFollowsTheEndSeesTheMovesOfAListFromItsEnd() {
        val kinds = listOf(Kind.RECYCLER_VIEW_FROM_END, Kind.REVERSED_RECYCLER_VIEW)
        forEachKind(kinds = kinds) { rows, screen ->
            val text = rows.addText(numbers(2))
            val scrollAdjustment = MarkdownScrollAdjustment.SCROLL_POSITION
            screen.onScreen { text.shownBy!!.scrollAdjustment = scrollAdjustment }
            val pieces = 3
            val moves = rows.grow(text, pieces).zipWithNext { earlier, later -> earlier - later }
            assertEquals(pieces, moves.count { it != 0 }, "${rows.kind}: $moves")
            assertTrue(rows.isAtEnd, "${rows.kind}")
        }
    }

    @Test
    fun anAppCanTakeOverDuringAGlide() = forEachKind { rows, screen ->
        val text = rows.addText(numbers(1))
        rows.grow(text)
        val places = ArrayList<Int>()
        screen.frames { step ->
            if (step < 5) text.append("\n\nMore words")
            while (workers.runJob()) Unit
            if (step == 10) {
                assertTrue(screen.isGliding, "${rows.kind}: $places")
                text.shownBy!!.scrollAdjustment = MarkdownScrollAdjustment.SCROLL_POSITION
            }
            places += rows.topOf(text)
            step < 20
        }
        assertEquals(1, places.drop(10).toSet().size, "${rows.kind}: $places")
        assertFalse(rows.isAtEnd, "${rows.kind}")
    }

    @Test
    fun anAppCanBringBackThePlaceAfterATurnItself() = forEachKind { rows, screen ->
        rows.addText(numberedText(20))
        screen.frame { rows.scrollBy(600) }
        rows.scrollAdjustment = MarkdownScrollAdjustment.NEVER
        screen.turn(VIEW_WIDTH, rows::create)
        screen.onScreen { while (workers.runJob()) Unit }
        screen.rest()
        assertEquals(0, screen.onScreen { rows.topOfFirst() }, "${rows.kind}")
    }

    @Test
    fun aTouchEndsWhenTheAppTakesOver() = forEachKind { rows, screen ->
        val text = rows.addText(numbers(1))
        rows.grow(text)
        screen.onScreen {
            val view = text.shownBy!!
            rows.touch(MotionEvent.ACTION_DOWN)
            view.scrollAdjustment = MarkdownScrollAdjustment.SCROLL_POSITION
            rows.touch(MotionEvent.ACTION_UP)
            view.scrollAdjustment = MarkdownScrollAdjustment.AUTOMATIC
        }
        rows.grow(text, pieces = 3)
        assertTrue(rows.isAtEnd, "${rows.kind}")
    }

    @Test
    fun aScrollListenerCanCloseTheText() = forEachKind { rows, screen ->
        val text = rows.addText(numbers(1))
        rows.grow(text)
        var isClosed = false
        screen.onScreen {
            screen.scrollView.setOnScrollChangeListener { _, _, _, _, _ ->
                text.close()
                isClosed = true
            }
        }
        screen.frames { step ->
            if (step == 0) text.append("\n\nMore words")
            while (workers.runJob()) Unit
            !isClosed
        }
        screen.rest()
    }

    /**
     * Runs a test with an empty scrolling view of each kind.
     *
     * The first window of a process takes over whether Android shows animations, so the test turns
     * them on or off only after that.
     *
     * @param kinds The kinds that the test is for. A list from its end differs from the others only in
     *   how it shows new text.
     */
    private fun forEachKind(
        kinds: List<Kind> = FROM_TOP,
        glides: Boolean = true,
        test: (Rows, TestScreen<ViewGroup>) -> Unit,
    ) {
        for (kind in kinds) {
            val rows = Rows(kind)
            TestScreen<ViewGroup> { rows.create(it) }.use { screen ->
                rows.screen = screen
                withAnimations(glides) { test(rows, screen) }
            }
        }
    }

    private enum class Kind(val startsAtEnd: Boolean = false) {
        SCROLL_VIEW,
        RECYCLER_VIEW,
        RECYCLER_VIEW_FROM_END(startsAtEnd = true),
        REVERSED_RECYCLER_VIEW(startsAtEnd = true),
        LIST_VIEW,
        LIST_VIEW_FROM_END(startsAtEnd = true),
    }

    /** Documents and views of the app below each other. */
    private inner class Rows(val kind: Kind) {
        lateinit var screen: TestScreen<ViewGroup>
        private lateinit var view: ViewGroup

        /** A document for each text, and a height for each other view. */
        private val rows = ArrayList<Any>()

        /** Whether the first row that a list counts is the lowest one. */
        private val isReversed = kind == Kind.REVERSED_RECYCLER_VIEW

        /** Returns the place of a row in the list, which is its own inverse. */
        private fun positionOf(row: Int): Int = if (isReversed) rows.lastIndex - row else row

        /** What the views of new rows get. */
        var scrollAdjustment = MarkdownScrollAdjustment.AUTOMATIC

        /** The views of the app that rows showed so far. */
        val shownViews = ArrayList<View>()
        val isAtEnd: Boolean
            get() = screen.onScreen { isAtEndNow }

        /** Whether the screen shows the end, for a question on the main thread. */
        val isAtEndNow: Boolean
            get() = !ScrollAnchor.canScroll(view, 1)

        fun create(context: Context): ViewGroup {
            view =
                when (kind) {
                    Kind.SCROLL_VIEW ->
                        context.scrollViewOf(*rows.map { viewOf(context, it) }.toTypedArray())
                    Kind.LIST_VIEW,
                    Kind.LIST_VIEW_FROM_END ->
                        ListView(context).also {
                            it.isStackFromBottom = kind == Kind.LIST_VIEW_FROM_END
                            it.adapter = ListRows()
                        }
                    Kind.RECYCLER_VIEW,
                    Kind.RECYCLER_VIEW_FROM_END,
                    Kind.REVERSED_RECYCLER_VIEW ->
                        RecyclerView(context).also {
                            it.layoutManager =
                                LinearLayoutManager(context).apply {
                                    stackFromEnd = kind == Kind.RECYCLER_VIEW_FROM_END
                                    reverseLayout = isReversed
                                }
                            it.adapter = RecyclerRows()
                        }
                }
            return view
        }

        /** Adds a row with an open text, and returns once it shows. */
        fun addText(text: String): MarkdownDocument {
            val document =
                screen.onScreen { MarkdownDocument(text).withWorkers(workers) }
            add(document)
            return document
        }

        /**
         * Adds views that are higher than the screen together and a row with an open text below them, and
         * takes the reader to the top.
         *
         * No text is between them. Its height is an estimate at first, and a `ListView` that scrolls to
         * a row stops for good when one on the way gets higher.
         */
        fun addTextBelowOthers(): MarkdownDocument {
            repeat(3) { add(800) }
            val text = addText("A line")
            screen.frame { scrollBy(-5_000) }
            return text
        }

        /** Adds a row below the others, and returns after its first frame. */
        fun add(row: Any) {
            screen.frame {
                rows += row
                when (val view = view) {
                    is ScrollView -> {
                        val content = view.getChildAt(0) as LinearLayout
                        content.addView(viewOf(content.context, row), MATCH_PARENT, WRAP_CONTENT)
                    }
                    is RecyclerView -> view.adapter!!.notifyItemInserted(positionOf(rows.lastIndex))
                    is ListView -> (view.adapter as BaseAdapter).notifyDataSetChanged()
                }
            }
            screen.rest()
        }

        fun topOf(text: MarkdownDocument): Int = text.shownBy!!.topIn(view)

        fun touch(action: Int) = view.touch(action)

        fun scrollBy(distance: Int) {
            when (val view = view) {
                is ListView -> view.scrollListBy(distance)
                else -> view.scrollBy(0, distance)
            }
        }

        /** Starts a scroll to the last row, as an app does that shows a new one. */
        fun glideToEnd() {
            when (val view = view) {
                is ScrollView -> view.smoothScrollTo(0, view.getChildAt(0).height)
                is RecyclerView -> view.smoothScrollToPosition(positionOf(rows.lastIndex))
                is ListView -> view.smoothScrollToPosition(rows.lastIndex)
            }
        }

        /** Starts such a scroll by a distance. */
        fun glideBy(distance: Int) {
            when (val view = view) {
                is ScrollView -> view.smoothScrollBy(0, distance)
                is RecyclerView -> view.smoothScrollBy(0, distance)
                is ListView -> view.smoothScrollBy(distance, 200)
            }
        }

        /** Returns where the first row is in the scrolling view, if a layout shows it. */
        fun topOfFirst(): Int =
            (view as? ScrollView)?.let { -it.scrollY }
                ?: (0 until view.childCount).minOf { view.getChildAt(it).top }

        /**
         * Adds paragraphs to a text, and returns where its top was in each frame until nothing moves any
         * more.
         *
         * @param interval How many frames after each other the paragraphs come.
         */
        fun grow(
            text: MarkdownDocument,
            pieces: Int = PIECES,
            interval: Int = 3,
            check: (Int) -> Unit = {},
        ): List<Int> {
            val places = ArrayList<Int>()
            var restingFrames = 0
            screen.frames { step ->
                val piece = step / interval
                if (step % interval == 0 && piece < pieces) text.append("\n\n$piece words in a line")
                while (workers.runJob()) Unit
                if (piece < pieces) check(step)
                text.shownBy?.let { places += it.topIn(view) }
                val isMoving = screen.isGliding || places.takeLast(2).toSet().size > 1
                restingFrames = if (isMoving || piece < pieces) 0 else restingFrames + 1
                restingFrames < 10
            }
            return places
        }

        private fun viewOf(context: Context, row: Any): View =
            when (row) {
                is MarkdownDocument ->
                    MarkdownView(context).also {
                        it.scrollAdjustment = scrollAdjustment
                        it.document = row
                    }
                else ->
                    View(context).also {
                        it.minimumHeight = row as Int
                        shownViews += it
                    }
            }

        private inner class RecyclerRows : RecyclerView.Adapter<Row>() {
            override fun getItemCount(): Int = rows.size

            override fun getItemViewType(position: Int): Int = positionOf(position)

            override fun onCreateViewHolder(parent: ViewGroup, type: Int): Row {
                val view = viewOf(parent.context, rows[type])
                view.layoutParams = RecyclerView.LayoutParams(MATCH_PARENT, WRAP_CONTENT)
                return Row(view)
            }

            override fun onBindViewHolder(row: Row, position: Int) = Unit
        }

        private inner class ListRows : BaseAdapter() {
            override fun getCount(): Int = rows.size

            override fun getItem(position: Int): Any = rows[position]

            override fun getItemId(position: Int): Long = position.toLong()

            override fun getItemViewType(position: Int): Int = IGNORE_ITEM_VIEW_TYPE

            override fun getView(position: Int, row: View?, parent: ViewGroup): View =
                viewOf(parent.context, rows[position])
        }
    }

    /** Checks that a reader who left the end stays where they are while a text grows. */
    private fun Rows.assertStaysWhile(text: MarkdownDocument) {
        val places = grow(text, pieces = 3)
        assertFalse(isAtEnd, "$kind")
        assertEquals(1, places.toSet().size, "$kind: $places")
    }

    /** Presses a key that goes up, and returns once nothing moves any more. */
    private fun TestScreen<ViewGroup>.pressUp(key: Int, meta: Int) {
        onScreen {
            val event = KeyEvent(0, 0, KeyEvent.ACTION_DOWN, key, 0, meta)
            assertTrue(scrollView.dispatchKeyEvent(event))
        }
        rest()
    }

    /** Runs a test on a device whose reader uses a keyboard. */
    private fun withoutTouch(test: () -> Unit) {
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        instrumentation.setInTouchMode(false)
        try {
            test()
        } finally {
            instrumentation.setInTouchMode(true)
        }
    }

    /** Touches the middle of a view. */
    private fun View.touch(action: Int) {
        val time = SystemClock.uptimeMillis()
        val event = MotionEvent.obtain(time, time, action, width / 2f, height / 2f, 0)
        dispatchTouchEvent(event)
        event.recycle()
    }

    private class Row(view: View) : RecyclerView.ViewHolder(view)

    private companion object {
        /** The kinds that show their first row at first, and new text only below that. */
        val FROM_TOP = Kind.entries.filterNot(Kind::startsAtEnd)

        /** The kinds that have rows. */
        val LISTS = Kind.entries - Kind.SCROLL_VIEW

        /** The same with one kind of list from its end, because each kind takes a window of its own. */
        val WITH_REVERSED = FROM_TOP + Kind.REVERSED_RECYCLER_VIEW

        /** So many paragraphs that they do not fit on the screen. */
        const val PIECES = 15
    }
}
