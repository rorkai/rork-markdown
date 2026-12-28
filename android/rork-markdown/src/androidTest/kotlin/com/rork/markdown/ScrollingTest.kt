package com.rork.markdown

import android.content.Context
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.widget.BaseAdapter
import android.widget.FrameLayout
import android.widget.ListView
import android.widget.ScrollView
import com.rork.markdown.frames.SkippedFrames
import java.nio.ByteBuffer
import kotlin.math.abs
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** Shows long texts in a window, where the rest of a text waits for the workers of the test. */
internal class ScrollingTest {
    private val workers = TestWorkers()

    @Test
    fun theFirstFrameLaysOutOnlyTheScreen() {
        val view = viewOf(longText())
        TestScreen(view).use { screen ->
            screen.onScreen {
                assertFalse(view.showsEstimate())
                val height = view.document!!.core.height
                assertTrue(view.document!!.core.needsLayout(height / 2, height))
            }
            screen.runJobs()
            screen.onScreen {
                assertFalse(view.document!!.core.needsLayout(0, view.height))
                assertEquals(wholeHeight(longText()), view.height)
            }
        }
    }

    @Test
    fun theTextOnTheScreenStaysWhereItIsWhileTheTextAboveGetsItsHeight() {
        val view = viewOf(longText())
        TestScreen(view).use { screen ->
            screen.frame { screen.scrollView.scrollTo(0, view.height * 2 / 3) }
            val text = screen.onScreen(view::shownText)
            val start = screen.onScreen { screen.scrollView.scrollY }
            screen.afterDrawing = { assertEquals(text, view.shownText()) }
            screen.frames { workers.runJob() }
            screen.rest()
            screen.onScreen {
                assertEquals(text, view.shownText())
                assertNotEquals(start, screen.scrollView.scrollY)
                assertEquals(wholeHeight(longText()), view.height)
            }
        }
    }

    @Test
    fun aListKeepsTheTextInItsPlaceToo() {
        val text = growingText()
        val view = viewOf(text)
        val rows =
            object : BaseAdapter() {
                override fun getCount(): Int = 1

                override fun getItem(position: Int): Any = view

                override fun getItemId(position: Int): Long = 0

                override fun getView(position: Int, row: View?, parent: ViewGroup): View = view
            }
        val list = { context: Context ->
            ListView(context).apply {
                adapter = rows
                isSmoothScrollbarEnabled = false
            }
        }
        TestScreen(list).use { screen ->
            screen.frame { repeat(view.height / 1_800) { screen.scrollView.scrollListBy(900) } }
            val shown = screen.onScreen(view::shownText)
            val start = screen.onScreen { view.top }
            screen.afterDrawing = { assertEquals(shown, view.shownText()) }
            screen.frames { workers.runJob() }
            screen.rest()
            screen.onScreen {
                assertEquals(shown, view.shownText())
                assertTrue(abs(start - view.top) > TestScreen.SCREEN_HEIGHT)
                assertEquals(wholeHeight(text), view.height)
            }
        }
    }

    @Test
    fun aJumpIntoALongParagraphShowsItInTheSameFrame() {
        val view = viewOf("${longText()}\n\n${"A long paragraph. ".repeat(450)}")
        TestScreen(view).use { screen ->
            screen.afterDrawing = { assertFalse(view.showsEstimate()) }
            screen.frame { screen.scrollView.scrollTo(0, view.height) }
            screen.idleFrame()
        }
    }

    @Test
    fun aJumpIntoAParagraphThatGetsShorterShowsNoEmptyRoomBelowIt() {
        val view = viewOf("${"WWW MMM ".repeat(80)}\n\n".repeat(20) + "ill lit till ".repeat(400))
        TestScreen(view).use { screen ->
            screen.afterDrawing = {
                val bottom = view.visiblePart()!!.bottom - view.textTop
                assertTrue(bottom <= view.document!!.core.height)
            }
            screen.frame { screen.scrollView.scrollTo(0, view.height - 2_000) }
            screen.frame {}
        }
    }

