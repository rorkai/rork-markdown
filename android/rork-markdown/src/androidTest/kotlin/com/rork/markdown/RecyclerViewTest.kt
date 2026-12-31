package com.rork.markdown

import android.content.Context
import android.os.Parcelable
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import androidx.test.platform.app.InstrumentationRegistry
import java.nio.ByteBuffer
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/** Shows texts in the rows of a [RecyclerView], which can start at its top or at its end. */
internal class RecyclerViewTest {
    private val workers = TestWorkers()

    @Test
    fun aTextThatGetsItsExactHeightsMovesNothing() = forEachStart { start ->
        val list = listOf(start, "Above", longText(), "Below")
        list.show { screen ->
            list.scrollInto(1, 0.6f)
            val text = screen.onScreen(list::shownText)
            screen.afterDrawing = { assertEquals(text, list.shownText(), "$start") }
            screen.frames { workers.runJob() }
            screen.rest()
            screen.onScreen { assertEquals(wholeHeight(longText()), list.viewOf(1).height) }
        }
    }

    /** A list that starts at its end moves its rows down for that, but not past its top. */
    @Test
    fun aTextThatGetsShorterNearTheTopMovesNothing() = forEachStart { start ->
        val list = listOf(start, "Above", shrinkingText(20))
        list.show { screen ->
            screen.frame { list.layoutManager.scrollToPositionWithOffset(list.position(1), 0) }
            screen.frame { list.view.scrollBy(0, list.viewOf(1).top - 50) }
            screen.onScreen { assertEquals(50, list.viewOf(1).top, "$start") }
            val height = screen.onScreen { list.viewOf(1).height }
            screen.afterDrawing = { assertEquals(50, list.viewOf(1).top, "$start") }
            screen.frames { workers.runJob() }
            screen.rest()
            screen.onScreen { assertTrue(list.viewOf(1).height < height, "$start") }
        }
    }

    @Test
    fun textThatArrivesBelowTheReaderMovesNothing() = forEachStart { start ->
        val list = listOf(start, "Above", longText(20), "Below")
        list.show { screen ->
            list.scrollInto(1, 0.4f)
            screen.onScreen { while (workers.runJob()) Unit }
            screen.rest()
            val text = screen.onScreen(list::shownText)
            screen.afterDrawing = { assertEquals(text, list.shownText(), "$start") }
            screen.frames { step ->
                if (step % 3 == 0) list.documents[1].append("\n\n$step ${"WWW MMM ".repeat(30)}")
                workers.runJob()
                step < 30
            }
            screen.rest()
        }
    }

    @Test
    fun textThatArrivesInSeveralRowsMovesNothing() = forEachStart { start ->
        val list = listOf(start, "Above", longText(8), longText(2), "Below")
        list.show { screen ->
            list.scrollInto(1, 1f, -600)
            screen.onScreen { while (workers.runJob()) Unit }
            screen.rest()
            val text = screen.onScreen { list.viewOf(1).shownText() }
            screen.onScreen { assertTrue(list.viewOf(2).visiblePart() != null) }
            screen.afterDrawing = {
                val moves = moves(text, list.viewOf(1).shownText())
                assertEquals(setOf(0), moves, "$start")
            }
            screen.frames { step ->
                if (step % 4 == 0) {
                    for (row in 1..2) list.documents[row].append("\n\n$step WWW MMM")
                }
                workers.runJob()
                step < 20
            }
            screen.rest()
        }
    }

    /** The item animator then shows the rows that moved at their earlier places first. */
    @Test
    fun aListThatAnimatesItsRowsMovesNothingEither() = forEachStart { start ->
        val list = listOf(start, "Above", longText(8), longText(2), "Below")
        list.show { screen ->
            list.scrollInto(1, 1f, -600)
            screen.onScreen { while (workers.runJob()) Unit }
            screen.rest()
            val text = screen.onScreen { list.viewOf(1).shownText() }
            screen.afterDrawing = {
                assertEquals(setOf(0), moves(text, list.viewOf(1).shownText()), "$start")
            }
            screen.frames { step ->
                if (step % 6 == 0) {
                    list.documents[1].append("\n\n$step WWW MMM")
                    list.view.adapter!!.notifyItemChanged(list.position(1), "Text")
                }
                workers.runJob()
                step < 20
            }
            screen.rest()
        }
    }

