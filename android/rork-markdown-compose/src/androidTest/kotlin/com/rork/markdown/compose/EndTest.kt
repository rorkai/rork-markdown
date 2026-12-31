package com.rork.markdown.compose

import android.animation.ValueAnimator
import android.view.MotionEvent
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.gestures.ScrollableState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.MotionDurationScale
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.test.filters.LargeTest
import com.rork.markdown.MarkdownDocument
import com.rork.markdown.MarkdownScrollAdjustment
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.junit.After

/**
 * Texts that grow at the end of each scrolling layout of Compose that starts at its top.
 *
 * Most of them wait for glides and take long, so the Nightly workflow runs those marked as a
 * [LargeTest].
 */
internal class EndTest {
    private var rows by mutableStateOf<Rows?>(null)
    private val screen = TestScreen { key(rows) { rows?.Content() } }

    @After
    fun closeWindow() = screen.close()

    /** The texts above it leave the screen meanwhile, and a list then lets go of them. */
    @Test
    fun aReaderAtTheEndFollowsATextThatGrows() = forEachLayout { rows ->
        repeat(3) { rows.addText("A line") }
        val text = rows.addText("A line")
        val pieces = 25
        val places = rows.grow(text, pieces)
        assertTrue(rows.isAtEnd, rows.name)
        val moves = places.zipWithNext { earlier, later -> earlier - later }
        assertTrue(moves.all { it >= 0 }, "${rows.name}: $moves")
        assertTrue(moves.count { it > 0 } > pieces, "${rows.name}: $moves")
    }

    /** The layout gets higher with each line at first, which is no other size that ends the glide. */
    @LargeTest
    @Test
    fun aLayoutThatIsFullForTheFirstTimeGlides() = forEachLayout { rows ->
        rows.wrapsContent = true
        rows.addSpace(400)
        val text = rows.addText("A line")
        val places = rows.grow(text)
        val moves = places.zipWithNext { earlier, later -> earlier - later }.filter { it > 0 }
        assertTrue(rows.isAtEnd, rows.name)
        assertTrue(moves.first() < 10, "${rows.name}: $moves")
    }

    @Test
    fun withoutAnimationsTheReaderIsThereOneFrameLater() = forEachLayout(glides = false) { rows ->
        rows.addSpace(400)
        val text = rows.addText("A line")
        val places = rows.grow(text)
        val moves = places.zipWithNext { earlier, later -> earlier - later }.filter { it != 0 }
        assertTrue(rows.isAtEnd, rows.name)
        assertTrue(moves.size in 1..PIECES, "${rows.name}: $moves")
        assertTrue(moves.all { it > 0 }, "${rows.name}: $moves")
    }

    @LargeTest
    @Test
    fun aReaderWhomTheAppTakesToTheEndFollowsATextThatGrowsMeanwhile() = forEachLayout { rows ->
        repeat(3) { rows.addSpace(400) }
        val text = rows.addText("A line")
        rows.scrollBy(-100_000f)
        rows.grow(text) { if (it == 1) rows.glideToEnd() }
        assertTrue(rows.isAtEnd, rows.name)
    }

    @LargeTest
    @Test
    fun aReaderWhomTheAppTakesElsewhereStaysThere() = forEachLayout { rows ->
        repeat(3) { rows.addSpace(400) }
        val text = rows.addText("A line")
        rows.scrollBy(100_000f)
        rows.grow(text)
        rows.goToStart()
        rows.grow(text)
        assertTrue(rows.isAtStart, rows.name)
    }

    /** Compose shows such a header at the same place while the list scrolls under it. */
    @LargeTest
    @Test
    fun aReaderWhoScrollsUpUnderAStickyHeaderStaysThere() = forEachLayout(lists = true) { rows ->
        rows.hasHeader = true
        rows.addSpace(300)
        val text = rows.addText("A line")
        rows.grow(text, pieces = 3)
        assertTrue(rows.isAtEnd, rows.name)
        rows.scrollBy(-10f)
        val places = rows.grow(text, pieces = 3)
        assertEquals(1, places.toSet().size, "${rows.name}: $places")
    }

    /** It keeps its end by itself, and the state does not tell that before the content is higher. */
    @LargeTest
    @Test
    fun aColumnThatStartsAtItsEndStaysThere() = forEachLayout(lists = false) { rows ->
        rows.isReversed = true
        rows.addSpace(400)
        val text = rows.addText("A line")
        val places = rows.grow(text)
        assertEquals(setOf(0), places.toSet(), "${rows.name}: $places")
    }