    @Test
    fun aFlingWithALateFrameKeepsItsPlaceInTheText() {
        val view = viewOf(longText())
        TestScreen(view).use { screen ->
            var distance = 0
            screen.frames { step ->
                when (step) {
                    0 -> screen.scrollView.scrollTo(0, view.height * 2 / 3)
                    1 -> while (workers.runJob()) Unit
                    2 -> {
                        distance = view.textTop
                        assertNotEquals(0, distance)
                        screen.scrollView.scrollBy(0, -2 * TestScreen.SCREEN_HEIGHT)
                    }
                    3 -> assertEquals(distance, view.textTop)
                }
                step < 3
            }
        }
    }

    @Test
    fun anAppThatScrollsToTheStartGetsThere() {
        for (isBetweenFrames in listOf(true, false)) {
            val view = viewOf(growingText())
            TestScreen(view).use { screen ->
                val scroll = { screen.scrollView.scrollTo(0, 0) }
                screen.frames { step ->
                    when (step) {
                        0 -> screen.scrollView.scrollTo(0, view.height * 2 / 3)
                        1 -> while (workers.runJob()) Unit
                        2 -> {
                            assertTrue(view.textTop < 0)
                            if (isBetweenFrames) screen.scrollView.post(scroll) else scroll()
                        }
                    }
                    step < 2
                }
                screen.rest()
                screen.onScreen {
                    assertEquals(0, view.textTop)
                    assertEquals(0, screen.scrollView.scrollY)
                }
            }
        }
    }

    @Test
    fun anAppThatScrollsToTheStartFromNearbyGetsThereToo() {
        val view = viewOf(growingText())
        TestScreen(view).use { screen ->
            screen.scrollUpTo(500, view)
            screen.frame {
                assertTrue(view.textTop < 0)
                screen.scrollView.scrollTo(0, 0)
            }
            screen.rest()
            screen.onScreen {
                assertEquals(0, view.textTop)
                assertEquals(0, screen.scrollView.scrollY)
            }
        }
    }

    /** The start of the view then shows under the bar, but the reader is not there yet. */
    @Test
    fun aShortScrollMovesTheTextBelowABarOnlyByItsDistance() {
        val view = viewOf(growingText())
        TestScreen { it.scrollViewOf(view).underABar() }.use { screen ->
            screen.scrollUpTo(255, view)
            val start = { view.top - screen.scrollView.scrollY + view.textTop }
            val before = screen.onScreen { start() }
            screen.frame {
                assertTrue(view.textTop < 0)
                screen.scrollView.scrollTo(0, 245)
            }
            screen.rest()
            screen.onScreen { assertEquals(before + 10, start()) }
        }
    }

    /**
     * Lays out the text above the middle of a view while the middle shows, and then scrolls up to a
     * height and rests there for a few frames.
     */
    private fun TestScreen<ScrollView>.scrollUpTo(height: Int, view: MarkdownView) {
        frame { scrollView.scrollTo(0, view.height / 2) }
        var restingFrames = 0
        frames { step ->
            if (step == 0) while (workers.runJob()) Unit
            if (scrollView.scrollY > height) {
                scrollView.scrollTo(0, maxOf(height, scrollView.scrollY - 900))
            } else {
                restingFrames++
            }
            restingFrames < 4
        }
    }

    @Test
    fun aViewBelowTheScreenDoesNotMoveTheScrollView() {
        val view = viewOf(growingText())
        lateinit var header: View
        onMainThread { header = View(view.context).apply { minimumHeight = 3_000 } }
        TestScreen(header, view).use { screen ->
            screen.frame { screen.scrollView.scrollTo(0, view.height / 2) }
            screen.frames { step ->
                if (step == 0) while (workers.runJob()) Unit
                if (step == 1) {
                    assertTrue(view.textTop < 0)
                    screen.scrollView.scrollTo(0, 100)
                }
                step < 1
            }
            screen.rest()
            screen.onScreen {
                assertEquals(100, screen.scrollView.scrollY)
                assertEquals(wholeHeight(growingText()), view.height)
            }
        }
    }