    @Test
    fun aListThatStartsAtItsEndFollowsTheTextThere() = forEachStart { start ->
        if (!start.isEnd) return@forEachStart
        val list = listOf(start, "Above", longText(8))
        list.show { screen ->
            screen.onScreen { while (workers.runJob()) Unit }
            screen.rest()
            screen.afterDrawing = { assertFalse(list.view.canScrollVertically(1), "$start") }
            withAnimations(isOn = false) {
                screen.frames { step ->
                    list.documents[1].append("\n\n$step ${"WWW MMM ".repeat(30)}")
                    workers.runJob()
                    step < 20
                }
                screen.rest()
            }
        }
    }

    /** The link has the focus, and no other one is near, so an arrow key scrolls the list. */
    @Test
    fun anArrowKeyTakesTheReaderAwayFromTheEndAndBack() = forEachStart { start ->
        if (!start.isEnd) return@forEachStart
        val instrumentation = InstrumentationRegistry.getInstrumentation()
        instrumentation.setInTouchMode(false)
        val list = listOf(start, "Above", "${longText(8)}\n\n[Link](/link)")
        try {
            list.show { screen ->
                screen.runJobs(list, 1)
                val view = screen.onScreen { list.viewOf(1) }
                val end = "$start, at the end"
                fun press(key: Int) = view.dispatchKeyEvent(KeyEvent(KeyEvent.ACTION_DOWN, key))
                fun follows(): Boolean = !list.view.canScrollVertically(1)
                var paragraphs = 0
                fun stream() = screen.frames { step ->
                    if (step % 3 == 0) {
                        list.documents[1].append("\n\n${paragraphs++} ${"WWW MMM ".repeat(9)}")
                    }
                    workers.runJob()
                    step < 30
                }

                screen.onScreen { assertTrue(view.requestFocus(View.FOCUS_BACKWARD), end) }
                screen.onScreen { list.view.scrollBy(0, view.height) }
                stream()
                screen.rest()
                assertTrue(screen.onScreen(::follows), end)

                screen.onScreen { assertTrue(press(KeyEvent.KEYCODE_DPAD_UP), end) }
                stream()
                screen.rest()
                assertFalse(screen.onScreen(::follows), "$start, after a key")
                val text = screen.onScreen(list::shownText)
                stream()
                screen.rest()
                assertEquals(setOf(0), moves(text, screen.onScreen(list::shownText)), "$start")

                var presses = 0
                while (!screen.onScreen(::follows)) {
                    screen.onScreen { press(KeyEvent.KEYCODE_DPAD_DOWN) }
                    screen.rest()
                    assertTrue(presses++ < 40, "$start, no key reaches the end.")
                }
                screen.afterDrawing = { assertTrue(follows(), "$start, back at the end") }
                withAnimations(isOn = false) {
                    stream()
                    screen.rest()
                }
            }
        } finally {
            instrumentation.setInTouchMode(true)
        }
    }

    @Test
    fun aRowThatComesInMovesTheOthersOnlyByTheScroll() = forEachStart { start ->
        val list = listOf(start, *Array(12) { longText(3 + it % 3) })
        list.show { screen ->
            list.scrollInto(11, 0f)
            for (distance in listOf(-400, 400)) {
                repeat(20) {
                    val before = screen.onScreen(list::shownText)
                    screen.frame { list.view.scrollBy(0, distance) }
                    val moves = moves(before, screen.onScreen(list::shownText))
                    assertEquals(setOf(-distance), moves, "$start, step $it by $distance")
                }
            }
        }
    }

