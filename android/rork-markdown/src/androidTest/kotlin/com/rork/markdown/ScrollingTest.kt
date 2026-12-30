package com.rork.markdown

import android.content.Context
import android.view.View
import android.view.View.MeasureSpec.EXACTLY
import android.view.View.MeasureSpec.makeMeasureSpec
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.ViewTreeObserver
import android.widget.BaseAdapter
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ListView
import android.widget.ScrollView
import com.rork.markdown.drawing.Drawing.Layer
import com.rork.markdown.frames.SkippedFrames
import java.nio.ByteBuffer
import kotlin.math.abs
import kotlin.random.Random
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotEquals
import kotlin.test.assertNotNull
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
        TestScreen { it.listOf(view) }.use { screen ->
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
    fun aTextThatComesInFromAboveMovesNothingBelowIt() {
        val narrow = "ill lit till ".repeat(20)
        val texts = listOf(longText(8) to 500, "1 $narrow\n\n2 $narrow" to 900, narrow to 700)
        for ((text, distance) in texts) {
            for (isList in listOf(false, true)) {
                val above = viewOf(text)
                val view = viewOf(longText())
                val create = { context: Context ->
                    val header = View(context).apply { minimumHeight = 3_000 }
                    context.scrollingViewOf(isList, header, above, view)
                }
                TestScreen(create).use { screen ->
                    screen.scrollInto(view, 0, row = 2)
                    val before = screen.onScreen(view::shownText)
                    screen.frame { screen.scrollView.scrollDown(-distance) }
                    val after = screen.onScreen(view::shownText)
                    assertEquals(setOf(distance), moves(before, after), "In a list: $isList")
                    screen.onScreen {
                        assertFalse(above.showsEstimate())
                        assertTrue(above.shownText().isNotEmpty())
                    }
                    screen.rest()
                    screen.onScreen { assertEquals(after, view.shownText()) }
                }
            }
        }
    }

    @Test
    fun aViewWithAMinimumHeightComesInFromAboveAndMovesNothing() {
        val above = viewOf("ill lit till ".repeat(20))
        val view = viewOf(longText())
        lateinit var header: View
        onMainThread {
            header = View(view.context).apply { minimumHeight = 3_000 }
            above.minimumHeight = 700
        }
        TestScreen(header, above, view).use { screen ->
            screen.scrollInto(view, 0)
            val before = screen.onScreen(view::shownText)
            screen.frame { screen.scrollView.scrollBy(0, -800) }
            screen.rest()
            assertEquals(setOf(800), moves(before, screen.onScreen(view::shownText)))
        }
    }

    @Test
    fun anotherDocumentOnTheScreenStartsAtItsTop() {
        val upper = viewOf("A short text.")
        val lower = viewOf(longText())
        val next = documentOf("WWW MMM ".repeat(60))
        TestScreen(upper, lower).use { screen ->
            screen.frame { upper.document = next }
            screen.rest()
            screen.onScreen {
                assertEquals(0, upper.textTop)
                assertEquals(0, screen.scrollView.scrollY)
            }
        }
    }

    @Test
    fun aReaderWhoComesToTheStartOfATextSeesItMoveByTheirScrollOnly() {
        for (text in listOf(growingText(30, isNumbered = true), shrinkingText(30))) {
            for (isList in listOf(false, true)) {
                val above = viewOf(longText())
                val view = viewOf(text)
                TestScreen { it.scrollingViewOf(isList, above, view) }.use { screen ->
                    screen.scrollInto(view, 4_000)
                    screen.frame { while (workers.runJob()) Unit }
                    assertNotEquals(0, screen.onScreen { view.textTop })
                    val isAboveShown = { above.isAttachedToWindow && above.visiblePart() != null }
                    while (!screen.onScreen(isAboveShown)) {
                        val before = screen.onScreen(view::shownText)
                        screen.frame { screen.scrollView.scrollDown(-300) }
                        repeat(3) { screen.idleFrame() }
                        val moves = moves(before, screen.onScreen(view::shownText))
                        assertEquals(setOf(300), moves, "In a list: $isList")
                    }
                    screen.onScreen { assertEquals(0, view.textTop) }
                }
            }
        }
    }

    @Test
    fun aFlingPastTheStartOfATextMovesNoTextBack() {
        val above = viewOf(longText())
        val view = viewOf(shrinkingText(10))
        TestScreen(above, view).use { screen ->
            screen.scrollInto(view, 2_300)
            screen.frame { while (workers.runJob()) Unit }
            val room = screen.onScreen { view.textTop }
            assertTrue(room in 300..700)
            screen.scrollInto(view, room + 300)
            var text = screen.onScreen(view::shownText)
            screen.afterDrawing = {
                val nextText = view.shownText()
                val moves = moves(text, nextText)
                assertTrue(moves.all { it >= 0 }, "$moves")
                text = nextText
            }
            screen.frame { screen.scrollView.fling(-3_000) }
            screen.rest()
            screen.onScreen { assertEquals(0, view.textTop) }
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

    /** The baseline of the line moves with the size of its letters, so only its top stays. */
    @Test
    fun aNewStyleKeepsTheLineAtTheTopOfTheScreen() {
        val spaced = MarkdownStyle { blockSpacing = 40f }
        val sizes = listOf(30f, 12f).map { MarkdownStyle { text.size = it } }
        TestScreen<ViewGroup> { it.scrollViewOf() }.use { screen ->
            for (isInList in listOf(false, true)) {
                val view = viewOf(numberedText())
                screen.show { if (isInList) it.listOf(view) else it.scrollViewOf(view) }
                val word = screen.scrollToWord(view)
                val distance = screen.onScreen { view.distanceToTop(word) }
                for (style in listOf(spaced) + sizes + spaced) {
                    screen.frame { view.style = style }
                    val shown = screen.onScreen { view.distanceToTop(word) }
                    if (style == spaced) assertEquals(distance, shown)
                    screen.runJobs()
                    assertEquals(shown, screen.onScreen { view.distanceToTop(word) }, "$style")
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

    /**
     * The end of the other text is above the screen or under a bar. That text gets another height at
     * the new width too, and new text in the same frame.
     */
    @Test
    fun aNewWidthKeepsTheLineBelowAnotherText() {
        TestScreen { it.scrollViewOf() }.use { screen ->
            for (paragraphs in listOf(2, 90)) {
                for (hasBar in listOf(false, true)) {
                    for (joinsLater in listOf(false, true)) {
                        val upper = viewOf(numberedText(paragraphs))
                        val lower = viewOf(numberedText().substringAfter("\n\n"))
                        screen.showBelow(upper, lower, hasBar, joinsLater)
                        val word = screen.scrollToWord(lower, quarters = 0)
                        val distance = screen.onScreen { lower.distanceToTop(word) }
                        for (width in listOf(VIEW_WIDTH / 2, VIEW_WIDTH, VIEW_WIDTH / 3)) {
                            val case = "$paragraphs, bar $hasBar, later $joinsLater, width $width"
                            screen.afterDrawing = {
                                assertEquals(distance, lower.distanceToTop(word), case)
                                assertFalse(upper.showsEstimate() || lower.showsEstimate(), case)
                            }
                            screen.frame {
                                upper.document!!.append("\n\n" + numberedText(3))
                                screen.setWidth(width)
                            }
                            screen.runJobs()
                        }
                        screen.afterDrawing = {}
                    }
                }
            }
        }
    }

    /**
     * A view gets its whole height ten frames after a change, here just before or after the width.
     */
    @Test
    fun aNewWidthKeepsTheLineWhenATextAboveGetsItsWholeHeight() {
        TestScreen { it.scrollViewOf() }.use { screen ->
            for (frame in 8..13) {
                val upper = viewOf(numberedText(3))
                val lower = viewOf(numberedText())
                screen.showBelow(upper, lower, hasBar = false, joinsLater = true)
                val word = screen.scrollToWord(lower, quarters = 0)
                val distance = screen.onScreen { lower.distanceToTop(word) }
                screen.afterDrawing = {
                    assertEquals(distance, lower.distanceToTop(word), "Frame $frame")
                }
                screen.onScreen {
                    upper.document!!.append("\n\n" + numberedText())
                    while (workers.runJob()) Unit
                }
                screen.frames { step ->
                    if (step == frame) screen.setWidth(VIEW_WIDTH / 2)
                    step < frame
                }
                screen.runJobs()
                screen.afterDrawing = {}
            }
        }
    }

    /**
     * The line comes to the start of its text, so the end of the text above shows between it and the
     * bar. In some of the texts, the scroll view first comes to its end before the line is there, or
     * the text is too short for it.
     */
    @Test
    fun aWiderWindowKeepsALineNearTheStartAndTheEndOfAText() {
        TestScreen { it.scrollViewOf() }.use { screen ->
            for (lines in 7..11) {
                val upper = viewOf(numberedText(3))
                val lower = viewOf(shortNumbers(lines))
                screen.show(VIEW_WIDTH / 3) { it.scrollViewOf(upper, lower).underABar() }
                val word = screen.scrollToWord(lower, quarters = 0)
                val distance = screen.onScreen { lower.distanceToTop(word) }
                screen.afterDrawing = {
                    val isAtEnd = !screen.scrollView.canScrollVertically(1)
                    val movedDown = lower.distanceToTop(word) - distance
                    assertTrue(if (isAtEnd) movedDown >= 0 else movedDown == 0, "$lines: $movedDown")
                }
                screen.frame { screen.setWidth(VIEW_WIDTH) }
                screen.runJobs()
                screen.afterDrawing = {}
            }
        }
    }

    /**
     * The estimated height of the text below is too low or too high. With all of its height, the
     * line can come to its place in some of the texts and at least closer to it in the others.
     */
    @Test
    fun aWiderWindowKeepsALineNearTheEndAboveAnotherText() {
        TestScreen { it.scrollViewOf() }.use { screen ->
            for (count in 2..18 step 2) {
                val upper = viewOf(numberedText(44))
                val lower = viewOf(wideWords(count))
                screen.show(VIEW_WIDTH / 3) { it.scrollViewOf(upper, lower) }
                val word = screen.scrollToWord(upper, quarters = 4)
                val distance = screen.onScreen { upper.distanceToTop(word) }
                val places = mutableSetOf<Int>()
                screen.afterDrawing = {
                    val movedDown = upper.distanceToTop(word) - distance
                    val isAtEnd = !screen.scrollView.canScrollVertically(1)
                    assertTrue(if (isAtEnd) movedDown >= 0 else movedDown == 0, "$count: $movedDown")
                    places += movedDown
                }
                screen.frame { screen.setWidth(VIEW_WIDTH) }
                screen.runJobs()
                screen.afterDrawing = {}
                assertEquals(1, places.size, "$count: $places")
            }
        }
    }

    /** Both scroll views first come to their ends before their lines are there. */
    @Test
    fun aWiderWindowKeepsTheLinesOfTwoScrollViewsBesideEachOther() {
        TestScreen { LinearLayout(it) }.use { screen ->
            for (count in 2..10 step 2) {
                val views = List(2) { viewOf(numberedText(44) + "\n\n" + wideWords(count)) }
                lateinit var parents: List<ScrollView>
                screen.show(VIEW_WIDTH / 2) { context ->
                    parents = views.map { context.scrollViewOf(it) }
                    val halfWidth = LinearLayout.LayoutParams(0, MATCH_PARENT, 1f)
                    LinearLayout(context).apply { for (view in parents) addView(view, halfWidth) }
                }
                val words = views.zip(parents) { view, parent ->
                    screen.scrollToWord(view, quarters = 4, parent)
                }
                val distances = { views.zip(words) { view, word -> view.distanceToTop(word) } }
                val before = screen.onScreen(distances)
                screen.afterDrawing = {
                    for ((pane, now) in distances().withIndex()) {
                        val isAtEnd = !parents[pane].canScrollVertically(1)
                        val movedDown = now - before[pane]
                        val case = "$count, pane $pane: $movedDown"
                        assertTrue(if (isAtEnd) movedDown >= 0 else movedDown == 0, case)
                    }
                }
                screen.frame { screen.setWidth(VIEW_WIDTH) }
                screen.runJobs()
                screen.afterDrawing = {}
            }
        }
    }

    /**
     * A finger can scroll while a pane beside the text opens, and the scroll view can move the
     * other way. An app can also show another text for one frame and then come back to the same
     * place.
     */
    @Test
    fun aScrollBeforeANewWidthCounts() {
        val views = List(2) { viewOf(numberedText()) }
        TestScreen(*views.toTypedArray()).use { screen ->
            val widths = listOf(VIEW_WIDTH / 2, VIEW_WIDTH, VIEW_WIDTH / 3)
            for ((width, movedUp) in widths.zip(listOf(10, 0, 10))) {
                val word = screen.scrollToWord(views[0])
                val distance = screen.onScreen { views[0].distanceToTop(word) - movedUp }
                val offset = screen.onScreen { screen.scrollView.scrollY + movedUp }
                if (movedUp == 0) {
                    screen.frame { screen.scrollView.scrollTo(0, views[1].top + 100) }
                }
                screen.frame {
                    screen.scrollView.scrollTo(0, offset)
                    screen.scrollView.translationY = movedUp.toFloat()
                    screen.setWidth(width)
                    screen.afterDrawing = {
                        assertEquals(distance, views[0].distanceToTop(word), "Width $width")
                    }
                }
                screen.runJobs()
                screen.afterDrawing = {}
            }
        }
    }

    /**
     * The narrow window makes the text above the line higher than estimated. The window gets wider
     * again before the scroll view has moved for that, and the text above is not as high there. A
     * finger scrolls in the same frame.
     */
    @Test
    fun aWiderWindowKeepsTheLineWhileItsTextWaitsForItsWholeHeight() {
        val upper = viewOf(numberedText())
        val lower = viewOf(growingText(20) + "\n\n" + numberedText())
        TestScreen(upper, lower, viewOf(longText())).use { screen ->
            screen.runJobs()
            val word = screen.scrollToWord(lower, quarters = 0)
            var distance = screen.onScreen { lower.distanceToTop(word) }
            screen.afterDrawing = { assertEquals(distance, lower.distanceToTop(word)) }
            screen.frame { screen.setWidth(VIEW_WIDTH / 3) }
            screen.onScreen { while (workers.runJob()) Unit }
            screen.onScreen {
                distance += 10
                screen.scrollView.scrollBy(0, -10)
                screen.setWidth(VIEW_WIDTH)
            }
            screen.runJobs()
        }
    }

    /** The end of the text above comes into view with the line, as in a window that gets wider. */
    @Test
    fun aTurnKeepsALineNearTheStartOfAText() {
        val documents = listOf(numberedText(3), shortNumbers(11)).map(::documentOf)
        lateinit var views: List<MarkdownView>
        val create = { context: Context ->
            views = documents.map { text -> MarkdownView(context).apply { document = text } }
            context.scrollViewOf(*views.toTypedArray()).underABar()
        }
        TestScreen(create).use { screen ->
            screen.turn(VIEW_WIDTH / 3, create)
            val word = screen.scrollToWord(views[1], quarters = 0)
            val distance = screen.onScreen { views[1].distanceToTop(word) }
            screen.afterDrawing = { assertEquals(distance, views[1].distanceToTop(word)) }
            screen.turn(VIEW_WIDTH, create)
            screen.runJobs()
        }
    }

    /** Some layouts measure a view at one width to find the one that they give it. */
    @Test
    fun aMeasurementAtAnotherWidthTakesNoScrollBack() {
        val view = viewOf(numberedText())
        val create = { context: Context ->
            val parent =
                object : FrameLayout(context) {
                    override fun onMeasure(width: Int, height: Int) {
                        super.onMeasure(makeMeasureSpec(VIEW_WIDTH / 2, EXACTLY), height)
                        super.onMeasure(width, height)
                    }
                }
            parent.addView(view, MATCH_PARENT, WRAP_CONTENT)
            context.scrollViewOf(parent)
        }
        TestScreen(create).use { screen ->
            val word = screen.scrollToWord(view)
            val distance = screen.onScreen { view.distanceToTop(word) }
            screen.frame {
                screen.scrollView.scrollBy(0, 30)
                view.requestLayout()
            }
            screen.onScreen { assertEquals(distance - 30, view.distanceToTop(word)) }
        }
    }

    /**
     * With the line in the upper row, the lower one leaves the list for a moment and comes back
     * while the list scrolls.
     */
    @Test
    fun aNewWidthKeepsTheLineInAList() {
        TestScreen { it.listOf() }.use { screen ->
            for ((row, quarters) in listOf(0 to 3, 1 to 0)) {
                val views = listOf(numbers(1), numberedText().substringAfter("\n\n")).map(::viewOf)
                screen.show { it.listOf(*views.toTypedArray()).underABar() }
                val word = screen.scrollToWord(views[row], quarters)
                val distance = screen.onScreen { views[row].distanceToTop(word) }
                for (width in listOf(VIEW_WIDTH / 2, VIEW_WIDTH)) {
                    screen.afterDrawing = {
                        val case = "Row $row, width $width"
                        assertEquals(distance, views[row].distanceToTop(word), case)
                    }
                    screen.frame { screen.setWidth(width) }
                    screen.runJobs()
                }
                screen.afterDrawing = {}
            }
        }
    }

    /** The padding below the upper text shows, but nothing of the text itself. */
    @Test
    fun aNewWidthKeepsATextBelowThePaddingOfAnotherOne() {
        val views = listOf(numberedText(3), numberedText().substringAfter("\n\n")).map(::viewOf)
        TestScreen { it.scrollViewOf(*views.toTypedArray()) }.use { screen ->
            screen.frame { views[0].setPadding(0, 0, 0, 200) }
            screen.runJobs()
            screen.frame { screen.scrollView.scrollTo(0, views[1].top - 100) }
            for (width in listOf(VIEW_WIDTH / 3, VIEW_WIDTH)) {
                screen.afterDrawing = { assertEquals(100, views[1].textStart(), "Width $width") }
                screen.frame { screen.setWidth(width) }
                screen.runJobs()
            }
        }
    }

    /** An app can give the text more room without another width of the view. */
    @Test
    fun aNewPaddingKeepsTheLine() {
        val view = viewOf(numberedText())
        TestScreen(view).use { screen ->
            screen.frame { view.setPadding(VIEW_WIDTH / 2, 300, 0, 0) }
            val word = screen.scrollToWord(view)
            val distance = screen.onScreen { view.distanceToTop(word) }
            screen.afterDrawing = { assertEquals(distance, view.distanceToTop(word)) }
            screen.frame { view.setPadding(0, 0, 0, 0) }
            screen.runJobs()
        }
    }

    /** The bar above the text can get another height with the width, as when the screen turns. */
    @Test
    fun aNewWidthWithAnotherBarKeepsTheLineBelowTheBar() {
        TestScreen { it.scrollViewOf() }.use { screen ->
            for (quarters in listOf(0, 3)) {
                val view = viewOf(numbers(1) + "\n\n" + numberedText())
                screen.show { it.scrollViewOf(view).underABar() }
                val word = screen.scrollToWord(view, quarters)
                val distance = screen.onScreen { view.distanceToTop(word) }
                for ((width, bar) in listOf(VIEW_WIDTH / 2 to 50, VIEW_WIDTH to 250)) {
                    screen.afterDrawing = {
                        val case = "Quarter $quarters, bar $bar"
                        assertEquals(distance + bar - 250, view.distanceToTop(word), case)
                    }
                    screen.frame {
                        screen.scrollView.setPadding(0, bar, 0, 0)
                        screen.setWidth(width)
                    }
                    screen.runJobs()
                }
                screen.afterDrawing = {}
            }
        }
    }

    /** A panel can move the scroll view in the window while the end of another view shows. */
    @Test
    fun aNewWidthKeepsTheTextOfAScrollViewThatMoves() {
        val view = viewOf(numberedText())
        val create = { context: Context ->
            val header =
                object : View(context) {
                    override fun onMeasure(width: Int, height: Int) =
                        setMeasuredDimension(MeasureSpec.getSize(width), 500)
                }
            context.scrollViewOf(header, view)
        }
        TestScreen(create).use { screen ->
            screen.frame { screen.scrollView.scrollTo(0, 400) }
            screen.afterDrawing = { assertEquals(400, screen.scrollView.scrollY) }
            screen.frame {
                screen.scrollView.translationY = 60f
                screen.setWidth(VIEW_WIDTH / 2)
            }
            screen.runJobs()
        }
    }

    /** The scroll view waits for another layout before it can show the line in its place. */
    @Test
    fun anAppThatScrollsBeforeTheNextLayoutWins() {
        val views = listOf(numberedText(44), wideWords(4)).map(::viewOf)
        TestScreen(*views.toTypedArray()).use { screen ->
            screen.frame { screen.setWidth(VIEW_WIDTH / 3) }
            screen.scrollToWord(views[0], quarters = 4)
            screen.afterDrawing = { assertEquals(123, screen.scrollView.scrollY) }
            screen.frame {
                val frames = screen.scrollView.viewTreeObserver
                frames.addOnPreDrawListener(
                    object : ViewTreeObserver.OnPreDrawListener {
                        override fun onPreDraw(): Boolean {
                            screen.scrollView.viewTreeObserver.removeOnPreDrawListener(this)
                            screen.scrollView.scrollTo(0, 123)
                            return true
                        }
                    },
                )
                screen.setWidth(VIEW_WIDTH)
            }
            screen.idleFrame()
        }
    }

    /** The end moves up with the app's place when the text is shorter than its estimate. */
    @Test
    fun anAppThatScrollsAtANewWidthWins() {
        TestScreen { it.scrollViewOf() }.use { screen ->
            for (toEnd in listOf(false, true)) {
                val view = viewOf(numberedText())
                screen.show { it.scrollViewOf(view) }
                val scrollView = screen.scrollView
                screen.scrollToWord(view)
                var place: Int? = null
                screen.onScreen {
                    view.addOnLayoutChangeListener {
                        _, left, _, right, bottom, oldLeft, _, oldRight, _ ->
                        if (right - left != oldRight - oldLeft) {
                            scrollView.scrollTo(0, if (toEnd) bottom else 123)
                            place = scrollView.scrollY
                        }
                    }
                }
                screen.afterDrawing = {
                    val isAtEnd = toEnd && !scrollView.canScrollVertically(1)
                    if (!isAtEnd) assertEquals(place, scrollView.scrollY, "End $toEnd")
                }
                screen.frame { screen.setWidth(VIEW_WIDTH / 2) }
                screen.idleFrame()
                screen.afterDrawing = {}
            }
        }
    }

    /**
     * On the way to the end, the first row leaves the list.
     *
     * The end moves up with the app's place when the text is shorter than its estimate.
     */
    @Test
    fun anAppThatScrollsAListAtANewWidthWins() {
        TestScreen { it.listOf() }.use { screen ->
            for (toEnd in listOf(false, true)) {
                val views = listOf("A short text.", numberedText(9)).map(::viewOf)
                screen.show { it.listOf(*views.toTypedArray()) }
                screen.runJobs()
                screen.frame { screen.scrollView.scrollListBy(30) }
                val list = screen.scrollView
                val firstRow = views[if (toEnd) 1 else 0]
                var place: Int? = null
                screen.onScreen {
                    list.addOnLayoutChangeListener {
                        _, left, _, right, _, oldLeft, _, oldRight, _ ->
                        if (right - left != oldRight - oldLeft) {
                            repeat(if (toEnd) 40 else 1) { list.scrollListBy(if (toEnd) 900 else 9) }
                            assertEquals(toEnd, !list.canScrollList(1))
                            place = firstRow.top
                        }
                    }
                }
                screen.afterDrawing = {
                    val isAtEnd = toEnd && !list.canScrollList(1)
                    if (!isAtEnd) assertEquals(place, firstRow.top, "End $toEnd")
                }
                screen.frame { screen.setWidth(VIEW_WIDTH / 2) }
                screen.idleFrame()
                screen.afterDrawing = {}
            }
        }
    }

    /** The place of the reader in the inner scroll view says nothing about the outer one. */
    @Test
    fun aScrollViewThatNoLongerScrollsLeavesTheOneAroundItInItsPlace() {
        val texts = listOf(numbers(1), numberedText()).map(::viewOf)
        lateinit var inner: ScrollView
        val create = { context: Context ->
            inner = context.scrollViewOf(texts[0])
            val frame = FrameLayout(context)
            frame.addView(inner, MATCH_PARENT, 800)
            context.scrollViewOf(frame, texts[1])
        }
        TestScreen(create).use { screen ->
            screen.frame { screen.setWidth(VIEW_WIDTH / 2) }
            screen.frame { inner.scrollTo(0, 300) }
            screen.afterDrawing = { assertEquals(0, screen.scrollView.scrollY) }
            screen.frame { screen.setWidth(VIEW_WIDTH) }
            screen.runJobs()
            screen.onScreen { assertEquals(0, inner.scrollY) }
        }
    }

    /**
     * Neither the view nor the text that it showed before keeps the place of the reader. An app can
     * change the text before the layout or in it, before or after the view has its new width.
     */
    @Test
    fun anotherTextAtANewWidthLeavesTheScrollViewInItsPlace() {
        TestScreen { it.scrollViewOf() }.use { screen ->
            for (case in listOf("before", "in the header", "in the view")) {
                val view = viewOf(longText())
                lateinit var header: View
                screen.show { context ->
                    header = View(context)
                    context.scrollViewOf(header, view)
                }
                val text = screen.onScreen { view.document }
                val nextText = documentOf(numberedText())
                screen.frame { view.document = nextText }
                screen.scrollToWord(view, quarters = 1)
                val offset = screen.onScreen { screen.scrollView.scrollY }
                screen.afterDrawing = { assertEquals(offset, screen.scrollView.scrollY, case) }
                screen.frame {
                    if (case == "before") {
                        view.document = text
                    } else {
                        val listening = if (case == "in the view") view else header
                        listening.addOnLayoutChangeListener { _, _, _, _, _, _, _, _, _ ->
                            view.document = text
                        }
                    }
                    screen.setWidth(VIEW_WIDTH / 2)
                }
                screen.idleFrame()
                screen.afterDrawing = {}
                assertNull(nextText.earlierStart, case)
            }
        }
    }

    /** The line cannot come to its place, because the header above it is lower in a wide window. */
    @Test
    fun aWiderWindowLaysOutNoTextFarBelowTheScreen() {
        val views = List(2) { viewOf(numberedText()) }
        val create = { context: Context ->
            val header =
                object : View(context) {
                    override fun onMeasure(width: Int, height: Int) {
                        val size = MeasureSpec.getSize(width)
                        setMeasuredDimension(size, if (size < VIEW_WIDTH) 200 else 50)
                    }
                }
            context.scrollViewOf(header, *views.toTypedArray())
        }
        TestScreen(create).use { screen ->
            screen.frame { screen.setWidth(VIEW_WIDTH / 2) }
            screen.runJobs()
            screen.frame { screen.scrollView.scrollTo(0, 100) }
            screen.frame { screen.setWidth(VIEW_WIDTH) }
            screen.onScreen {
                assertEquals(0, screen.scrollView.scrollY)
                assertFalse(views[0].showsEstimate())
                assertTrue(views[1].document!!.core.needsLayout(0, TestScreen.SCREEN_HEIGHT))
            }
        }
    }

    /**
     * A scroll view in a fling goes to a place of its own in each frame and takes back any other
     * move. This one does so by the same distance each time, on a fast and on a slow device.
     */
    @Test
    fun aNewWidthInAFlingKeepsTheLine() {
        val view = viewOf(numberedText())
        var place: Int? = null
        val create = { context: Context ->
            object : ScrollView(context) {
                override fun computeScroll() {
                    place?.let { scrollTo(0, it) }
                }
            }
                .apply { addView(view) }
        }
        TestScreen(create).use { screen ->
            val word = screen.scrollToWord(view)
            val start = screen.onScreen { screen.scrollView.scrollY }
            var distance = screen.onScreen { view.distanceToTop(word) }
            screen.afterDrawing = { assertEquals(distance, view.distanceToTop(word)) }
            screen.frames { step ->
                if (step < 6) {
                    if (step == 2) screen.setWidth(VIEW_WIDTH / 3) else distance -= 10
                    place = start + 10 * (step + 1)
                }
                step < 6
            }
            place = null
            screen.runJobs()
        }
    }

    @Test
    fun severalTextsMoveTheScrollViewInOneFrame() {
        val upper = List(2) { viewOf("A short text.") }
        val lower = viewOf(numberedText())
        TestScreen(lower).use { screen ->
            val content = screen.scrollView.getChildAt(0) as ViewGroup
            screen.frame { for (view in upper) content.addView(view, 0, lower.layoutParams) }
            val word = screen.scrollToWord(lower)
            val distance = screen.onScreen { lower.distanceToTop(word) }
            val start = screen.onScreen { screen.scrollView.scrollY }
            val offsets = mutableSetOf<Int>()
            screen.afterDrawing = {
                assertEquals(distance, lower.distanceToTop(word))
                offsets += screen.scrollView.scrollY
            }
            val growth = screen.onScreen {
                val height = wholeHeight("A short text.\n\n" + growingText())
                for (view in upper) view.document!!.append("\n\n" + growingText())
                2 * height - upper.sumOf { it.height }
            }
            screen.runJobs()
            assertEquals(setOf(start + growth), offsets)
        }
    }

    /** The text above the inner scroll view moves it in the window while its own texts grow. */
    @Test
    fun aTextAboveAScrollViewMovesNothingInsideIt() {
        val texts = listOf("A short text.", "A short text.", numberedText()).map(::viewOf)
        lateinit var inner: ScrollView
        val create = { context: Context ->
            inner = context.scrollViewOf(texts[1], texts[2])
            val frame = FrameLayout(context)
            frame.addView(inner, MATCH_PARENT, TestScreen.SCREEN_HEIGHT)
            context.scrollViewOf(frame)
        }
        TestScreen(create).use { screen ->
            val content = screen.scrollView.getChildAt(0) as ViewGroup
            screen.frame { content.addView(texts[0], 0) }
            screen.frame { screen.scrollView.scrollTo(0, texts[0].height) }
            val word = screen.scrollToWord(texts[2], parent = inner)
            val distances = {
                val innerTop = IntArray(2).also(inner::getLocationInWindow).last()
                innerTop to texts[2].distanceToTop(word)
            }
            val before = screen.onScreen(distances)
            screen.afterDrawing = { assertEquals(before, distances()) }
            screen.onScreen {
                for (view in texts.take(2)) view.document!!.append("\n\n" + growingText())
            }
            screen.runJobs()
        }
    }

    /**
     * Shows two texts below each other.
     *
     * @param joinsLater Whether the upper view comes into the window after the lower one, and so
     *   also hears later of each layout and each frame.
     */
    private fun TestScreen<ScrollView>.showBelow(
        upper: MarkdownView,
        lower: MarkdownView,
        hasBar: Boolean,
        joinsLater: Boolean,
    ) {
        show { context ->
            val views = if (joinsLater) arrayOf(lower) else arrayOf(upper, lower)
            context.scrollViewOf(*views).apply { if (hasBar) underABar() }
        }
        val content = scrollView.getChildAt(0) as ViewGroup
        if (joinsLater) frame { content.addView(upper, 0, content.getChildAt(0).layoutParams) }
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

    /** The padding below the upper text shows, but nothing of the text itself. */
    @Test
    fun aTurnKeepsATextBelowThePaddingOfAnotherOne() {
        val texts = listOf(numberedText(3), numberedText().substringAfter("\n\n"))
        val documents = texts.map(::documentOf)
        lateinit var views: List<MarkdownView>
        val create = { context: Context ->
            views = documents.map { text -> MarkdownView(context).apply { document = text } }
            views[0].setPadding(0, 0, 0, 200)
            context.scrollViewOf(*views.toTypedArray())
        }
        TestScreen(create).use { screen ->
            screen.frame { screen.scrollView.scrollTo(0, views[1].top - 100) }
            for (width in listOf(VIEW_WIDTH / 3, VIEW_WIDTH)) {
                screen.afterDrawing = { assertEquals(100, views[1].textStart(), "Width $width") }
                screen.turn(width, create)
                screen.runJobs()
            }
        }
    }

    /** A list brings its rows back itself, also those whose text was in a scroll view before. */
    @Test
    fun aTurnThatShowsTheTextInAListMovesNoRow() {
        val document = documentOf(numberedText())
        val viewIn = { context: Context ->
            MarkdownView(context).also { it.document = document }
        }
        TestScreen<ViewGroup> { it.scrollViewOf(viewIn(it)) }.use { screen ->
            screen.frame { screen.scrollView.scrollTo(0, 500) }
            screen.turn(VIEW_WIDTH / 2) { it.listOf(viewIn(it)) }
            screen.runJobs()
            screen.onScreen { assertEquals(0, screen.scrollView.getChildAt(0).top) }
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

    /**
     * Keeps the window from drawing until the test asks for it, because the system can ask for a
     * drawing at any time, such as when the window gets the focus.
     */
    @Test
    fun aWindowLeavesOutAtMostOneFrameInARow() {
        val first = viewOf("First")
        val second = viewOf("Second")
        TestScreen(first, second).use { screen ->
            screen.rest()
            var canDraw = false
            screen.onScreen { first.viewTreeObserver.addOnPreDrawListener { canDraw } }
            val answers = {
                lateinit var answers: List<Boolean>
                screen.frames {
                    answers = listOf(first, second).map(SkippedFrames::skip)
                    false
                }
                answers
            }
            assertEquals(listOf(true, true), answers())
            assertEquals(listOf(false, false), answers())
            screen.frame {
                canDraw = true
                first.invalidate()
            }
            assertEquals(listOf(true, true), answers())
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

    private fun Context.scrollingViewOf(isList: Boolean, vararg views: View): ViewGroup =
        if (isList) listOf(*views) else scrollViewOf(*views)

    /** Scrolls until a height of a view is at the top of the scrolling view around it. */
    private fun TestScreen<out ViewGroup>.scrollInto(
        view: MarkdownView,
        height: Int,
        row: Int = 1,
    ) = frame {
        when (val scrollView = scrollView) {
            is ListView -> scrollView.setSelectionFromTop(row, -height)
            else -> scrollView.scrollTo(0, view.top + height)
        }
    }

    private fun ViewGroup.scrollDown(distance: Int) =
        if (this is ListView) scrollListBy(distance) else scrollBy(0, distance)

    /** Returns how far down each text moved that the screen showed both before and after. */
    private fun moves(before: Map<ByteBuffer, Int>, after: Map<ByteBuffer, Int>): Set<Int> =
        after.keys.intersect(before.keys).map { after[it]!! - before[it]!! }.toSet()

    private fun Context.listOf(vararg views: View): ListView {
        val rows =
            object : BaseAdapter() {
                override fun getCount(): Int = views.size

                override fun getItem(position: Int): Any = views[position]

                override fun getItemId(position: Int): Long = position.toLong()

                override fun getView(position: Int, row: View?, parent: ViewGroup): View =
                    views[position]
            }
        return ListView(this).apply {
            adapter = rows
            isSmoothScrollbarEnabled = false
        }
    }

    private fun wholeHeight(text: String, width: Int = VIEW_WIDTH): Int {
        val view = brightView()
        view.document = MarkdownDocument(text)
        return view.layoutAt(width).height
    }

    /** Gives a scrolling view the room for a bar at its top, under which the text also shows. */
    private fun <Container : ViewGroup> Container.underABar(): Container = apply {
        setPadding(0, 250, 0, 0)
        clipToPadding = false
    }

    /**
     * Scrolls into a paragraph of [numberedText], and returns the first word of the first whole line
     * that the reader sees.
     *
     * Two lines of the paragraph lie above that line, and the lower one shows in part. A test
     * follows only its first word, because the other words can move to other lines at another
     * width.
     *
     * @param quarters How far down in the numbers the line lies, where 4 is their last line.
     */
    private fun TestScreen<*>.scrollToWord(
        view: MarkdownView,
        quarters: Int = 3,
        parent: ViewGroup = scrollView,
    ): List<Int> {
        runJobs()
        val lines = onScreen { view.words().entries.groupBy({ it.value }, { it.key }) }
        val baselines = lines.keys.sorted()
        val lineHeight = baselines.zipWithNext { upper, lower -> lower - upper }.min()
        val paragraphs = baselines.windowed(3).filter { it[2] - it[0] == 2 * lineHeight }
        val baseline = paragraphs[(paragraphs.size - 1) * quarters / 4].last()
        val top = view.textTop + baseline - lineHeight * 5 / 4
        frame {
            if (parent is ListView) {
                var distance = view.top + top - parent.paddingTop
                while (distance != 0) {
                    val step = distance.coerceIn(-parent.height / 2, parent.height / 2)
                    parent.scrollListBy(step)
                    distance -= step
                }
            } else {
                parent.scrollTo(0, view.top + top)
            }
        }
        return lines.getValue(baseline).first()
    }

    /** Returns how far the baseline of a word lies below the top of the scrolling view around it. */
    private fun MarkdownView.distanceToTop(word: List<Int>): Int =
        textStart() + words().getValue(word)

    /** Returns how far the text starts below the top of the scrolling view around it. */
    private fun MarkdownView.textStart(): Int {
        val parents = generateSequence(parent) { it.parent }
        val scrollView = parents.first { it is ScrollView || it is ListView } as View
        val tops =
            listOf(this, scrollView).map { IntArray(2).also(it::getLocationInWindow).last() }
        return tops[0] - tops[1] + textTop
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
            for ((baseline, glyphs) in core.drawing(fragment)[Layer.CONTENT].lines()) {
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
        fun growingText(paragraphs: Int = 80, isNumbered: Boolean = false): String =
            "ill lit till ".repeat(80) +
                (1..paragraphs).joinToString("") { number ->
                    "\n\n" + (if (isNumbered) "$number " else "") + "WWW MMM ".repeat(80)
                }

        /** Returns a text that gets shorter than estimated, because its first letters are wide. */
        fun shrinkingText(paragraphs: Int): String =
            "WWW MMM ".repeat(20) +
                (1..paragraphs).joinToString("") { "\n\n$it " + "ill lit till ".repeat(40) }

        /** Returns numbers of five digits, between paragraphs whose estimated heights are wrong. */
        fun numberedText(paragraphs: Int = 45): String =
            (1..paragraphs).joinToString("\n\n") { number ->
                when (number % 3) {
                    0 -> "ill lit till ".repeat(40)
                    1 -> "WWW MMM ".repeat(40)
                    else -> numbers(number)
                }
            }

        /** Returns two lines of numbers and then some lines with one word each. */
        fun shortNumbers(lines: Int): String =
            "10201 10202 10203 10204 10205 10206\n\n" + wideWords(lines)

        /** Returns words that are wider than estimated. */
        fun wideWords(count: Int): String = "WWWWWWWWWWWW ".repeat(count)

        /** Returns 40 numbers that no other paragraph has. */
        fun numbers(paragraph: Int): String =
            (1..40).joinToString(" ") { "${10_000 + 100 * paragraph + it}" }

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
