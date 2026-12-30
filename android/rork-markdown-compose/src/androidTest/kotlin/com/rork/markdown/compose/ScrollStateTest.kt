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
import androidx.compose.foundation.layout.heightIn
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
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.test.platform.app.InstrumentationRegistry
import com.rork.markdown.MarkdownDocument
import com.rork.markdown.MarkdownImage
import com.rork.markdown.MarkdownImageLoader
import com.rork.markdown.MarkdownImageTarget
import kotlin.math.roundToInt
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotEquals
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
            reader.scrollFromTop(880)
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
            reader.scrollFromTop(0)
            reader.moveToTop(1)
            assertEquals(2, screen.views.size, "$layout")
            reader.assertStill(reader.marks(), reader::loadImage)
        }
    }

    @Test
    fun anImageThatLoadsAboveMovesNothingAtTheEndOfTheContent() = forEachLayoutFromTheTop { layout ->
        val reader = Reader(layout, textOf(20) + LATE_IMAGE + textOf(6))
        reader.show { screen ->
            reader.scrollToEnd()
            val before = reader.marks()
            reader.assertStill(before, reader::loadImage)
            screen.onScreen { reader.scrollBy(-50) }
            reader.rest()
            assertEquals(setOf(50), reader.moves(before), "$layout")
        }
    }

    @Test
    fun theTextStaysUnderAFingerWhileAnImageLoadsAbove() = forEachLayoutFromTheTop { layout ->
        val reader = Reader(layout, textOf(3) + LATE_IMAGE + textOf(60))
        reader.show {
            reader.rest()
            reader.passLateImage()
            dragWhileTheImageLoads(reader, by = -20)
        }
    }

    /** The lower text is the first item of the list, and the line is in the other one. */
    @Test
    fun theLineOfAReversedListStaysUnderAFingerWhileAnImageLoadsBelowIt() {
        val reader = Reader(Layout.REVERSED_LIST, textOf(2) + LATE_IMAGE, textOf(60, 2))
        reader.show {
            reader.scrollFromTop(500)
            dragWhileTheImageLoads(reader, by = 20, marks = 0..1)
        }
    }

    /** Drags with a finger that moves by a distance between two frames, and compares some marks. */
    private fun dragWhileTheImageLoads(reader: Reader, by: Int, marks: IntRange = 0..MARK_COUNT) {
        var y = 1_500f
        screen.touch(MotionEvent.ACTION_DOWN, 500f, y)
        repeat(3) {
            y += by * 2
            screen.touch(MotionEvent.ACTION_MOVE, 500f, y)
            reader.frames(2)
        }
        for (step in 1..6) {
            val before = reader.marks().filterKeys { it in marks }
            y += by * 3
            screen.onScreen {
                if (step == 3) reader.loadImage()
                screen.touch(MotionEvent.ACTION_MOVE, 500f, y)
            }
            reader.frames(3)
            assertEquals(setOf(by * 3), reader.moves(before), "${reader.layout}, step $step")
        }
        screen.touch(MotionEvent.ACTION_CANCEL, 500f, y)
    }

    /** A fling stops in the same way as this scroll, but it depends on settings of the device. */
    @Test
    fun aScrollGoesOnWhileAnImageLoadsAbove() = forEachLayoutFromTheTop { layout ->
        val reader = Reader(layout, textOf(3) + LATE_IMAGE + textOf(60))
        reader.show {
            reader.rest()
            reader.passLateImage()
            scrollWhileTheImageLoads(reader)
        }
    }

    /** The image grows by more than what is left below the reader then. */
    @Test
    fun aScrollThatComesNearTheEndGoesOnWhileAnImageLoadsAbove() = forEachLayoutFromTheTop { layout ->
        val reader = Reader(layout, textOf(20) + LATE_IMAGE + textOf(6))
        reader.show { screen ->
            reader.scrollToEnd()
            screen.onScreen { reader.scrollBy(-450) }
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
                        scrollBy(reader.toState(20))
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
                screen.onScreen { reader.scrollBy(distance) }
                reader.frames(3)
                assertEquals(setOf(-distance), reader.moves(before), "$layout")
            }
        }
    }

    @Test
    fun textThatArrivesBelowMovesNothingInAReversedList() {
        val reader = Reader(Layout.REVERSED_LIST, textOf(20), textOf(20, 20))
        reader.show { screen ->
            reader.scrollToEnd()
            screen.onScreen { reader.scrollBy(-1_500) }
            reader.rest()
            reader.assertStill(reader.marks()) { reader.append(textOf(9, 40)) }
        }
    }

    /** The last text reaches the limit in the middle of the first step. */
    @Test
    fun aTextWithALimitedHeightMovesNothingInAReversedList() {
        val texts = Array(5) { textOf(if (it < 4) 4 else 1, it * 4) }
        val reader = Reader(Layout.REVERSED_LIST, *texts, limit = 300.dp)
        reader.show { screen ->
            reader.scrollToEnd()
            screen.onScreen { reader.scrollBy(-400) }
            reader.rest()
            for (first in listOf(17, 19)) {
                reader.assertStill(reader.marks()) { reader.append(textOf(2, first)) }
            }
        }
    }

    @Test
    fun aNewWidthKeepsTheLineOfATextWithALimitedHeight() = forEachLayout { layout ->
        val reader = Reader(layout, *Array(12) { textOf(4, it * 4) }, limit = 300.dp)
        reader.show {
            reader.scrollFromTop(4_000)
            val mark = reader.marks().filter { it.key % 4 == 0 && it.value >= reader.top }.keys.min()
            reader.moveToTop(mark)
            for (width in listOf(NARROW, WIDE)) {
                for (marks in reader.framesOf { reader.width = width }) {
                    assertEquals(reader.top, marks[mark], "$layout, at $width px")
                }
            }
        }
    }

    /** The image is on the screen, where it moves what is below it. */
    @Test
    fun anImageThatLoadsBelowTheLineOfAReversedListLeavesIt() {
        val text = textOf(2) + LATE_IMAGE + textOf(20, 2)
        val reader = Reader(Layout.REVERSED_LIST, text, textOf(20, 22))
        reader.show {
            reader.scrollFromTop(0)
            reader.moveToTop(1)
            reader.assertStill(mapOf(1 to reader.top), reader::loadImage)
        }
    }

    @Test
    fun aReaderAtTheStartOfAReversedListFollowsNewText() {
        val reader = Reader(Layout.REVERSED_LIST, textOf(9), textOf(9, 9))
        reader.show { screen ->
            reader.rest()
            for (first in listOf(18, 21)) {
                reader.append(textOf(3, first))
                reader.rest()
                assertTrue(first + 2 in reader.marks())
                assertFalse(screen.onScreen { reader.state.canScrollBackward })
            }
        }
    }

    @Test
    fun aTurnKeepsTheLine() =
        forEachLayout { layout ->
            keepLine(layout) { reader, width ->
                screen.turn { reader.width = width }
                listOf(reader.untilMarksShow())
            }
        }

    @Test
    fun aNewWidthKeepsTheLine() =
        forEachLayout { layout ->
            keepLine(layout) { reader, width -> reader.framesOf { reader.width = width } }
        }

    @Test
    fun aListGoesWhereTheAppSendsItWhileAnImageLoads() {
        assertGoesTo(Layout.LIST, 0, 30) { (it as LazyListState).requestScrollToItem(0, 30) }
        assertGoesTo(Layout.LIST, 2) { (it as LazyListState).requestScrollToItem(2) }
        assertGoesTo(Layout.LIST, 0) { (it as LazyListState).scrollToItem(0) }
        assertGoesTo(Layout.REVERSED_LIST, 1) { (it as LazyListState).scrollToItem(1) }
    }

    /**
     * The app goes from one text to another, and the upper one changes in the same moment. What the
     * reader sees then is the same as without the change. A reversed list counts from the lower edge
     * of a text, so a place in the upper text has other words after it changed.
     */
    @Test
    fun anAppThatScrollsAndChangesATextGetsToItsPlace() = forEachLayout { layout ->
        val texts = Array(3) { textOf(50, 50 * it) }
        val more = textOf(50, 150)
        val changes =
            listOf<(MarkdownDocument) -> Unit>(
                {},
                { it.append(more) },
                { it.text = "Other text\n\n${texts[0]}$more" },
            )
        for (row in if (layout == Layout.REVERSED_LIST) 1..1 else 0..1) {
            val lines =
                changes.map { change ->
                    val reader = Reader(layout, *texts)
                    var line = 0
                    reader.show { screen ->
                        reader.rest()
                        screen.onScreen { reader.jump(1 - row, 500) }
                        reader.rest()
                        screen.onScreen {
                            reader.jump(row, 500)
                            change(reader.upperDocument)
                        }
                        reader.rest()
                        line = reader.marks().keys.min()
                    }
                    line
                }
            for (line in lines) {
                assertEquals(lines[0].toFloat(), line.toFloat(), 1f, "$layout, row $row, $lines")
            }
        }
    }

    @Test
    fun aFarJumpShowsTextInItsFirstFrame() = forEachLayout { layout ->
        val reader = Reader(layout, textOf(50), textOf(50, 50))
        reader.show {
            reader.rest()
            val frames = reader.framesOf { screen.onScreen { reader.jump(1, 6_000) } }
            for (marks in frames) assertNotEquals(emptyMap(), marks, "$layout")
            assertTrue(frames.last().keys.min() >= 50, "$layout")
        }
    }

    /**
     * An animation takes no time on a device that has them turned off, and the image loads in the
     * same frame. Otherwise it loads during the animation.
     */
    @Test
    fun aListGoesWhereAnAnimationOfTheAppEndsWhileAnImageLoads() {
        for (frame in 0..1) {
            for ((item, offset) in listOf(0 to 30, 1 to 0)) {
                assertGoesTo(Layout.LIST, item, offset, frame..frame) {
                    withContext(AnimationScale(frame.toFloat())) {
                        (it as LazyListState).animateScrollToItem(item, offset)
                    }
                }
            }
            for (item in 0..1) {
                assertGoesTo(Layout.REVERSED_LIST, item, frames = frame..frame) {
                    withContext(AnimationScale(frame.toFloat())) {
                        (it as LazyListState).animateScrollToItem(item)
                    }
                }
            }
        }
    }

    @Test
    fun aColumnGoesToItsStartWhileAnImageLoads() {
        assertGoesTo(Layout.COLUMN) { (it as ScrollState).scrollTo(0) }
        for (frame in 0..1) {
            assertGoesTo(Layout.COLUMN, frames = frame..frame) {
                withContext(AnimationScale(frame.toFloat())) {
                    (it as ScrollState).animateScrollTo(0)
                }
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
        frames: IntRange = 0..1,
        move: suspend (ScrollableState) -> Unit,
    ) {
        for (frame in frames) {
            val middle = textOf(2, 1) + LATE_IMAGE + textOf(9, 3)
            val reader = Reader(layout, textOf(1), middle, textOf(60, 12))
            reader.show { screen ->
                reader.rest()
                if (layout == Layout.REVERSED_LIST) reader.scrollFromTop(600) else reader.passLateImage()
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
    private fun keepLine(layout: Layout, setWidth: (Reader, Int) -> List<Map<Int, Int>>) {
        val texts = listOf(textOf(2), textOf(90), if (layout == Layout.COLUMN) "The end." else textOf(20))
        val reader =
            if (layout == Layout.REVERSED_LIST) {
                Reader(layout, *texts.reversed().toTypedArray())
            } else {
                Reader(layout, *texts.toTypedArray())
            }
        reader.show { screen ->
            screen.onScreen { reader.jump(1, 30_000) }
            reader.rest()
            val mark = reader.marks().filterValues { it >= reader.top }.minBy { it.value }.key
            reader.moveToTop(mark)
            for (width in listOf(NARROW, WIDE)) {
                for (marks in setWidth(reader, width)) {
                    assertEquals(reader.top, marks[mark], "$layout, at $width px")
                }
                reader.rest()
                assertEquals(reader.top, reader.marks()[mark], "$layout, at $width px and at rest")
            }
        }
    }

    /** The list lies under a bar, has padding, and shows something above the text in each item. */
    private enum class Layout { LIST, REVERSED_LIST, COLUMN }

    private fun forEachLayout(test: (Layout) -> Unit) = Layout.entries.forEach(test)

    /** A reversed list keeps what is below a new height by itself. */
    private fun forEachLayoutFromTheTop(test: (Layout) -> Unit) =
        listOf(Layout.LIST, Layout.COLUMN).forEach(test)

    /** Texts in a scrolling layout, and what the reader sees of them. */
    private inner class Reader(
        val layout: Layout,
        vararg texts: String,
        private val isReversed: Boolean = false,
        private val limit: Dp = Dp.Unspecified,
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

        /** Whether the layout starts at the end of the last text. */
        private val isFromEnd = layout == Layout.REVERSED_LIST

        val upperDocument: MarkdownDocument
            get() = documents.first()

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
            val padding = if (layout == Layout.COLUMN) 0 else 120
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
                Layout.LIST,
                Layout.REVERSED_LIST ->
                    Column {
                        Spacer(Modifier.height(56.dp))
                        LazyColumn(modifier, list, PaddingValues(top = padding.dp), isFromEnd) {
                            items(if (isFromEnd) documents.asReversed() else documents) {
                                Spacer(Modifier.height(24.dp))
                                Text(it)
                            }
                        }
                    }
            }
        }

        @Composable
        private fun Text(document: MarkdownDocument) =
            Markdown(document, Modifier.heightIn(max = limit), scrollState = state, imageLoader = this)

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
                is LazyListState ->
                    state.requestScrollToItem(if (isFromEnd) documents.lastIndex - row else row, offset)
                is ScrollState -> {
                    val rows = screen.views.take(row).sumOf { it.height }
                    state.dispatchRawDelta((rows + offset - state.value).toFloat())
                }
            }
        }

        /** Returns what a distance down the text is for the state, which counts from its start. */
        fun toState(distance: Int): Float = (if (isFromEnd) -distance else distance).toFloat()

        /** Scrolls down the text by a distance. */
        fun scrollBy(distance: Int) = state.dispatchRawDelta(toState(distance))

        /** Scrolls until a height of the first text is at the top of the layout. */
        fun scrollFromTop(height: Int) {
            for (distance in listOf(-100_000, height)) {
                screen.onScreen { scrollBy(distance) }
                rest()
            }
        }

        fun scrollToEnd() = repeat(2) {
            screen.onScreen { scrollBy(100_000) }
            rest()
        }

        fun append(text: String) = screen.onScreen { documents.last().append(text) }

        /** Scrolls until the box of a late image is right above what the reader sees. */
        fun passLateImage() {
            scrollFromTop(LATE_IMAGE_PASSED)
        }

        /** Scrolls until a mark is where the reader reads from. */
        fun moveToTop(mark: Int) {
            val distance = marks().getValue(mark) - top
            screen.onScreen { scrollBy(distance) }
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
        const val LATE_IMAGE_PASSED = 1_900

        /** Returns paragraphs of different lengths, each after a mark with a number of its own. */
        fun textOf(paragraphs: Int, first: Int = 0): String =
            (first until first + paragraphs).joinToString("") {
                val words = "A few words that fill some lines. ".repeat(3 + it * 7 % 9)
                "![](${it % MARK_COUNT})\n\n$words\n\n"
            }
    }
}