    @Test
    fun anAppThatScrollsAtTheSameTimeWins() = forEachStart { start ->
        val list = listOf(start, "Above", longText(20), "A short text.", longText(10))
        list.show { screen ->
            val changes =
                listOf(
                    { list.documents[1].append("\n\n${"WWW MMM ".repeat(30)}") },
                    { screen.setWidth(VIEW_WIDTH / 2) },
                )
            for ((index, change) in changes.withIndex()) {
                list.scrollInto(1, 0.4f)
                screen.onScreen { while (workers.runJob()) Unit }
                screen.rest()
                screen.frame {
                    change()
                    while (workers.runJob()) Unit
                    list.layoutManager.scrollToPositionWithOffset(list.position(2), 100)
                }
                screen.onScreen {
                    val row = list.viewOf(2)
                    val offset = if (start == Start.REVERSED) SCREEN_HEIGHT - row.bottom else row.top
                    assertTrue(offset in 100 - row.height..100 + row.height, "$start, change $index")
                }
                screen.rest()
            }
        }
    }

    @Test
    fun aNewWidthWithAnotherBarKeepsTheLine() = forEachStart { start ->
        val list = listOf(start, numbers(60), numberedText(), numbers(70))
        list.show { screen ->
            screen.runJobs(list, 1)
            val word = screen.scrollToNumber(screen.onScreen { list.viewOf(1) })
            val distance = screen.onScreen { list.viewOf(1).distanceToTop(word) }
            for (width in listOf(VIEW_WIDTH / 2, VIEW_WIDTH)) {
                screen.afterDrawing = {
                    val case = "$start, width $width"
                    assertEquals(distance, list.viewOf(1).distanceToTop(word), case)
                }
                screen.frame {
                    screen.setWidth(width)
                    list.view.setPadding(0, 0, 0, VIEW_WIDTH - width)
                }
                screen.onScreen { while (workers.runJob()) Unit }
                screen.rest()
            }
        }
    }

    @Test
    fun aTurnKeepsTheLine() = forEachStart { start ->
        val list = listOf(start, numbers(60), numberedText(), numbers(70))
        list.show { screen ->
            screen.runJobs(list, 1)
            val word = screen.scrollToNumber(screen.onScreen { list.viewOf(1) })
            val distance = screen.onScreen { list.viewOf(1).distanceToTop(word) }
            for (width in listOf(VIEW_WIDTH / 2, VIEW_WIDTH, VIEW_WIDTH / 3)) {
                screen.afterDrawing = {
                    val view = list.viewOf(1)
                    assertEquals(distance, view.distanceToTop(word), "$start, width $width")
                    assertFalse(view.showsEstimate(), "$start, width $width")
                }
                list.turn(screen, width)
                screen.onScreen { while (workers.runJob()) Unit }
                screen.rest()
            }
        }
    }

    @Test
    fun aNewWidthKeepsTheLineAboveOtherTexts() = keepLineAboveOtherTexts { _, screen, width ->
        screen.frame { screen.setWidth(width) }
    }

    @Test
    fun aTurnKeepsTheLineAboveOtherTexts() = keepLineAboveOtherTexts { list, screen, width ->
        list.turn(screen, width)
    }

    private fun keepLineAboveOtherTexts(
        change: (Rows, TestScreen<RecyclerView>, Int) -> Unit,
    ) = forEachStart { start ->
        val list = listOf(start, numbers(60), numberedText(5), numbers(70), numberedText(9))
        list.show { screen ->
            screen.runJobs(list, 1)
            val word = screen.scrollToNumber(screen.onScreen { list.viewOf(1) }, quarters = 4)
            val distance = screen.onScreen { list.viewOf(1).distanceToTop(word) }
            screen.onScreen { assertTrue(list.viewOf(3).visiblePart() != null, "$start") }
            for (width in listOf(VIEW_WIDTH / 2, VIEW_WIDTH)) {
                screen.afterDrawing = {
                    val case = "$start, width $width"
                    assertEquals(distance, list.viewOf(1).distanceToTop(word), case)
                }
                change(list, screen, width)
                screen.onScreen { while (workers.runJob()) Unit }
                screen.rest()
            }
        }
    }

