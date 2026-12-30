package com.rork.markdown

import android.os.Build
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotEquals
import kotlin.test.assertTrue
import org.junit.Assume.assumeTrue

/** Frees the lines of documents that no view shows, and shows these documents again. */
internal class DiscardContentTest {
    private val workers = TestWorkers()

    @Test
    fun aDocumentThatComesBackShowsTheSameTextInItsFirstFrame() {
        val (document, view) = shown()
        TestScreen(view).use { screen ->
            screen.frames { workers.runJob() }
            val shown = screen.onScreen(view::shownText)
            val places = screen.onScreen(document.core::allPlaces)
            val height = screen.onScreen(document.core::height)

            screen.show { it.scrollViewOf() }
            screen.onScreen {
                document.discardContentIfPossible()
                assertEquals(emptyList(), document.core.allPlaces())
                assertEquals(height, document.core.height)
            }

            lateinit var next: MarkdownView
            onMainThread { next = brightView().also { it.document = document } }
            screen.afterDrawing = { assertEquals(shown, next.shownText()) }
            screen.show { it.scrollViewOf(next) }
            screen.onScreen { assertTrue(document.core.allPlaces().size < places.size) }
            screen.frames { workers.runJob() }
            screen.onScreen {
                assertEquals(places.map { it.top }, document.core.allPlaces().map { it.top })
            }
        }
    }

    /** Only the lines on the screen are back at first, and the start of the block is above it. */
    @Test
    fun aBlockWithoutItsFirstLinesKeepsItsCard() {
        val code = "```\n${"code\n".repeat(400)}```"
        val table = "| A | B |\n| --- | --- |\n${"| 1 | 2 |\n".repeat(200)}"
        for (block in listOf(code, table)) {
            lateinit var view: MarkdownView
            onMainThread {
                view = brightView()
                view.document = MarkdownDocument(block).withWorkers(workers)
            }
            TestScreen(view).use { screen ->
                screen.frames { workers.runJob() }
                screen.frame { screen.scrollView.scrollTo(0, view.height / 2) }
                screen.rest()
                val shown = screen.pictureOf(screen.scrollView)
                screen.frame {
                    view.document!!.core.discardLines()
                    view.requestLayout()
                    view.invalidate()
                }
                assertTrue(screen.pictureOf(screen.scrollView).sameAs(shown), block.take(9))
            }
        }
    }

    /** The job started while a view showed the document, and brings its results too late. */
    @Test
    fun aJobThatEndsLaterBringsHeightsButNoLines() {
        val (document, view) = shown()
        TestScreen(view).use { screen ->
            screen.show { it.scrollViewOf() }
            screen.onScreen {
                document.discardContentIfPossible()
                val estimate = document.core.height
                assertTrue(workers.runJob())
                assertEquals(emptyList(), document.core.allPlaces())
                assertNotEquals(estimate, document.core.height)
                assertFalse(workers.runJob())
            }
        }
    }

    @Test
    fun aDocumentInAWindowKeepsItsLines() {
        val (document, view) = shown()
        TestScreen(view).use { screen ->
            screen.frames { workers.runJob() }
            screen.onScreen {
                val places = document.core.allPlaces().map { it.id }
                document.discardContentIfPossible()
                assertEquals(places, document.core.allPlaces().map { it.id })
            }
        }
    }

    @Test
    fun aDocumentWithoutLinesTakesMoreText() = onMainThread {
        val view = brightView()
        val document = MarkdownDocument("First")
        view.document = document
        view.layoutAt()
        document.discardContentIfPossible()
        document.append("\n\nSecond")
        val actual = view.layoutAt().picture()

        view.document = MarkdownDocument("First\n\nSecond")
        assertTrue(actual.sameAs(view.layoutAt().picture()))
    }

    @Test
    fun aViewWithoutAWindowDrawsTheWholeTextAgain() = onMainThread {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU)
        val document = MarkdownDocument("# Heading\n\nText with **bold** words.")
        val picture = {
            val view = brightView()
            view.document = document
            view.layoutAt().hardwarePicture()
        }
        val expected = picture()
        assertTrue(expected.ink().width() in 1..<VIEW_WIDTH)
        document.discardContentIfPossible()
        assertTrue(expected.sameAs(picture()))
    }

    /** A list can recycle a row whose document was never shown or is closed already. */
    @Test
    fun aDocumentWithoutALayoutStaysAsItIs() = onMainThread {
        val document = MarkdownDocument("Text")
        document.discardContentIfPossible()
        assertEquals("Text", document.text)
        document.close()
        document.discardContentIfPossible()
    }

    private fun shown(): Pair<MarkdownDocument, MarkdownView> {
        lateinit var shown: Pair<MarkdownDocument, MarkdownView>
        onMainThread {
            val document = MarkdownDocument(TEXT).withWorkers(workers)
            shown = document to brightView().also { it.document = document }
        }
        return shown
    }

    private companion object {
        val TEXT =
            (1..40).joinToString("\n\n") {
                "Paragraph $it with **bold** words.\n\n- Item\n\n| A | B |\n| --- | --- |\n| $it | 2 |"
            }
    }
}
