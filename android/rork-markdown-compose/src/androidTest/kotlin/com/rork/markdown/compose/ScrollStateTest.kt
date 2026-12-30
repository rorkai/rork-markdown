package com.rork.markdown.compose

import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.drawable.BitmapDrawable
import android.util.Size
import android.view.MotionEvent
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.gestures.ScrollableState
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.MotionDurationScale
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.unit.dp
import androidx.test.platform.app.InstrumentationRegistry
import com.rork.markdown.MarkdownDocument
import com.rork.markdown.MarkdownImage
import com.rork.markdown.MarkdownImageLoader
import com.rork.markdown.MarkdownImageTarget
import kotlin.math.roundToInt
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.junit.After

/**
 * The line of the reader in the scrolling layouts of Compose.
 *
 * Each paragraph of the texts starts with a mark in a color of its own, and the tests look for the
 * marks in what the device drew.
 */
internal class ScrollStateTest {
    /** The texts that the window shows, which stays open for the whole test. */
    private var reader by mutableStateOf<Reader?>(null)
    private val screen = TestScreen { key(reader) { reader?.Content() } }

    @After
    fun closeWindow() = screen.close()

    @Test
    fun anUnknownTextThatGetsItsExactHeightsMovesNothing() = forEachLayout { layout ->
        val reader = Reader(layout, textOf(120))
        reader.show {
            reader.rest()
            val start = reader.marks()
            val frames =
                reader.framesOf { reader.jump(0, 14_000) }
                    .dropWhile { it.isEmpty() || it.keys.any(start::contains) }
            assertTrue(frames.isNotEmpty(), "$layout shows no marks.")
            assertEquals(setOf(frames.first()), frames.toSet(), "$layout")
        }
    }

    @Test
    fun anImageThatLoadsAboveTheReaderMovesNothing() = forEachLayout { layout ->
        val reader = Reader(layout, textOf(3) + LATE_IMAGE + textOf(60))
        reader.show {
            reader.rest()
            reader.passLateImage()
            reader.assertStill(reader.marks(), reader::loadImage)
        }
    }

    @Test
    fun imagesThatChangeInOppositeWaysMoveNothing() = forEachLayout { layout ->
        val reader = Reader(layout, LATE_IMAGE + textOf(6) + LOWER_IMAGE + textOf(60))
        reader.show { screen ->
            reader.rest()
            screen.onScreen { reader.state.dispatchRawDelta(880f) }
            reader.rest()
            val height = screen.views.single().height
            reader.assertStill(reader.marks()) {
                reader.loadImage(90)
                reader.loadImage(-90, LOWER)
            }
            assertEquals(height, screen.views.single().height)
        }
    }

    @Test
    fun anImageThatLoadsInTheItemAboveMovesNothing() = forEachLayout { layout ->
        val reader = Reader(layout, textOf(1) + LATE_IMAGE, textOf(60, 1))
        reader.show { screen ->
            reader.rest()
            reader.moveToTop(1)
            assertEquals(2, screen.views.size, "$layout")
            reader.assertStill(reader.marks(), reader::loadImage)
        }
    }

    @Test
    fun anImageThatLoadsAboveMovesNothingAtTheEndOfTheContent() = forEachLayout { layout ->
        val reader = Reader(layout, textOf(20) + LATE_IMAGE + textOf(6))
        reader.show { screen ->
            repeat(2) {
                screen.onScreen { reader.jump(0, 100_000) }
                reader.rest()
            }
            val before = reader.marks()
            reader.assertStill(before, reader::loadImage)
            screen.onScreen { reader.state.dispatchRawDelta(-50f) }
            reader.rest()
            assertEquals(setOf(50), reader.moves(before), "$layout")
        }
    }