    @Test
    fun aNewWidthKeepsTheLineAtTheTopOfTheScreen() {
        val view = viewOf(numberedText())
        TestScreen(view).use { screen ->
            screen.frame { screen.setWidth(VIEW_WIDTH / 2) }
            val word = screen.scrollToWord(view)
            val distance = screen.onScreen { view.distanceToTop(word) }
            for (width in listOf(VIEW_WIDTH, VIEW_WIDTH / 2, VIEW_WIDTH / 3)) {
                screen.frame { screen.setWidth(width) }
                screen.runJobs()
                screen.onScreen {
                    assertEquals(distance, view.distanceToTop(word), "Width $width")
                    assertEquals(wholeHeight(numberedText(), width), view.height)
                }
            }
        }
    }

    @Test
    fun aTurnKeepsTheLineAtTheTopOfTheScreen() {
        val document = documentOf(numberedText())
        lateinit var view: MarkdownView
        val create = { context: Context ->
            view = MarkdownView(context)
            view.document = document
            context.scrollViewOf(view)
        }
        TestScreen(create).use { screen ->
            val word = screen.scrollToWord(view)
            val distance = screen.onScreen { view.distanceToTop(word) }
            for (width in listOf(VIEW_WIDTH / 2, VIEW_WIDTH, VIEW_WIDTH / 3)) {
                screen.afterDrawing = {
                    assertEquals(distance, view.distanceToTop(word), "Width $width")
                    assertFalse(view.showsEstimate(), "Width $width")
                }
                screen.turn(width, create)
                screen.runJobs()
                screen.onScreen {
                    assertEquals(wholeHeight(numberedText(), width), view.height)
                }
            }
        }
    }

    /** Several lines show under the bar, and the lowest one of them only in part. */
    @Test
    fun aNewWidthKeepsTheFirstLineBelowABar() {
        val view = viewOf(numberedText())
        TestScreen { it.scrollViewOf(view).underABar() }.use { screen ->
            val word = screen.scrollToWord(view)
            val distance = screen.onScreen { view.distanceToTop(word) }
            screen.afterDrawing = { assertFalse(view.showsEstimate()) }
            for (width in listOf(VIEW_WIDTH / 2, VIEW_WIDTH, VIEW_WIDTH / 3)) {
                screen.frame { screen.setWidth(width) }
                screen.runJobs()
                screen.onScreen {
                    assertEquals(distance, view.distanceToTop(word), "Width $width")
                }
            }
        }
    }

    /** The end of another text lies under the bar too, and does not decide. */
    @Test
    fun aTurnKeepsTheFirstLineBelowABar() {
        val texts = listOf(numberedText(4), numberedText().substringAfter("\n\n"))
        val documents = texts.map(::documentOf)
        lateinit var views: List<MarkdownView>
        val create = { context: Context ->
            views = documents.map { text -> MarkdownView(context).apply { document = text } }
            context.scrollViewOf(*views.toTypedArray()).underABar()
        }
        TestScreen(create).use { screen ->
            val word = screen.scrollToWord(views[1], quarters = 0)
            val distance = screen.onScreen { views[1].distanceToTop(word) }
            for (width in listOf(VIEW_WIDTH / 2, VIEW_WIDTH)) {
                screen.afterDrawing = {
                    assertEquals(distance, views[1].distanceToTop(word), "Width $width")
                    for (view in views) assertFalse(view.showsEstimate(), "Width $width")
                }
                screen.turn(width, create)
                screen.runJobs()
            }
        }
    }

    /**
     * The new text gets higher than estimated, and only then can the line be at the top of the
     * screen.
     */
    @Test
    fun aTurnKeepsTheLineWhenNewTextComesMeanwhile() {
        lateinit var rest: String
        lateinit var newText: String
        onMainThread {
            val texts = generateSequence("WWWWWWWWWWWW") { "$it WWWWWWWWWWWW" }
            rest = texts.first { wholeHeight(it, VIEW_WIDTH / 3) > TestScreen.SCREEN_HEIGHT }
            newText = texts.first { wholeHeight(it) > TestScreen.SCREEN_HEIGHT * 3 / 4 }
        }
        val document = documentOf(numberedText(44) + "\n\n" + rest)
        lateinit var view: MarkdownView
        val create = { context: Context ->
            view = MarkdownView(context)
            view.document = document
            context.scrollViewOf(view)
        }
        TestScreen(create).use { screen ->
            screen.turn(VIEW_WIDTH / 3, create)
            val word = screen.scrollToWord(view, quarters = 4)
            val distance = screen.onScreen { view.distanceToTop(word) }
            screen.afterDrawing = { assertEquals(distance, view.distanceToTop(word)) }
            screen.turn(VIEW_WIDTH) { context ->
                document.append("\n\n" + newText)
                create(context)
            }
            screen.runJobs()
        }
    }