    @Test
    fun aRowThatComesInAfterATurnMovesNothing() = forEachStart { start ->
        val list = listOf(start, numbers(60), numberedText(5), numbers(70), numberedText(9))
        list.show { screen ->
            screen.runJobs(list, 1)
            screen.scrollToNumber(screen.onScreen { list.viewOf(1) }, quarters = 4)
            list.turn(screen, VIEW_WIDTH / 2)
            for (distance in listOf(400, -400)) {
                repeat(8) {
                    val before = screen.onScreen(list::shownText)
                    screen.frame {
                        list.view.scrollBy(0, distance)
                        list.view.requestLayout()
                    }
                    val moves = moves(before, screen.onScreen(list::shownText))
                    assertEquals(setOf(-distance), moves, "$start, step $it by $distance")
                }
            }
        }
    }

    @Test
    fun aTextThatATurnHidMovesNothingWhenItComesIn() = hideText { list, screen, start ->
        repeat(10) {
            val top = screen.onScreen { list.picture()?.top }
            screen.frame {
                list.view.scrollBy(0, -200)
                list.view.requestLayout()
            }
            screen.onScreen {
                val newTop = list.picture()?.top
                if (top != null && newTop != null) assertEquals(200, newTop - top, "$start $it")
            }
        }
    }

    @Test
    fun anAppThatGoesToATextThatATurnHidGetsThere() = hideText { list, screen, start ->
        screen.frame { list.layoutManager.scrollToPositionWithOffset(list.position(1), 50) }
        screen.onScreen {
            val row = list.viewOf(1)
            val offset = if (start == Start.REVERSED) SCREEN_HEIGHT - row.bottom else row.top
            assertEquals(50, offset, "$start")
        }
    }

    /** Turns the screen while a text shows above a picture, which then has room for less text. */
    private fun hideText(test: (Rows, TestScreen<RecyclerView>, Start) -> Unit) =
        forEachStart { start ->
            val list = listOf(start, "Above", numberedText(5), "", picture = 2)
            list.show { screen ->
                screen.frame { screen.setWidth(VIEW_WIDTH / 3) }
                screen.runJobs(list, 1)
                screen.frame { list.view.scrollBy(0, list.viewOf(1).height - 700) }
                list.turn(screen, VIEW_WIDTH)
                test(list, screen, start)
            }
        }

    @Test
    fun aNewWidthAtTheEndOfAListThatStartsThereKeepsTheEnd() = keepEnd { _, screen, width ->
        screen.frame { screen.setWidth(width) }
    }

    @Test
    fun aTurnAtTheEndOfAListThatStartsThereKeepsTheEnd() = keepEnd { list, screen, width ->
        list.turn(screen, width)
    }

    private fun keepEnd(change: (Rows, TestScreen<RecyclerView>, Int) -> Unit) =
        forEachStart { start ->
            if (!start.isEnd) return@forEachStart
            val list = listOf(start, numbers(60), numberedText(5), numbers(70))
            list.show { screen ->
                screen.onScreen { while (workers.runJob()) Unit }
                screen.rest()
                for (width in listOf(VIEW_WIDTH / 2, VIEW_WIDTH)) {
                    screen.afterDrawing = {
                        assertFalse(list.view.canScrollVertically(1), "$start, width $width")
                    }
                    change(list, screen, width)
                    screen.onScreen { while (workers.runJob()) Unit }
                    screen.rest()
                }
            }
        }

    private fun forEachStart(test: (Start) -> Unit) = Start.entries.forEach(test)

    private fun listOf(start: Start, vararg texts: String, picture: Int? = null): Rows {
        lateinit var documents: List<MarkdownDocument>
        onMainThread { documents = texts.map { MarkdownDocument(it).withWorkers(workers) } }
        return Rows(start, documents, picture)
    }

    /** Which end of a list is its first place, and which one its first row. */
    private enum class Start(val isEnd: Boolean) {
        TOP(false),
        END(true),
        REVERSED(true),
    }