    @LargeTest
    @Test
    fun aFingerThatScrolledHoldsTheContentUntilItLifts() = forEachLayout { rows ->
        rows.addSpace(2_000)
        val text = rows.addText("A line")
        rows.scrollBy(100_000f)
        screen.drag(from = 300f, by = -300f)
        val places = rows.grow(text)
        assertEquals(1, places.toSet().size, "${rows.name}: $places")
        screen.touch(MotionEvent.ACTION_UP, FINGER, 0f)
        rows.rest()
        assertTrue(rows.isAtEnd, rows.name)
    }

    @LargeTest
    @Test
    fun aFingerThatScrollsUpDuringAGlideEndsIt() = forEachLayout { rows ->
        rows.addSpace(2_000)
        val text = rows.addText("A line")
        rows.scrollBy(100_000f)
        rows.grow(text, pieces = 12) {
            if (it == 24) screen.drag(from = 300f, by = 300f)
            if (it == 34) screen.touch(MotionEvent.ACTION_CANCEL, FINGER, 0f)
        }
        val places = rows.grow(text)
        assertEquals(1, places.toSet().size, "${rows.name}: $places")
        assertTrue(!rows.isAtEnd, rows.name)
    }

    @LargeTest
    @Test
    fun aFingerOnTheTextHoldsTheContent() = forEachLayout { rows ->
        rows.addSpace(400)
        val text = rows.addText("A line")
        rows.grow(text)
        val view = screen.views.single()
        screen.onScreen { view.setOnLongClickListener { true } }
        screen.touchStartOf(view, MotionEvent.ACTION_DOWN)
        val places = rows.grow(text, pieces = 3)
        assertEquals(1, places.toSet().size, "${rows.name}: $places")
        screen.touchStartOf(view, MotionEvent.ACTION_CANCEL)
        rows.rest()
        assertTrue(rows.isAtEnd, rows.name)
    }

    /**
     * The app shows it in the same composable, or in another one that takes the place of the first.
     *
     * A list keeps its place by the row above the text.
     */
    @LargeTest
    @Test
    fun aReaderOfAnotherTextDoesNotGoToItsEnd() = forEachLayout { rows ->
        for (hasKeys in listOf(false, true)) {
            rows.hasKeys = hasKeys
            rows.addSpace(300)
            val text = rows.addText("A line")
            rows.grow(text, pieces = 6)
            assertTrue(rows.isAtEnd, "${rows.name}, $hasKeys")
            rows.replaceLast("Other words\n\n".repeat(80))
            assertTrue(!rows.isAtEnd, "${rows.name}, $hasKeys")
            rows.clear()
        }
    }

    @LargeTest
    @Test
    fun anotherRowInPlaceOfTheFirstOneIsNoScroll() = forEachLayout { rows ->
        rows.hasKeys = true
        rows.addSpace(400)
        val text = rows.addText("A line")
        rows.grow(text)
        rows.replaceFirst(401)
        rows.grow(text)
        assertTrue(rows.isAtEnd, rows.name)
    }

    @Test
    fun aReaderAtTheEndIsThereAgainAtAnotherSize() = forEachLayout { rows ->
        rows.addSpace(400)
        val text = rows.addText("A line")
        rows.grow(text)
        for (height in listOf(300.dp, 500.dp)) {
            screen.onScreen { rows.height = height }
            rows.rest()
            assertTrue(rows.isAtEnd, "${rows.name} at $height")
        }
    }

    @Test
    fun aReaderAtTheEndIsThereAgainAfterATurn() = forEachLayout { rows ->
        rows.addSpace(400)
        val text = rows.addText("A line")
        rows.grow(text)
        screen.turn { rows.height = 300.dp }
        rows.rest()
        assertTrue(rows.isAtEnd, rows.name)
        rows.grow(text)
        assertTrue(rows.isAtEnd, rows.name)
    }

    @LargeTest
    @Test
    fun aStateThatTheAppKeepsStillFollowsTheEndAfterATurn() = forEachLayout { rows ->
        rows.keepState()
        rows.addSpace(400)
        val text = rows.addText("A line")
        rows.grow(text)
        screen.turn { rows.height = 300.dp }
        rows.rest()
        assertTrue(rows.isAtEnd, rows.name)
    }