    /** The end of the text cannot go up to the place that its line had in a narrow window. */
    @Test
    fun aTurnAtTheEndShowsTheEnd() {
        val document = documentOf(numberedText())
        lateinit var view: MarkdownView
        val create = { context: Context ->
            view = MarkdownView(context)
            view.document = document
            context.scrollViewOf(view)
        }
        TestScreen(create).use { screen ->
            screen.turn(VIEW_WIDTH / 3, create)
            screen.runJobs()
            screen.frame { screen.scrollView.scrollTo(0, view.height) }
            screen.afterDrawing = {
                assertEquals(view.height, view.visiblePart()!!.bottom)
                assertFalse(view.showsEstimate())
            }
            screen.turn(VIEW_WIDTH, create)
            screen.runJobs()
        }
    }

    /** A hidden text above it does not count, though it takes its room on the screen. */
    @Test
    fun aTurnKeepsTheFirstTextInItsPlaceBelowAnotherView() {
        val documents = listOf(longText(), "A short text.", longText(), "Hidden").map(::documentOf)
        lateinit var views: List<MarkdownView>
        val create = { context: Context ->
            views = documents.map { text -> MarkdownView(context).apply { document = text } }
            val image = View(context)
            image.minimumHeight = 300
            views[3].visibility = View.INVISIBLE
            context.scrollViewOf(views[0], image, views[3], views[1], views[2])
        }
        TestScreen(create).use { screen ->
            screen.runJobs()
            screen.frame { screen.scrollView.scrollTo(0, views[1].top - 200) }
            screen.afterDrawing = { assertEquals(200, views[1].top - screen.scrollView.scrollY) }
            screen.turn(VIEW_WIDTH / 2, create)
            screen.runJobs()
        }
    }

    @Test
    fun aTurnKeepsTheNextTextInItsPlaceWhenItHidesTheTopmostOne() {
        val documents = List(2) { documentOf(longText()) }
        lateinit var views: List<MarkdownView>
        val create = { context: Context, imageHeight: Int ->
            views = documents.map { text -> MarkdownView(context).apply { document = text } }
            val image = View(context)
            image.minimumHeight = imageHeight
            context.scrollViewOf(views[0], image, views[1])
        }
        TestScreen { create(it, 100) }.use { screen ->
            screen.runJobs()
            screen.frame { screen.scrollView.scrollTo(0, views[1].top - 200) }
            screen.afterDrawing = { assertEquals(200, views[1].top - screen.scrollView.scrollY) }
            screen.turn(VIEW_WIDTH / 2) { context ->
                create(context, 300).also { views[0].visibility = View.GONE }
            }
            screen.runJobs()
        }
    }

    @Test
    fun aTurnKeepsTheLinesOfAScrollViewAndOfOneInsideIt() {
        val documents = listOf(44, 45).map { documentOf(numberedText(it)) }
        lateinit var views: List<MarkdownView>
        lateinit var inner: ScrollView
        val create = { context: Context ->
            views = documents.map { text -> MarkdownView(context).apply { document = text } }
            inner = context.scrollViewOf(views[1])
            val frame = FrameLayout(context)
            frame.addView(inner, MATCH_PARENT, TestScreen.SCREEN_HEIGHT)
            context.scrollViewOf(views[0], frame)
        }
        TestScreen(create).use { screen ->
            val words =
                listOf(
                    screen.scrollToWord(views[0], quarters = 4),
                    screen.scrollToWord(views[1], parent = inner),
                )
            val distances = { views.zip(words) { view, word -> view.distanceToTop(word) } }
            val before = screen.onScreen { distances() }
            screen.afterDrawing = { assertEquals(before, distances()) }
            screen.turn(VIEW_WIDTH / 2, create)
            screen.runJobs()
        }
    }