    @Test
    fun theTextStaysUnderAFingerWhileAnImageLoadsAbove() = forEachLayout { layout ->
        val reader = Reader(layout, textOf(3) + LATE_IMAGE + textOf(60))
        reader.show { screen ->
            reader.rest()
            reader.passLateImage()
            var y = 1_500f
            screen.touch(MotionEvent.ACTION_DOWN, 500f, y)
            repeat(3) {
                y -= 40
                screen.touch(MotionEvent.ACTION_MOVE, 500f, y)
                reader.frames(2)
            }
            for (step in 1..6) {
                val before = reader.marks()
                if (step == 3) screen.onScreen(reader::loadImage)
                y -= 60
                screen.touch(MotionEvent.ACTION_MOVE, 500f, y)
                reader.frames(3)
                assertEquals(setOf(-60), reader.moves(before), "$layout, step $step")
            }
            screen.touch(MotionEvent.ACTION_CANCEL, 500f, y)
        }
    }

    /** A fling stops in the same way as this scroll, but it depends on settings of the device. */
    @Test
    fun aScrollGoesOnWhileAnImageLoadsAbove() = forEachLayout { layout ->
        val reader = Reader(layout, textOf(3) + LATE_IMAGE + textOf(60))
        reader.show {
            reader.rest()
            reader.passLateImage()
            scrollWhileTheImageLoads(reader)
        }
    }

    /** The image grows by more than what is left below the reader then. */
    @Test
    fun aScrollThatComesNearTheEndGoesOnWhileAnImageLoadsAbove() = forEachLayout { layout ->
        val reader = Reader(layout, textOf(20) + LATE_IMAGE + textOf(6))
        reader.show { screen ->
            repeat(2) {
                screen.onScreen { reader.jump(0, 100_000) }
                reader.rest()
            }
            screen.onScreen { reader.state.dispatchRawDelta(-450f) }
            reader.rest()
            scrollWhileTheImageLoads(reader)
        }
    }

    private fun scrollWhileTheImageLoads(reader: Reader) {
        val before = reader.marks()
        var frames = 0
        screen.onScreen {
            reader.scope.launch {
                reader.state.scroll {
                    repeat(20) {
                        withFrameNanos { frames++ }
                        scrollBy(20f)
                    }
                }
            }
        }
        screen.waitUntil("The scroll does not start.") { frames > 14 }
        screen.onScreen { reader.loadImage() }
        screen.waitUntil("The scroll does not stop.") { !reader.state.isScrollInProgress }
        reader.rest()
        assertEquals(setOf(-400), reader.moves(before))
    }

    /** Such a layout keeps the text below a new height by itself. */
    @Test
    fun aColumnThatScrollsInReverseIsLeftAlone() {
        val reader = Reader(Layout.COLUMN, textOf(1), isReversed = true)
        reader.show { screen ->
            reader.rest()
            reader.append(textOf(6, 1) + LATE_IMAGE + textOf(7, 7))
            reader.rest()
            reader.assertStill(reader.marks(), reader::loadImage)
        }
    }

    @Test
    fun aRowThatComesInMovesTheOthersOnlyByTheScroll() = forEachLayout { layout ->
        val reader = Reader(layout, *Array(14) { textOf(3 + it % 4, it * 7) })
        reader.show { screen ->
            screen.onScreen { reader.jump(13, 0) }
            reader.rest()
            for (distance in List(9) { -900 } + List(5) { 900 }) {
                val before = reader.marks()
                screen.onScreen { reader.state.dispatchRawDelta(distance.toFloat()) }
                reader.frames(3)
                assertEquals(setOf(-distance), reader.moves(before), "$layout")
            }
        }
    }

    @Test
    fun aTurnKeepsTheLine() =
        forEachLayout { keepLine(it) { screen, change -> screen.turn(change) } }

    @Test
    fun aNewWidthKeepsTheLine() =
        forEachLayout { keepLine(it) { screen, change -> screen.onScreen(change) } }

    @Test
    fun aListGoesWhereTheAppSendsItWhileAnImageLoads() {
        assertGoesTo(Layout.LIST, 0, 30) { (it as LazyListState).requestScrollToItem(0, 30) }
        assertGoesTo(Layout.LIST, 2) { (it as LazyListState).requestScrollToItem(2) }
        assertGoesTo(Layout.LIST, 0) { (it as LazyListState).scrollToItem(0) }
    }