    @LargeTest
    @Test
    fun anAppCanFollowTheEndItself() = forEachLayout { rows ->
        rows.scrollAdjustment = MarkdownScrollAdjustment.SCROLL_POSITION
        rows.addSpace(400)
        val text = rows.addText("A line")
        val places = rows.grow(text)
        assertEquals(1, places.toSet().size, "${rows.name}: $places")
    }

    @LargeTest
    @Test
    fun anAppCanTakeTheStateAwayDuringAGlide() = forEachLayout { rows ->
        rows.addSpace(400)
        val text = rows.addText("A line")
        rows.grow(text, pieces = 12) { if (it == 24) rows.passesState = false }
        assertTrue(!rows.isAtEnd, rows.name)
    }

    /**
     * Runs a test with an empty layout of each kind.
     *
     * The first window of a process takes over whether Android shows animations, so the test turns
     * them on or off only after that.
     *
     * @param lists Whether the test runs in a list or in a column, or `null` for both.
     */
    private fun forEachLayout(
        glides: Boolean = true,
        lists: Boolean? = null,
        test: (Rows) -> Unit,
    ) {
        val wereOn = ValueAnimator.areAnimatorsEnabled()
        setAnimations(glides)
        try {
            for (isList in listOfNotNull(lists).ifEmpty { listOf(false, true) }) {
                val rows = Rows(isList)
                screen.onScreen { this.rows = rows }
                screen.waitUntil("${rows.name} does not show.") { rows.isShown }
                test(rows)
            }
        } finally {
            setAnimations(wereOn)
        }
    }

    private fun setAnimations(areOn: Boolean) = screen.onScreen {
        ValueAnimator::class.java
            .getMethod("setDurationScale", Float::class.java)
            .invoke(null, if (areOn) 1f else 0f)
    }

    /** Lets a finger scroll the layout by a distance, which then rests. */
    private fun TestScreen.drag(from: Float, by: Float) {
        touch(MotionEvent.ACTION_DOWN, FINGER, from)
        for (step in 1..DRAG_STEPS) {
            touch(MotionEvent.ACTION_MOVE, FINGER, from + by * step / DRAG_STEPS)
        }
    }