    @Test
    fun aReaderAtTheVeryTopStaysThereInATurn() {
        val document = documentOf(longText())
        val create = { context: Context, imageHeight: Int ->
            val image = View(context)
            image.minimumHeight = imageHeight
            context.scrollViewOf(image, MarkdownView(context).apply { this.document = document })
        }
        TestScreen { create(it, 300) }.use { screen ->
            screen.afterDrawing = { assertEquals(0, screen.scrollView.scrollY) }
            screen.turn(VIEW_WIDTH / 2) { create(it, 600) }
            screen.runJobs()
        }
    }

    @Test
    fun aTextThatComesAfterATurnLeavesTheScrollViewInItsPlace() {
        val (first, second) = List(2) { documentOf(longText()) }
        TestScreen { context ->
            context.scrollViewOf(MarkdownView(context).apply { document = first })
        }.use { screen ->
            screen.runJobs()
            screen.frame { screen.scrollView.scrollTo(0, 2_000) }
            screen.turn(VIEW_WIDTH / 2) { context ->
                context.scrollViewOf(MarkdownView(context).apply { document = second })
            }
            screen.afterDrawing = { assertEquals(0, screen.scrollView.scrollY) }
            screen.frame {
                val content = screen.scrollView.getChildAt(0) as ViewGroup
                content.addView(MarkdownView(content.context).apply { document = first })
            }
            screen.runJobs()
        }
    }

    @Test
    fun aDocumentStartsAtItsTopInAnotherView() {
        val view = viewOf(longText())
        TestScreen(view).use { screen ->
            screen.frame { screen.setWidth(VIEW_WIDTH * 2) }
            screen.runJobs()
            screen.frame { screen.scrollView.scrollTo(0, view.height / 2) }
        }
        lateinit var next: MarkdownView
        onMainThread { next = brightView().apply { document = view.document } }
        TestScreen(next).use { screen ->
            screen.afterDrawing = {
                assertEquals(0, screen.scrollView.scrollY)
                assertEquals(0, next.textTop)
            }
            screen.frame {}
            screen.runJobs()
        }
    }

    @Test
    fun aViewThatLeftItsWindowIsAsHighAsItsText() {
        val view = viewOf(longText())
        TestScreen(view).use { screen ->
            screen.frame { screen.scrollView.scrollTo(0, view.height * 2 / 3) }
            screen.onScreen {
                workers.runJob()
                screen.removeViews()
                val width = VIEW_WIDTH / 2
                assertEquals(wholeHeight(longText(), width), view.layoutAt(width).height)
                assertEquals(0, view.textTop)
            }
        }
    }

    @Test
    fun aHiddenViewAsksForNoFrames() {
        val view = viewOf(longText())
        TestScreen(view).use { screen ->
            screen.frame { view.visibility = View.GONE }
            screen.runJobs()
            val prepared = screen.onScreen { screen.preparedFrames }
            screen.rest()
            assertEquals(prepared, screen.onScreen { screen.preparedFrames })
            screen.frame { view.visibility = View.VISIBLE }
            screen.onScreen { assertEquals(wholeHeight(longText()), view.height) }
        }
    }

    @Test
    fun aScrollListenerCanCloseTheDocument() {
        val view = viewOf(longText())
        TestScreen(view).use { screen ->
            screen.frame { screen.scrollView.scrollTo(0, view.height * 2 / 3) }
            screen.onScreen {
                while (workers.runJob()) Unit
                screen.scrollView.setOnScrollChangeListener { _, _, _, _, _ ->
                    view.document?.close()
                }
            }
            screen.rest()
            screen.onScreen { assertNull(view.document) }
        }
    }