    /**
     * Documents from the top of a list to its bottom, which outlive its activity.
     *
     * @property picture The row that shows a picture instead of its document.
     */
    private class Rows(
        private val start: Start,
        val documents: List<MarkdownDocument>,
        private val picture: Int?,
    ) {
        lateinit var view: RecyclerView
            private set

        private lateinit var screen: TestScreen<RecyclerView>
        val layoutManager: LinearLayoutManager
            get() = view.layoutManager as LinearLayoutManager

        fun show(test: (TestScreen<RecyclerView>) -> Unit) =
            TestScreen { create(it, state = null) }.use {
                screen = it
                test(it)
            }

        /** Shows the documents in a new activity, whose list comes back to its place by itself. */
        fun turn(screen: TestScreen<RecyclerView>, width: Int) {
            val state = screen.onScreen { layoutManager.onSaveInstanceState() }
            screen.turn(width) { create(it, state) }
        }

        private fun create(context: Context, state: Parcelable?): RecyclerView =
            RecyclerView(context).also { list ->
                view = list
                list.layoutManager =
                    LinearLayoutManager(context).apply {
                        stackFromEnd = start == Start.END
                        reverseLayout = start == Start.REVERSED
                        if (state != null) onRestoreInstanceState(state)
                    }
                list.adapter = Adapter()
            }

        /** Returns the position in the list of a row from its top. */
        fun position(row: Int): Int =
            if (start == Start.REVERSED) documents.lastIndex - row else row

        fun viewOf(row: Int): MarkdownView =
            views().first { it.document === documents[row] }

        fun picture(): Picture? = rows().filterIsInstance<Picture>().firstOrNull()

        private fun views(): List<MarkdownView> = rows().filterIsInstance<MarkdownView>()

        private fun rows(): List<View> = (0 until view.childCount).map(view::getChildAt)

        /** Returns where the text on the screen lies, by its document and by what it draws. */
        fun shownText(): Map<Pair<MarkdownDocument?, ByteBuffer>, Int> =
            views()
                .flatMap { view -> view.shownText().map { (view.document to it.key) to it.value } }
                .toMap()

        /** Scrolls until a part of a row lies above the list, and by some pixels more. */
        fun scrollInto(row: Int, part: Float, distance: Int = 0) {
            screen.frame { view.scrollToPosition(position(row)) }
            screen.frame {
                val shown = viewOf(row)
                view.scrollBy(0, shown.top + (shown.height * part).toInt() + distance)
            }
        }

        private inner class Adapter : RecyclerView.Adapter<Row>() {
            override fun getItemCount(): Int = documents.size

            override fun getItemViewType(position: Int): Int =
                if (position(position) == picture) 1 else 0

            override fun onCreateViewHolder(parent: ViewGroup, type: Int): Row {
                val view = parent.context.let { if (type == 1) Picture(it) else MarkdownView(it) }
                view.layoutParams = RecyclerView.LayoutParams(MATCH_PARENT, WRAP_CONTENT)
                return Row(view)
            }

            override fun onBindViewHolder(row: Row, position: Int) {
                (row.view as? MarkdownView)?.document = documents[position(position)]
            }
        }
    }

    private class Row(val view: View) : RecyclerView.ViewHolder(view)

    /** A view that is twice as high as it is wide. */
    private class Picture(context: Context) : View(context) {
        override fun onMeasure(widthSpec: Int, heightSpec: Int) {
            val width = MeasureSpec.getSize(widthSpec)
            setMeasuredDimension(width, 2 * width)
        }
    }

    /** Shows a row and gives all of its text its exact heights. */
    private fun TestScreen<RecyclerView>.runJobs(list: Rows, row: Int) {
        list.scrollInto(row, 0f)
        onScreen { while (workers.runJob()) Unit }
        rest()
    }

    private companion object {
        const val SCREEN_HEIGHT = TestScreen.SCREEN_HEIGHT
    }
}
