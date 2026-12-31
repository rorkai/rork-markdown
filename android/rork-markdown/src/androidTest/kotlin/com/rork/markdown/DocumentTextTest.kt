package com.rork.markdown

import kotlin.test.AfterTest
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertNotEquals
import kotlin.test.assertSame
import kotlin.test.assertTrue

/** How a whole text takes the place of another one. */
internal class DocumentTextTest {
    private val workers = TestWorkers()

    @AfterTest
    fun allJobsRan() = onMainThread { while (workers.runJob()) Unit }

    @Test
    fun theTextHasEveryPiece() = onMainThread {
        val text = "Caf\u00E9 \uD83D\uDE86\r\n\r\n- [ ] Milk\u0000\r"
        val document = MarkdownDocument()
        assertEquals("", document.text)
        for (end in 1..text.length) {
            document.append(text.substring(end - 1, end))
            assertEquals(text.substring(0, end), document.text)
        }
        assertSame(document.text, document.text)
        document.text = "\uD83D! \uD83D"
        assertEquals("?! \uD83D", document.text)
        document.text = text
        document.finish()
        assertEquals(text, document.text)

        document.close()
        assertFailsWith<IllegalStateException> { document.text }
        assertFailsWith<IllegalStateException> { document.text = "Text" }
    }

    /**
     * Shows a text in the place of another one, and compares it with the same text in a new view.
     *
     * The texts differ at their ends, at their starts or in the boxes of tasks. One ends inside a
     * line break and one inside an emoji, whose half becomes a question mark when other text
     * follows. The end of `*open` changes once its text is finished.
     */
    @Test
    fun aNewTextShowsLikeTheTextOfANewDocument() = onMainThread {
        val texts =
            listOf(
                "",
                "Intro *open",
                "Intro *open*\r",
                "Intro *open*\r\n\r\n- [ ] Milk\n- [ ] Tea",
                "Intro *open*\r\n\r\n- [x] Milk\n- [X] Tea",
                "Intro *open*\r\n\r\n- [ ] Milk\n- [X] Tea\n\n> Quote \uD83D",
                "Intro *open*\r\n\r\n- [ ] Milk\n- [X] Tea\n\n> Quote \uD83D\uDE86",
                "# Another text",
            )
        for (earlier in texts) {
            for (text in texts) {
                for (isFinished in listOf(false, true)) {
                    val names = "$earlier, then $text, finished: $isFinished"
                    val longer = "$text goes on".encodeToByteArray().decodeToString()
                    val view = brightView()
                    val document = MarkdownDocument(earlier)
                    view.document = document
                    if (isFinished) document.finish()
                    view.layoutAt()

                    document.text = text
                    assertEquals(text, document.text, names)
                    assertFalse(document.isFinished, names)
                    document.append(" goes on")
                    document.finish()
                    assertEquals(longer, document.text, names)

                    val whole = brightView()
                    whole.document = MarkdownDocument(longer).apply { finish() }
                    val expected = whole.layoutAt().picture()
                    assertTrue(expected.sameAs(view.layoutAt().picture()), names)
                }
            }
        }
    }

    /** Text that can become a formula shows only once the text is finished. */
    @Test
    fun aFinishedTextStaysFinishedWhenOnlyATaskIsChecked() = onMainThread {
        val view = brightView()
        val document = MarkdownDocument("- [ ] Milk\n\n${price(5)}")
        document.finish()
        view.document = document
        val height = view.layoutAt().height
        document.text = document.text.replace("[ ]", "[x]")
        assertEquals(height, view.layoutAt().height)

        document.text = "- [x] Milk\n\n${price(6)}"
        assertTrue(view.layoutAt().height < height)
        document.finish()
        assertEquals(height, view.layoutAt().height)
    }

    /** The first wait ends because its text is finished, and the second one because it is over. */
    @Test
    fun everyNewTextThatHidesItsEndWaitsForAMoment() = onMainThread {
        val document = MarkdownDocument(price(5))
        document.finish()
        document.core.readNow()
        for (amount in 6..7) {
            assertFalse(document.hidesText)
            document.text = price(amount)
            assertTrue(document.hidesText)
            document.showWaitingText()
        }
    }