    @Test
    fun aFlingMovesTheTextOnlyByItsOwnDistance() {
        TestScreen().use { screen ->
            for (velocity in listOf(-6_000, 6_000)) {
                val view = viewOf(longText())
                screen.show { it.scrollViewOf(view) }
                screen.frame { screen.scrollView.scrollTo(0, view.height / 2) }
                screen.frame { screen.scrollView.fling(velocity) }
                var text = emptyMap<ByteBuffer, Int>()
                var scroll = 0
                var textTop = 0
                var restingFrames = 0
                var changedAbove = false
                var comparedFrames = 0
                screen.afterDrawing = {
                    val nextText = view.shownText()
                    val nextScroll = screen.scrollView.scrollY
                    if (text.isNotEmpty()) {
                        val hasCaughtUp = textTop != 0 && view.textTop == 0
                        val distance = if (hasCaughtUp) 0 else nextScroll - scroll
                        val moves = nextText.mapNotNull { (key, top) -> text[key]?.minus(top) }
                        assertTrue(moves.all { it == distance }, "$moves instead of $distance")
                        comparedFrames += if (distance != 0 && moves.isNotEmpty()) 1 else 0
                        restingFrames = if (distance != 0) 0 else restingFrames + 1
                        changedAbove = changedAbove || distance != 0 && view.textTop != 0
                    }
                    assertFalse(view.showsEstimate())
                    text = nextText
                    scroll = nextScroll
                    textTop = view.textTop
                }
                screen.frames { step ->
                    if (step % 2 == 1) workers.runJob()
                    restingFrames < 15 || workers.jobs.isNotEmpty()
                }
                assertTrue(changedAbove)
                assertTrue(comparedFrames > 0)
                screen.afterDrawing = {}
                screen.rest()
                screen.onScreen { assertEquals(wholeHeight(longText()), view.height) }
            }
        }
    }

    @Test
    fun onlyTheUpperOfTwoViewsMovesTheScrollView() {
        val upper = viewOf(longText())
        val lower = viewOf("A short text.\n\n".repeat(60))
        TestScreen(upper, lower).use { screen ->
            screen.frame { screen.scrollView.scrollTo(0, lower.bottom) }
            screen.onScreen { lower.document!!.core.layoutArea(0, lower.height) }
            screen.rest()
            screen.frame { screen.scrollView.scrollTo(0, lower.top + 300) }
            val estimated = screen.onScreen { upper.height }
            val start = screen.onScreen { screen.scrollView.scrollY }
            val text = screen.onScreen(lower::shownText)
            screen.afterDrawing = { assertEquals(text, lower.shownText()) }
            screen.frames { workers.runJob() }
            screen.rest()
            screen.onScreen {
                assertEquals(text, lower.shownText())
                assertEquals(wholeHeight(longText()), upper.height)
                assertNotEquals(estimated, upper.height)
                assertEquals(start + upper.height - estimated, screen.scrollView.scrollY)
            }
        }
    }

    @Test
    fun theWindowDrawsNothingOnceTheScrollViewHasMoved() {
        val view = viewOf(longText())
        TestScreen(view).use { screen ->
            screen.frame { screen.scrollView.scrollTo(0, view.height / 2) }
            screen.onScreen { while (workers.runJob()) Unit }
            screen.rest()
            screen.onScreen { assertEquals(wholeHeight(longText()), view.height) }
            val drawn = screen.onScreen { screen.drawnFrames }
            repeat(20) { screen.idleFrame() }
            assertEquals(drawn, screen.onScreen { screen.drawnFrames })
        }
    }

    @Test
    fun aReaderWhoReachesTheTopSeesTheStart() {
        val view = viewOf(longText())
        TestScreen(view).use { screen ->
            screen.frame { screen.scrollView.scrollTo(0, view.height / 2) }
            screen.onScreen { while (workers.runJob()) Unit }
            screen.afterDrawing = { assertTrue(view.visiblePart()!!.top - view.textTop >= 0) }
            screen.frames {
                screen.scrollView.scrollBy(0, -400)
                screen.scrollView.canScrollVertically(-1) || view.textTop != 0
            }
            screen.onScreen { assertEquals(0, view.document!!.core.allPlaces().first().top) }
        }
    }

    @Test
    fun anAppThatScrollsWhenTheViewGetsItsHeightWins() {
        val view = viewOf(longText())
        TestScreen(view).use { screen ->
            screen.frame { screen.scrollView.scrollTo(0, view.height / 2) }
            screen.onScreen {
                while (workers.runJob()) Unit
                view.addOnLayoutChangeListener { _, _, top, _, bottom, _, oldTop, _, oldBottom ->
                    if (bottom - top != oldBottom - oldTop) screen.scrollView.scrollTo(0, 123)
                }
            }
            screen.rest()
            screen.onScreen {
                assertEquals(wholeHeight(longText()), view.height)
                assertEquals(123, screen.scrollView.scrollY)
                assertFalse(view.showsEstimate())
            }
        }
    }