    /** An animation takes no time on a device that has them turned off. */
    @Test
    fun aListGoesWhereAnAnimationOfTheAppEndsWhileAnImageLoads() {
        for (speed in listOf(AnimationScale(0f), AnimationScale(1f))) {
            for ((item, offset) in listOf(0 to 30, 1 to 0)) {
                assertGoesTo(Layout.LIST, item, offset) {
                    withContext(speed) { (it as LazyListState).animateScrollToItem(item, offset) }
                }
            }
        }
    }

    @Test
    fun aColumnGoesToItsStartWhileAnImageLoads() {
        assertGoesTo(Layout.COLUMN) { (it as ScrollState).scrollTo(0) }
        for (speed in listOf(AnimationScale(0f), AnimationScale(1f))) {
            assertGoesTo(Layout.COLUMN) {
                withContext(speed) { (it as ScrollState).animateScrollTo(0) }
            }
        }
    }

    /** How long animations take, as a part of their usual time. */
    private class AnimationScale(override val scaleFactor: Float) : MotionDurationScale

    /** Fails if the app does not get to an item, or the start of a column. */
    private fun assertGoesTo(
        layout: Layout,
        item: Int = 0,
        offset: Int = 0,
        move: suspend (ScrollableState) -> Unit,
    ) {
        for (frame in 0..1) {
            val middle = textOf(2, 1) + LATE_IMAGE + textOf(9, 3)
            val reader = Reader(layout, textOf(1), middle, textOf(60, 12))
            reader.show { screen ->
                reader.rest()
                reader.passLateImage()
                screen.onScreen {
                    reader.scope.launch(start = CoroutineStart.UNDISPATCHED) { move(reader.state) }
                    if (frame == 0) reader.loadImage()
                }
                if (frame > 0) {
                    reader.frames(frame)
                    screen.onScreen { reader.loadImageIfItWaits() }
                }
                reader.frames(1)
                screen.waitUntil("$layout never stops.") { !reader.state.isScrollInProgress }
                reader.rest()
                reader.assertIsAt(item, offset, "frame $frame")
            }
        }
    }

    @Test
    fun theAppMovesTheTextAfterATurn() = forEachLayout { layout ->
        for (frame in 0..1) {
            val reader = Reader(layout, textOf(2), textOf(90, 2), textOf(60, 92))
            reader.show { screen ->
                screen.onScreen { reader.jump(1, 30_000) }
                reader.rest()
                reader.onStart = {
                    repeat(frame) { withFrameNanos {} }
                    when (it) {
                        is LazyListState -> it.scrollToItem(2)
                        is ScrollState -> it.scrollTo(0)
                    }
                }
                screen.turn { reader.width = NARROW }
                reader.rest()
                reader.assertIsAt(2, 0, "frame $frame")
            }
        }
    }

    /**
     * Fails if a line moves at another width, for an offset that is beyond the text at the first one
     * again.
     *
     * A list then drops the text if enough follows it, and a column cuts the offset off.
     */
    private fun keepLine(layout: Layout, change: (TestScreen, () -> Unit) -> Unit) {
        val end = if (layout == Layout.LIST) textOf(20) else "The end."
        val reader = Reader(layout, textOf(2), textOf(90), end)
        reader.show { screen ->
            screen.onScreen { reader.jump(1, 30_000) }
            reader.rest()
            val mark = reader.marks().filterValues { it >= reader.top }.minBy { it.value }.key
            reader.moveToTop(mark)
            for (width in listOf(NARROW, WIDE)) {
                change(screen) { reader.width = width }
                assertEquals(reader.top, reader.untilMarksShow()[mark], "$layout, at $width px")
                reader.rest()
                assertEquals(reader.top, reader.marks()[mark], "$layout, at $width px and at rest")
            }
        }
    }

    /** The list lies under a bar, has padding, and shows something above the text in each item. */
    private enum class Layout { LIST, COLUMN }

    private fun forEachLayout(test: (Layout) -> Unit) = Layout.entries.forEach(test)