    /** Texts and spaces below each other in a scrolling layout. */
    private inner class Rows(private val isList: Boolean) {
        val name = if (isList) "A list" else "A column"
        private val rows = mutableStateListOf<Any>()
        var height by mutableStateOf(500.dp)

        /** Whether the layout is only as high as its content, up to the [height]. */
        var wrapsContent by mutableStateOf(false)

        /** Whether another text gets another composable. */
        var hasKeys by mutableStateOf(false)

        /** Whether a header stays at the top of the list, which is as high as some lines. */
        var hasHeader by mutableStateOf(false)

        /** Whether the column starts at its end. */
        var isReversed by mutableStateOf(false)

        /** Whether the texts get the state of the layout. */
        var passesState by mutableStateOf(true)
        var scrollAdjustment by mutableStateOf(MarkdownScrollAdjustment.AUTOMATIC)
        private lateinit var state: ScrollableState
        private lateinit var scope: CoroutineScope

        /** The state that lives longer than the window, or `null` for one that Compose keeps. */
        private var keptState by mutableStateOf<ScrollableState?>(null)
        var isShown = false
            private set

        val isAtEnd: Boolean
            get() = screen.onScreen { !state.canScrollForward }

        val isAtStart: Boolean
            get() = screen.onScreen { !state.canScrollBackward }

        /**
         * Shows the layout in a parent whose size is fixed, like the window of most apps.
         *
         * Compose then lays out while the window draws, and not before that.
         */
        @Composable
        fun Content() {
            Box(Modifier.fillMaxSize(), propagateMinConstraints = true) { Box { Layout() } }
        }

        @OptIn(ExperimentalFoundationApi::class)
        @Composable
        private fun Layout() {
            val list = keptState as? LazyListState ?: rememberLazyListState()
            val column = keptState as? ScrollState ?: rememberScrollState()
            state = if (isList) list else column
            scope = rememberCoroutineScope()
            isShown = true
            val modifier =
                Modifier.fillMaxWidth().heightIn(if (wrapsContent) 0.dp else height, height)
            if (isList) {
                LazyColumn(modifier, list, PaddingValues(bottom = 20.dp)) {
                    if (hasHeader) stickyHeader { Spacer(Modifier.fillMaxWidth().height(100.dp)) }
                    items(rows, key = if (hasKeys) System::identityHashCode else null) { Row(it) }
                }
            } else {
                Column(modifier.verticalScroll(column, reverseScrolling = isReversed)) {
                    for (row in rows) if (hasKeys) key(row) { Row(row) } else Row(row)
                }
            }
        }

        @Composable
        private fun Row(row: Any) {
            when (row) {
                is MarkdownDocument ->
                    Markdown(
                        document = row,
                        scrollState = state.takeIf { passesState },
                        scrollAdjustment = scrollAdjustment,
                    )
                is Dp -> Spacer(Modifier.fillMaxWidth().height(row))
            }
        }

        fun keepState() = screen.onScreen {
            keptState = if (isList) LazyListState() else ScrollState(0)
        }

        fun addText(text: String): MarkdownDocument =
            screen.onScreen { MarkdownDocument(text).also(rows::add) }.also { rest() }

        fun replaceFirst(height: Int) {
            screen.onScreen { rows[0] = height.dp }
            showFrames()
        }

        fun replaceLast(text: String) {
            screen.onScreen { rows[rows.lastIndex] = MarkdownDocument(text) }
            rest()
        }

        fun clear() {
            screen.onScreen(rows::clear)
            showFrames()
        }

        fun addSpace(height: Int) {
            screen.onScreen { rows += height.dp }
            showFrames()
        }

        fun scrollBy(distance: Float) {
            repeat(2) {
                screen.onScreen { state.dispatchRawDelta(distance) }
                showFrames()
            }
        }

        fun goToStart() {
            screen.onScreen {
                when (val state = state) {
                    is LazyListState -> state.requestScrollToItem(0)
                    else -> state.dispatchRawDelta(-100_000f)
                }
            }
        }

        fun glideToEnd() {
            scope.launch {
                withContext(FullSpeed) {
                    when (val state = state) {
                        is LazyListState -> state.animateScrollToItem(rows.lastIndex)
                        is ScrollState -> state.animateScrollTo(state.maxValue)
                    }
                }
            }
        }

        /** Returns where the content is, as a frame showed it. */
        private fun place(): Int? =
            when (val state = state) {
                is LazyListState ->
                    state.layoutInfo.run {
                        visibleItemsInfo.find { it.index == totalItemsCount - 1 }?.offset
                    }
                is ScrollState -> -state.value
                else -> null
            }

        /**
         * Adds paragraphs to a text, and returns where the content was in each frame until nothing moves
         * any more.
         */
        fun grow(
            text: MarkdownDocument,
            pieces: Int = PIECES,
            check: (Int) -> Unit = {},
        ): List<Int> {
            val places = ArrayList<Int>()
            var frame = 0
            var restingFrames = 0
            screen.waitUntil("$name never comes to rest.") {
                place()?.let(places::add)
                val piece = frame / INTERVAL
                if (frame % INTERVAL == 0 && piece < pieces) text.append("\n\n$piece words in a line")
                check(frame++)
                val isMoving = places.takeLast(2).toSet().size > 1
                restingFrames = if (isMoving || piece < pieces) 0 else restingFrames + 1
                rests(restingFrames)
            }
            return places
        }

        /** Waits until the window shows a change that starts no glide. */
        private fun showFrames() {
            var frames = 0
            screen.waitUntil("$name does not show.") { ++frames >= FRAMES_FOR_CHANGE }
        }

        fun rest() {
            var latest: Int? = null
            var same = 0
            screen.waitUntil("$name never comes to rest.") {
                val next = place()
                same = if (next == latest) same + 1 else 0
                latest = next
                rests(same)
            }
        }

        /**
         * Returns whether nothing moves any more after some frames without a move.
         *
         * A glide begins so slowly that several frames show no move. At the end, it is over.
         */
        private fun rests(frames: Int): Boolean =
            frames >= if (state.canScrollForward) STILL_FRAMES else STILL_FRAMES_AT_END
    }

    private object FullSpeed : MotionDurationScale {
        override val scaleFactor = 1f
    }

    private companion object {
        const val PIECES = 5

        /** The frames between two paragraphs. */
        const val INTERVAL = 3
        const val FRAMES_FOR_CHANGE = 4
        const val STILL_FRAMES = 40
        const val STILL_FRAMES_AT_END = 10
        const val DRAG_STEPS = 6

        /** Where the finger is from the left edge, in pixels. */
        const val FINGER = 200f
    }
}