    @Test
    fun aWindowLeavesOutAtMostOneFrameInARow() {
        val first = viewOf("First")
        val second = viewOf("Second")
        TestScreen(first, second).use { screen ->
            screen.onScreen {
                assertTrue(SkippedFrames.skip(first))
                assertFalse(SkippedFrames.skip(second))
                assertFalse(SkippedFrames.skip(first))
            }
            screen.frame { first.invalidate() }
            screen.onScreen { assertTrue(SkippedFrames.skip(second)) }
        }
    }

    /** Streams, scrolls, turns and runs jobs in an order that each seed gives again. */
    @Test
    fun noFrameShowsAnEstimateAndTheEndHasThePlacesOfTheWholeText() {
        val text = longText(30)
        TestScreen().use { screen ->
            for (seed in 1..3) {
                val random = Random(seed)
                val pieces = ArrayDeque(text.chunked(300 + random.nextInt(600)))
                val view = viewOf("")
                screen.show {
                    it.scrollViewOf(view).apply { if (seed == 2) underABar() }
                }
                val scrollView = screen.scrollView
                val document = screen.onScreen { view.document!! }
                screen.afterDrawing = { assertFalse(view.showsEstimate(), "Seed $seed") }
                screen.frames { step ->
                    when (random.nextInt(12)) {
                        in 0..3 -> pieces.removeFirstOrNull()?.let(document::append)
                        in 4..5 -> workers.runJob()
                        6 -> scrollView.scrollBy(0, random.nextInt(-2_000, 2_000))
                        7 -> scrollView.fling(random.nextInt(-9_000, 9_000))
                        8 -> scrollView.fullScroll(ScrollView.FOCUS_DOWN)
                        9 -> scrollView.scrollTo(0, random.nextInt(view.height + 1))
                        10 -> if (step % 4 == 0) screen.setWidth(random.nextInt(300, VIEW_WIDTH))
                    }
                    pieces.isNotEmpty() || step < 200
                }
                screen.frame {
                    screen.setWidth(VIEW_WIDTH)
                    scrollView.fling(0)
                    document.finish()
                }
                screen.runJobs()
                screen.onScreen {
                    val whole = brightView()
                    whole.document = MarkdownDocument(text).apply { finish() }
                    whole.layoutAt()
                    val places = { view: MarkdownView ->
                        view.document!!.core.allPlaces().map { it.top to it.height }
                    }
                    assertEquals(places(whole), places(view), "Seed $seed")
                    assertEquals(whole.height, view.height, "Seed $seed")
                }
            }
        }
    }

    private fun viewOf(text: String): MarkdownView {
        lateinit var view: MarkdownView
        val text = documentOf(text)
        onMainThread { view = brightView().apply { document = text } }
        return view
    }

    private fun documentOf(text: String): MarkdownDocument {
        lateinit var document: MarkdownDocument
        onMainThread { document = MarkdownDocument(text).withWorkers(workers) }
        return document
    }

    private fun wholeHeight(text: String, width: Int = VIEW_WIDTH): Int {
        val view = brightView()
        view.document = MarkdownDocument(text)
        return view.layoutAt(width).height
    }

    /** Gives a scroll view the room for a bar at its top, under which the text also shows. */
    private fun ScrollView.underABar(): ScrollView = apply {
        setPadding(0, 250, 0, 0)
        clipToPadding = false
    }

