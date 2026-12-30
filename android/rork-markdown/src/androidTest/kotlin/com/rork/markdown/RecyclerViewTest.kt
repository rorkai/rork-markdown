package com.rork.markdown

import android.content.Context
import android.view.ViewGroup
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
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
            screen.frames { step ->
                list.documents[1].append("\n\n$step ${"WWW MMM ".repeat(30)}")
                workers.runJob()
                step < 20
            }
            screen.rest()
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
            list.scrollInto(1, 0.4f)
            screen.onScreen { while (workers.runJob()) Unit }
            screen.rest()
            screen.frame {
                list.documents[1].append("\n\n${"WWW MMM ".repeat(30)}")
                while (workers.runJob()) Unit
                list.layoutManager.scrollToPositionWithOffset(list.position(2), 100)
            }
            screen.onScreen {
                val row = list.viewOf(2)
                val offset = if (start == Start.REVERSED) SCREEN_HEIGHT - row.bottom else row.top
                assertEquals(100, offset, "$start")
            }
        }
    }

    private fun forEachStart(test: (Start) -> Unit) = Start.entries.forEach(test)

    private fun listOf(start: Start, vararg texts: String): Rows {
        lateinit var documents: List<MarkdownDocument>
        onMainThread { documents = texts.map { MarkdownDocument(it).withWorkers(workers) } }
        return Rows(start, documents)
    }

    /** Which end of a list is its first place, and which one its first row. */
    private enum class Start(val isEnd: Boolean) {
        TOP(false),
        END(true),
        REVERSED(true),
    }

    /** Documents from the top of a list to its bottom, which outlive its activity. */
    private class Rows(private val start: Start, val documents: List<MarkdownDocument>) {
        lateinit var view: RecyclerView
            private set

        private lateinit var screen: TestScreen<RecyclerView>
        val layoutManager: LinearLayoutManager
            get() = view.layoutManager as LinearLayoutManager

        fun show(test: (TestScreen<RecyclerView>) -> Unit) =
            TestScreen { create(it) }.use {
                screen = it
                test(it)
            }

        private fun create(context: Context): RecyclerView =
            RecyclerView(context).also { list ->
                view = list
                list.layoutManager =
                    LinearLayoutManager(context).apply {
                        stackFromEnd = start == Start.END
                        reverseLayout = start == Start.REVERSED
                    }
                list.adapter = Adapter()
            }

        /** Returns the position in the list of a row from its top. */
        fun position(row: Int): Int =
            if (start == Start.REVERSED) documents.lastIndex - row else row

        fun viewOf(row: Int): MarkdownView =
            views().first { it.document === documents[row] }

        private fun views(): List<MarkdownView> =
            (0 until view.childCount).map { view.getChildAt(it) as MarkdownView }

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

            override fun onCreateViewHolder(parent: ViewGroup, type: Int): Row {
                val view = MarkdownView(parent.context)
                view.layoutParams = RecyclerView.LayoutParams(MATCH_PARENT, WRAP_CONTENT)
                return Row(view)
            }

            override fun onBindViewHolder(row: Row, position: Int) {
                row.view.document = documents[position(position)]
            }
        }
    }

    private class Row(val view: MarkdownView) : RecyclerView.ViewHolder(view)

    private companion object {
        const val SCREEN_HEIGHT = TestScreen.SCREEN_HEIGHT
    }
}
