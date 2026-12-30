package com.rork.markdown

import android.graphics.Color
import android.os.Build
import com.rork.markdown.highlight.HighlightThread
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before

/** Colors code with a highlighter, whose calls run when a test says so. */
internal class CodeHighlighterTest {
    private val thread = TestHighlightThread()
    private val workers = TestWorkers()

    @Before
    fun skipVersionsWithoutText() {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.S)
    }

    @Test
    fun codeGetsTheColorsOfTheHighlighter() {
        val highlighter = Words("let" to PINK, "two" to Color.GREEN)
        withView("```swift\nlet one\ntwo\n```\n\nlet", highlighter) { screen, view ->
            assertEquals(emptySet(), view.wordColors(screen))
            screen.frames { thread.runCall() }
            assertEquals(setOf(PINK, Color.GREEN), view.wordColors(screen))
            assertEquals(listOf(MarkdownCode("let one\ntwo", "swift")), highlighter.codes)
        }
    }

    @Test
    fun linesThatEndDuringACallGoIntoTheNextOneTogether() {
        val highlighter = Words("let" to PINK)
        withView("```\n", highlighter) { screen, view ->
            val document = screen.onScreen { view.document!! }
            fun append(text: String) = screen.frame { document.append(text) }
            append("let on")
            assertFalse(screen.onScreen { thread.runCall() })
            append("e\nlet two\nlet")
            append(" three\nlet four")
            assertTrue(screen.onScreen { thread.runCall() })
            assertFalse(screen.onScreen { thread.runCall() })
            screen.onScreen { thread.endPauses() }
            assertTrue(screen.onScreen { thread.runCall() })
            screen.onScreen { thread.endPauses() }
            assertFalse(screen.onScreen { thread.runCall() })
            screen.frame { document.finish() }
            assertTrue(screen.onScreen { thread.runCall() })
            val expected = listOf("let one\nlet two", "let one\nlet two\nlet three")
            val texts = highlighter.codes.map { it.text }
            assertEquals(expected + "let one\nlet two\nlet three\nlet four", texts)
        }
    }

    @Test
    fun anotherHighlighterKeepsTheColorsUntilItsOwnAreThere() {
        val first = Words("let" to PINK)
        withView("```\nlet one\n```", first) { screen, view ->
            screen.frames { thread.runAll() }
            screen.frame { view.codeHighlighter = Words("let" to PINK) }
            assertFalse(screen.onScreen { thread.runCall() })
            screen.frame { view.codeHighlighter = Words("one" to Color.GREEN) }
            assertEquals(setOf(PINK), view.wordColors(screen))
            screen.frames { thread.runAll() }
            assertEquals(setOf(Color.GREEN), view.wordColors(screen))
            screen.frame { view.codeHighlighter = null }
            assertEquals(emptySet(), view.wordColors(screen))
        }
    }

    @Test
    fun codeThatChangedLosesItsColorsAndGetsNoneFromAnEarlierCall() {
        val highlighter = Words("let" to PINK)
        withView("```\nlet one\n```", highlighter) { screen, view ->
            val document = screen.onScreen { view.document!! }
            screen.frames { thread.runAll() }
            screen.frame { document.text = "```\none let\n```" }
            assertEquals(emptySet(), view.wordColors(screen))
            screen.frame { document.text = "```\none two\n```" }
            screen.frames { thread.runAll() }
            assertEquals(emptySet(), view.wordColors(screen))
            assertEquals("one two", highlighter.codes.last().text)
        }
    }

    @Test
    fun aReplacedTextGetsNoCallsAnyMore() {
        val highlighter = Words("let" to PINK)
        withView("```\nlet one\n```\n\n```\nlet two\n```", highlighter) { screen, view ->
            screen.frame { view.document!!.text = "```\nlet three\n```" }
            screen.frames { thread.runAll() }
            assertEquals(listOf("let three"), highlighter.codes.map { it.text })
            assertEquals(setOf(PINK), view.wordColors(screen))
        }
    }

    /**
     * A new view of the document has the colors at once, and an equal highlighter gets no call.
     *
     * The document holds the highlighter only weakly, so the test keeps the first one until the end.
     */
    @Test
    fun aDocumentKeepsItsColorsForTheNextView() {
        lateinit var document: MarkdownDocument
        val first = Words("let" to PINK)
        withView("```\nlet one\n```", first) { screen, view ->
            screen.frames { thread.runAll() }
            screen.frames { workers.runJob() }
            document = screen.onScreen { view.document!! }
        }
        withView(document, Words("let" to PINK)) { screen, view ->
            assertEquals(setOf(PINK), view.wordColors(screen))
            assertFalse(screen.onScreen { thread.runCall() })
        }
        assertEquals(1, first.codes.size)
    }

    @Test
    fun rangesOutsideTheCodeColorOnlyWhatIsInIt() {
        val ranges = listOf(-5..2, 90..95, 3..1, 5..Int.MAX_VALUE)
        val highlighter =
            MarkdownCodeHighlighter { ranges.map { MarkdownCodeHighlight(it, PINK) } }
        withView("```\nlet one\n```", highlighter) { screen, view ->
            screen.frames { thread.runAll() }
            assertEquals(setOf(PINK), view.wordColors(screen))
        }
    }

    private fun withView(
        text: String,
        highlighter: MarkdownCodeHighlighter,
        test: (TestScreen<*>, MarkdownView) -> Unit,
    ) {
        lateinit var document: MarkdownDocument
        onMainThread { document = MarkdownDocument(text) }
        withView(document, highlighter, test)
    }

    private fun withView(
        document: MarkdownDocument,
        highlighter: MarkdownCodeHighlighter,
        test: (TestScreen<*>, MarkdownView) -> Unit,
    ) {
        lateinit var view: MarkdownView
        onMainThread {
            document.withWorkers(workers).core.highlighting.thread = thread
            view = brightView()
            view.codeHighlighter = highlighter
            view.document = document
        }
        TestScreen(view).use { screen ->
            screen.frames { workers.runJob() }
            test(screen, view)
        }
    }

    /** Returns the colors of the words once the workers laid out what changed. */
    private fun MarkdownView.wordColors(screen: TestScreen<*>): Set<Int> {
        screen.frames { workers.runJob() }
        return screen.pictureOf(this).colors() intersect setOf(PINK, Color.GREEN)
    }

    /** Colors every word that it knows, and equals a highlighter with the same words. */
    private data class Words(val colors: Map<String, Int>) : MarkdownCodeHighlighter {
        val codes = mutableListOf<MarkdownCode>()

        constructor(vararg colors: Pair<String, Int>) : this(colors.toMap())

        override fun highlight(code: MarkdownCode): List<MarkdownCodeHighlight> {
            codes += code
            return colors.flatMap { (word, color) ->
                Regex(word).findAll(code.text).map { MarkdownCodeHighlight(it.range, color) }
            }
        }
    }

    /** Runs the calls and ends the pauses when a test says so. */
    private class TestHighlightThread : HighlightThread {
        private val calls = ArrayDeque<Pair<() -> Unit, () -> Unit>>()
        private val pauses = ArrayDeque<() -> Unit>()

        override fun run(work: () -> Unit, followUp: () -> Unit) {
            calls += work to followUp
        }

        override fun runLater(milliseconds: Long, work: () -> Unit) {
            pauses += work
        }

        /** Runs the oldest call, and returns whether there was one. */
        fun runCall(): Boolean {
            val (work, followUp) = calls.removeFirstOrNull() ?: return false
            work()
            followUp()
            return true
        }

        fun endPauses() {
            while (true) (pauses.removeFirstOrNull() ?: return)()
        }

        /** Runs the oldest call and ends its pause, and returns whether there was one. */
        fun runAll(): Boolean = runCall().also { endPauses() }
    }

    private companion object {
        const val PINK = Color.MAGENTA
    }
}