    /**
     * Scrolls into a paragraph of [numberedText], and returns the first word of the first whole line
     * that the reader sees.
     *
     * Two lines of the paragraph lie above that line, and the lower one shows in part. A test follows only its first word, because
     * the other words can move to other lines at another width.
     *
     * @param quarters How far down in the numbers the line lies, where 4 is their last line.
     */
    private fun TestScreen<ScrollView>.scrollToWord(
        view: MarkdownView,
        quarters: Int = 3,
        parent: ScrollView = scrollView,
    ): List<Int> {
        runJobs()
        val lines = onScreen { view.words().entries.groupBy({ it.value }, { it.key }) }
        val baselines = lines.keys.sorted()
        val lineHeight = baselines.zipWithNext { upper, lower -> lower - upper }.min()
        val paragraphs = baselines.windowed(3).filter { it[2] - it[0] == 2 * lineHeight }
        val baseline = paragraphs[(paragraphs.size - 1) * quarters / 4].last()
        frame { parent.scrollTo(0, view.top + baseline - lineHeight * 5 / 4) }
        return lines.getValue(baseline).first()
    }

    /** Returns how far the baseline of a word lies below the top of the scroll view around it. */
    private fun MarkdownView.distanceToTop(word: List<Int>): Int {
        val scrollView = generateSequence(parent) { it.parent }.first { it is ScrollView } as View
        val tops =
            listOf(this, scrollView).map { IntArray(2).also(it::getLocationInWindow).last() }
        return tops[0] - tops[1] + textTop + words().getValue(word)
    }

    /**
     * Returns the baselines of the numbers in [numberedText], each by the glyphs of its digits.
     *
     * It leaves out the other words, because they repeat.
     */
    private fun MarkdownView.words(): Map<List<Int>, Int> {
        val core = document!!.core
        val words = mutableListOf<Pair<List<Int>, Int>>()
        for (fragment in core.allPlaces()) {
            for ((baseline, glyphs) in core.drawing(fragment).lines()) {
                words += glyphs.chunked(6).map { it.take(5) to fragment.top + baseline }
            }
        }
        return words
            .groupBy({ it.first }, { it.second })
            .filterValues { it.size == 1 }
            .mapValues { it.value.single() }
    }

    /** Returns the glyphs of each line in a drawing that holds nothing else, by their baseline. */
    private fun ByteBuffer.lines(): Map<Int, List<Int>> {
        val lines = mutableMapOf<Int, List<Int>>()
        while (hasRemaining()) {
            assertEquals(GLYPHS, getInt())
            repeat(2) { getInt() }
            val ids = List(getInt()) { getInt() }
            val baselines = ids.map { getFloat().let { getFloat().toInt() } }
            for ((baseline, line) in baselines.zip(ids).groupBy({ it.first }, { it.second })) {
                lines[baseline] = lines[baseline].orEmpty() + line
            }
        }
        return lines
    }

    /** Runs every job and waits until the scroll view has caught up. */
    private fun TestScreen<*>.runJobs() {
        onScreen { while (workers.runJob()) Unit }
        rest()
    }

    private companion object {
        /** The kind of a run of glyphs in a drawing, as `DrawingPlayer` reads it. */
        const val GLYPHS = 0

        /** Returns a text that gets longer than estimated, because its first letters are narrow. */
        fun growingText(): String =
            "ill lit till ".repeat(80) + "\n\n" + "${"WWW MMM ".repeat(80)}\n\n".repeat(80)

        /** Returns numbers of five digits, between paragraphs whose estimated heights are wrong. */
        fun numberedText(paragraphs: Int = 45): String =
            (1..paragraphs).joinToString("\n\n") { number ->
                when (number % 3) {
                    0 -> "ill lit till ".repeat(40)
                    1 -> "WWW MMM ".repeat(40)
                    else -> (1..40).joinToString(" ") { "${10_000 + 100 * number + it}" }
                }
            }

        /**
         * Returns a text whose estimated heights are wrong, because its letters are narrow in some
         * paragraphs and wide in others.
         */
        fun longText(paragraphs: Int = 60): String =
            (1..paragraphs).joinToString("\n\n") { number ->
                when (number % 6) {
                    0 -> "## Heading $number"
                    1 -> "$number " + "ill lit till ".repeat(20 + number % 30)
                    2 -> "$number " + "WWW MMM ".repeat(20 + number % 25)
                    3 -> "- $number\n- " + "WM ".repeat(30) + "\n  - il"
                    4 -> "> $number " + "it is still ".repeat(30)
                    else -> "```\nval number = $number\n```"
                }
            }
    }
}