    /** A checked box turns the first line into the definition of a link, which does not show. */
    @Test
    fun aBoxThatIsNoTaskCanChangeTheBlocksBelowIt() = onMainThread {
        val rows = listOf("| A |\n| - |\n| ${"long words ".repeat(20)} |", "| A |\n| - |\n| short |")
        val open = "[ ]: /address\n\n" + rows.joinToString("\n\n")
        val checked = open.replace("[ ]", "[x]")
        val heights = listOf(open, checked).associateWith { text ->
            val view = brightView()
            view.document = MarkdownDocument(text).apply { finish() }
            view.layoutAt().height
        }
        for ((earlier, text) in listOf(open to checked, checked to open)) {
            val view = brightView()
            val document = MarkdownDocument(earlier).apply { finish() }
            view.document = document
            view.layoutAt()
            document.text = text
            document.finish()
            assertEquals(heights[text], view.layoutAt().height)
        }
    }

    @Test
    fun aCheckedTaskLeavesTheRestOfTheTextInItsPlace() {
        val paragraphs = (1..40).joinToString("\n\n") { "Paragraph $it with some words." }
        val text = "- [ ] First\n\n$paragraphs\n\n- [ ] Milk\n- [ ] Tea\n\n$paragraphs"
        val (document, view) = shown(text)
        TestScreen(view).use { screen ->
            screen.frames { workers.runJob() }
            screen.frame { screen.scrollView.scrollTo(0, view.height / 2) }
            screen.rest()
            val shown = screen.onScreen(view::shownText)
            val scroll = screen.onScreen { screen.scrollView.scrollY }
            val ids = screen.onScreen { document.core.allPlaces().map { it.id } }
            assertNotEquals(0, scroll)

            screen.frame { document.text = text.replace("[ ] First", "[x] First") }
            screen.frames { workers.runJob() }
            screen.rest()
            screen.onScreen {
                val current = document.core.allPlaces().map { it.id }
                assertEquals(ids.drop(1), current.drop(1))
                assertNotEquals(ids.first(), current.first())
                assertEquals(shown, view.shownText())
                assertEquals(scroll, screen.scrollView.scrollY)
            }
        }
    }

    @Test
    fun anotherTextShowsInTheNextFrameAtTheSameScrollOffset() {
        val paragraphs = { name: String ->
            (1..60).joinToString("\n\n") { "$name number $it with some words." }
        }
        val (document, view) = shown(paragraphs("First"))
        TestScreen(view).use { screen ->
            screen.frames { workers.runJob() }
            screen.frame { screen.scrollView.scrollTo(0, view.height / 4) }
            screen.rest()
            val scroll = screen.onScreen { screen.scrollView.scrollY }
            val earlier = screen.onScreen(view::shownText)

            screen.afterDrawing = {
                assertFalse(view.showsEstimate())
                assertTrue(view.shownText().isNotEmpty())
            }
            screen.frame { document.text = paragraphs("Second") }
            screen.onScreen {
                assertEquals(scroll, screen.scrollView.scrollY)
                assertTrue(view.shownText().keys.none(earlier::containsKey))
            }
            val shown = screen.onScreen(view::shownText)
            screen.frames { workers.runJob() }
            screen.rest()
            screen.onScreen { assertEquals(shown, view.shownText()) }

            screen.frame {
                document.text = ""
                document.append(paragraphs("Third"))
            }
            screen.frames { workers.runJob() }
            screen.rest()

            screen.frame { document.text = "Short" }
            screen.rest()
            screen.onScreen { assertEquals(0, screen.scrollView.scrollY) }
        }
    }

    /** Returns a text of more than one line, whose end is hidden at first. */
    private fun price(amount: Int) = "It costs ${'$'}$amount and" + " more".repeat(10)

    /** Creates a finished document and a view that shows it. */
    private fun shown(text: String): Pair<MarkdownDocument, MarkdownView> {
        lateinit var shown: Pair<MarkdownDocument, MarkdownView>
        onMainThread {
            val document = MarkdownDocument(text).withWorkers(workers)
            document.finish()
            shown = document to brightView().apply { this.document = document }
        }
        return shown
    }
}