    /** Texts in a scrolling layout, and what the reader sees of them. */
    private inner class Reader(
        private val layout: Layout,
        vararg texts: String,
        private val isReversed: Boolean = false,
    ) : MarkdownImageLoader {
        private val instrumentation = InstrumentationRegistry.getInstrumentation()
        private val documents = mutableListOf<MarkdownDocument>()
        private val waiting = mutableMapOf<String, MarkdownImageTarget>()
        lateinit var state: ScrollableState
            private set
        lateinit var scope: CoroutineScope
            private set

        /** Where the reader reads from in the window. */
        var top = 0
            private set
        private var isShown = false
        var width by mutableStateOf(WIDE)

        /** What the app does with the state when it shows the layout again. */
        var onStart: suspend (ScrollableState) -> Unit = {}

        init {
            instrumentation.runOnMainSync { texts.mapTo(documents, ::MarkdownDocument) }
        }

        /** Shows the texts in place of the earlier ones, and waits until the reader sees them. */
        fun show(test: (TestScreen) -> Unit) {
            screen.onScreen { reader = this }
            screen.waitUntil("$layout does not show.") { isShown }
            test(screen)
        }

        @Composable
        fun Content() {
            val list = rememberLazyListState()
            val column = rememberScrollState()
            state = if (layout == Layout.COLUMN) column else list
            scope = rememberCoroutineScope()
            LaunchedEffect(Unit) { onStart(state) }
            val pixels = instrumentation.targetContext.resources.displayMetrics.density
            val padding = if (layout == Layout.LIST) 120 else 0
            val modifier =
                Modifier.width((width / pixels).dp).fillMaxHeight().onPlaced {
                    top = (it.positionInWindow().y + padding * pixels).roundToInt()
                    isShown = true
                }
            when (layout) {
                Layout.COLUMN ->
                    Column(modifier.verticalScroll(column, reverseScrolling = isReversed)) {
                        for (it in documents) Text(it)
                    }
                Layout.LIST ->
                    Column {
                        Spacer(Modifier.height(56.dp))
                        LazyColumn(modifier, list, PaddingValues(top = padding.dp)) {
                            items(documents) {
                                Spacer(Modifier.height(24.dp))
                                Text(it)
                            }
                        }
                    }
            }
        }

        @Composable
        private fun Text(document: MarkdownDocument) =
            Markdown(document, scrollState = state, imageLoader = this)

        override fun size(image: MarkdownImage, maxWidth: Int, lineHeight: Int): Size? =
            if (image.isLate) null else Size(MARK, MARK)

        override fun load(image: MarkdownImage, target: MarkdownImageTarget): AutoCloseable {
            if (image.isLate) {
                waiting[image.source] = target
            } else {
                target.drawable = pictureOf(MARK, MARK, Color.rgb(255, image.source.toInt(), 0))
            }
            return AutoCloseable { waiting.remove(image.source, target) }
        }

        private val MarkdownImage.isLate: Boolean
            get() = source == LATE || source == LOWER

        /** Loads a late image, whose box becomes higher by this. */
        fun loadImage(growth: Int, source: String = LATE) {
            val target = checkNotNull(waiting.remove(source)) { "$layout does not load $source." }
            target.drawable = pictureOf(WIDE, WAITING_HEIGHT + growth, Color.BLUE)
        }

        fun loadImage() = loadImage(200)

        /** Loads the late image unless the text let go of it, because it is far away now. */
        fun loadImageIfItWaits() {
            if (waiting.isNotEmpty()) loadImage()
        }

        private fun pictureOf(width: Int, height: Int, color: Int): BitmapDrawable {
            val picture = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
            picture.eraseColor(color)
            return BitmapDrawable(instrumentation.targetContext.resources, picture)
        }

        fun jump(row: Int, offset: Int) {
            when (val state = state) {
                is LazyListState -> state.requestScrollToItem(row, offset)
                is ScrollState -> {
                    val rows = screen.views.take(row).sumOf { it.height }
                    state.dispatchRawDelta((rows + offset - state.value).toFloat())
                }
            }
        }

        fun append(text: String) = screen.onScreen { documents.last().append(text) }

        /** Scrolls until the box of a late image is right above what the reader sees. */
        fun passLateImage() {
            screen.onScreen { state.dispatchRawDelta(LATE_IMAGE_PASSED) }
            rest()
        }

        /** Scrolls until a mark is where the reader reads from. */
        fun moveToTop(mark: Int) {
            val distance = marks().getValue(mark) - top
            screen.onScreen { state.dispatchRawDelta(distance.toFloat()) }
            rest()
            assertEquals(top, marks()[mark], "$layout")
        }

        fun frames(count: Int) {
            var frames = 0
            screen.waitUntil("There are no frames.") { ++frames >= count }
        }

        /** Returns the places of the marks once some show. */
        fun untilMarksShow(): Map<Int, Int> {
            var marks = marks()
            repeat(MOST_PICTURES) {
                if (marks.isNotEmpty()) return marks
                frames(1)
                marks = marks()
            }
            throw AssertionError("$layout shows no marks.")
        }

        /** Returns once the texts have kept their places and heights for some frames. */
        fun rest() {
            var latest = screen.places()
            var same = 0
            screen.waitUntil("$layout never comes to rest.") {
                val next = screen.places()
                same = if (next == latest) same + 1 else 0
                latest = next
                same == RESTING_FRAMES
            }
        }

        /** Fails if the list is not at an offset in an item, or the column at its start. */
        fun assertIsAt(item: Int, offset: Int, message: String) {
            val marks = marks()
            screen.onScreen {
                when (val state = state) {
                    is LazyListState -> state.requestScrollToItem(item, offset)
                    else -> state.dispatchRawDelta(-100_000f)
                }
            }
            rest()
            assertEquals(marks(), marks, "$layout, $message")
        }

        /** Fails if a mark moves in any frame after a change. */
        fun assertStill(before: Map<Int, Int>, change: () -> Unit) {
            for (marks in framesOf(change)) {
                assertEquals(setOf(0), marks.movesSince(before), "$layout")
            }
        }

        /** Makes a change and returns the marks in each of the next frames. */
        fun framesOf(change: () -> Unit): List<Map<Int, Int>> =
            screen.columns(MARK / 2, RESTING_FRAMES * 2, change).map(::marks)

        /** Returns how far the marks moved down that show before and now. */
        fun moves(before: Map<Int, Int>): Set<Int> = marks().movesSince(before)

        private fun Map<Int, Int>.movesSince(before: Map<Int, Int>): Set<Int> =
            keys.intersect(before.keys).map { getValue(it) - before.getValue(it) }.toSet()

        /** Returns where the window shows the top of each whole mark, by its color. */
        fun marks(column: IntArray = screen.column(MARK / 2)): Map<Int, Int> {
            val marks = mutableMapOf<Int, Int>()
            var y = 0
            while (y < column.size) {
                val end = (y until column.size).find { column[it] != column[y] } ?: column.size
                val color = column[y]
                if (end - y == MARK && Color.red(color) == 255 && Color.blue(color) == 0) {
                    marks[Color.green(color)] = y
                }
                y = end
            }
            return marks
        }
    }

    private companion object {
        const val WIDE = 1_000
        const val NARROW = 600

        /** The side of a mark, in pixels. */
        const val MARK = 40
        const val MARK_COUNT = 200
        const val LATE = "late"
        const val LATE_IMAGE = "![]($LATE)\n\n"
        const val LOWER = "lower"
        const val LOWER_IMAGE = "![]($LOWER)\n\n"

        /** The height of the box that waits for an image, which has the shape 3:2. */
        const val WAITING_HEIGHT = 667

        /** The frames without a change after which a window rests. */
        const val RESTING_FRAMES = 8
        const val MOST_PICTURES = 600
        const val LATE_IMAGE_PASSED = 1_900f

        /** Returns paragraphs of different lengths, each after a mark with a number of its own. */
        fun textOf(paragraphs: Int, first: Int = 0): String =
            (first until first + paragraphs).joinToString("") {
                val words = "A few words that fill some lines. ".repeat(3 + it * 7 % 9)
                "![](${it % MARK_COUNT})\n\n$words\n\n"
            }
    }
}
