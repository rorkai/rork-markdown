package com.rork.markdown

import android.util.Size
import androidx.test.platform.app.InstrumentationRegistry
import com.rork.markdown.core.LayoutState
import com.rork.markdown.highlight.HighlightThread
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

/** Lays out texts before a view shows them. */
internal class PreparedTextTest {
    private val workers = TestWorkers()
    private val context = InstrumentationRegistry.getInstrumentation().targetContext

    /** How often the document told the app that it is ready. */
    private var calls = 0

    /** Neither the short text nor the long one is read on the main thread. */
    @Test
    fun otherThreadsReadAndLayOutATextOfAnyLength() {
        for (paragraphs in listOf(3, 60, 600)) {
            calls = 0
            val text = longText(paragraphs)
            val document = document(text)
            onMainThread {
                assertEquals(0, document.height)
                assertTrue(document.isHeightEstimated)
                document.prepare()
                assertTrue(document.core.isReading)
                assertTrue(document.isHeightEstimated && document.height > 0)
            }
            runJobs()
            assertEquals(1, calls)
            onMainThread { assertFalse(document.isHeightEstimated) }
            onMainThread { assertEquals(wholeHeight(text), document.height) }
        }
    }

    /** The view asks for no work of its own, and its first frame has the height of the whole text. */
    @Test
    fun theFirstFrameOfAViewShowsAPreparedText() {
        val document = document(longText(200))
        onMainThread { document.prepare() }
        runJobs()
        val height = onMainThreadGet { document.height }
        val revision = onMainThreadGet { document.core.revision }
        lateinit var view: MarkdownView
        onMainThread { view = brightView().also { it.document = document } }
        TestScreen(view).use { screen ->
            screen.onScreen {
                assertEquals(height, view.height)
                assertEquals(revision, document.core.revision)
                assertEquals(0, workers.jobs.size)
                assertTrue(view.shownText().isNotEmpty())
            }
        }
    }

    /** Only a view knows how high it is, so the text is ready before its height is exact. */
    @Test
    fun aPreparedTextLeavesOutTheCodeThatTheAppDraws() {
        val document = document("One\n\n```box\n${"code\n".repeat(40)}```\n\nTwo")
        val renderers = listOf(TestBoxes)
        onMainThread { document.prepare(renderers = renderers) }
        runJobs()
        waitForMainThread()
        assertEquals(1, calls)
        lateinit var view: MarkdownView
        onMainThread {
            assertTrue(document.isHeightEstimated)
            assertTrue(document.core.codeViews(0, document.height).single().needsHeight)
            view = brightView()
            view.codeBlockRenderers = renderers
            view.document = document
        }
        TestScreen(view).use { screen ->
            screen.onScreen {
                assertFalse(document.isHeightEstimated)
                assertEquals(TestBoxes.HEIGHT, view.getChildAt(0).height)
                assertEquals(0, workers.jobs.size)
            }
        }
    }

    /** Each caller hears in a run of its own on the main thread, so the test waits for two. */
    @Test
    fun eachCallHearsOnceThatTheTextIsReady() {
        val document = document("One")
        onMainThread {
            repeat(2) { document.prepare() }
            assertEquals(0, calls)
        }
        runJobs()
        waitForMainThread()
        assertEquals(2, calls)
        onMainThread {
            document.prepare()
            assertEquals(2, calls)
        }
        waitForMainThread()
        assertEquals(3, calls)
        onMainThread { document.prepare(width = 0) }
        waitForMainThread()
        assertEquals(4, calls)
    }

    @Test
    fun aTextThatChangesMeanwhileIsReadyWithItsNewWords() {
        val document = document("One")
        onMainThread {
            document.prepare()
            workers.runJob()
            document.append("\n\n${longText(20)}")
            document.finish()
        }
        waitForMainThread()
        assertEquals(0, calls)
        runJobs()
        assertEquals(1, calls)
        onMainThread { assertEquals(wholeHeight("One\n\n${longText(20)}"), document.height) }
    }

    /** The document was ready already, so the app was about to hear of it. */
    @Test
    fun aTextThatChangesRightAfterTheCallIsReadyWithItsNewWords() {
        val document = document("One")
        onMainThread { document.prepare() }
        runJobs()
        onMainThread {
            document.prepare()
            document.append("\n\n${longText(20)}")
        }
        waitForMainThread()
        assertEquals(1, calls)
        runJobs()
        assertEquals(2, calls)
        onMainThread { assertFalse(document.isHeightEstimated) }
    }

    @Test
    fun aCallerThatChangesTheTextLetsTheNextOneWait() {
        val document = document("One")
        onMainThread {
            document.prepareForDisplay(context, VIEW_WIDTH, MarkdownStyle {}) {
                document.append("\n\n${longText(20)}")
            }
            document.prepare()
            while (workers.runJob()) Unit
        }
        repeat(3) { waitForMainThread() }
        assertEquals(0, calls)
        runJobs()
        assertEquals(1, calls)
    }

    /** The first text is not read before the app changes or reads it. */
    @Test
    fun anUnreadTextChangesLikeOneThatWasRead() {
        val price = "It costs $5"
        val document = document("- [ ] Milk\n\n$price")
        onMainThread {
            document.finish()
            document.text = "- [x] Milk\n\n$price"
            document.core.readNow()
            assertEquals(-1, document.core.hiddenStart)
        }
        val halfEmoji = document("\uD83D!")
        onMainThread { assertEquals("?!", halfEmoji.text) }
    }

    @Test
    fun aClosedDocumentTellsNothing() {
        val documents = List(2) { document("One") }
        onMainThread {
            documents[0].prepare()
            documents[0].close()
            documents[1].prepare()
            while (workers.runJob()) Unit
            documents[1].close()
        }
        waitForMainThread()
        assertEquals(0, calls)
    }

    @Test
    fun aViewInAWindowKeepsItsWidthAndItsLook() {
        val document = document(longText(8))
        lateinit var view: MarkdownView
        onMainThread { view = brightView().also { it.document = document } }
        TestScreen(view).use { screen ->
            runJobs()
            val height = screen.onScreen { document.height }
            onMainThread {
                document.prepare(width = view.width / 2, MarkdownStyle { text.size = 40f })
            }
            runJobs()
            assertEquals(1, calls)
            assertEquals(height, screen.onScreen { document.height })
        }
    }

    /** The app shows a text while other threads still lay it out. */
    @Test
    fun aViewDoesNotWaitForAPreparedText() {
        val document = document(longText(40))
        lateinit var view: MarkdownView
        onMainThread {
            document.prepare()
            workers.runJob()
            assertEquals(LayoutState.ESTIMATED, document.core.layoutState)
            view = brightView().also { it.document = document }
        }
        TestScreen(view).use { screen ->
            assertTrue(screen.onScreen { view.shownText().isNotEmpty() })
            runJobs()
            assertEquals(1, calls)
        }
    }

    /** The lines are gone, but the height is not. */
    @Test
    fun aDocumentGetsItsFreedLinesBack() {
        val document = document(longText(40))
        onMainThread { document.prepare() }
        runJobs()
        onMainThread {
            val height = document.height
            document.discardContentIfPossible()
            assertFalse(document.isHeightEstimated)
            document.prepare()
            assertEquals(LayoutState.LACKS_LINES, document.core.layoutState)
            assertEquals(height, document.height)
        }
        runJobs()
        assertEquals(2, calls)
        onMainThread { assertEquals(LayoutState.COMPLETE, document.core.layoutState) }
    }

    @Test
    fun imagesAndCodeAreReadyToo() {
        val document = document("![A photo](photo.png)\n\n```js\nlet a\n```")
        var highlights = 0
        val highlighter = MarkdownCodeHighlighter {
            highlights++
            emptyList()
        }
        onMainThread {
            document.core.highlighting.thread = NowHighlightThread
            val style = MarkdownStyle {}
            document.prepareForDisplay(context, VIEW_WIDTH, style, TallImages, highlighter) {
                calls++
            }
        }
        runJobs()
        assertEquals(1, calls)
        assertEquals(1, highlights)
        assertTrue(onMainThreadGet { document.height } > 500)
    }

    /** A list keeps rows that have left it, and the app prepares their documents again. */
    @Test
    fun aViewOutsideAWindowKeepsItsImages() {
        val document = document("![A photo](photo.png)")
        onMainThread {
            val view = brightView()
            view.imageLoader = TallImages
            view.document = document
            document.prepare()
            while (workers.runJob()) Unit
            assertTrue(document.height > 500)
        }
    }

    /** Nothing else starts the layout of the images for a view that is in no window. */
    @Test
    fun imagesThatAViewGetsRightAfterTheCallAreReadyToo() {
        val document = document("![A photo](photo.png)")
        onMainThread { document.prepare() }
        runJobs()
        onMainThread {
            val view = brightView().also { it.document = document }
            document.prepare()
            view.imageLoader = TallImages
        }
        repeat(2) { runJobs() }
        assertEquals(2, calls)
        assertTrue(onMainThreadGet { document.height } > 500)
    }

    /** An app can draw a view into a picture that no window ever shows. */
    @Test
    fun aViewOutsideAWindowDrawsItsOwnLayout() {
        val document = document(longText(8))
        onMainThread {
            val view = brightView().also { it.document = document }
            view.layoutAt(VIEW_WIDTH)
            val height = document.height
            document.prepare(width = VIEW_WIDTH / 2)
            while (workers.runJob()) Unit
            assertTrue(document.height > height)
            view.picture()
            assertEquals(height, document.height)
        }
    }

    private object TallImages : MarkdownImageLoader {
        override fun size(image: MarkdownImage, maxWidth: Int, lineHeight: Int): Size =
            Size(100, 500)

        override fun load(image: MarkdownImage, target: MarkdownImageTarget): AutoCloseable =
            AutoCloseable {}
    }

    /** Calls the highlighter at once. */
    private object NowHighlightThread : HighlightThread {
        override fun run(work: () -> Unit, followUp: () -> Unit) {
            work()
            followUp()
        }

        override fun runLater(milliseconds: Long, work: () -> Unit) = Unit
    }

    private fun document(text: String): MarkdownDocument =
        onMainThreadGet { MarkdownDocument(text).apply { core.workers = workers } }

    private fun MarkdownDocument.prepare(
        width: Int = VIEW_WIDTH,
        style: MarkdownStyle = MarkdownStyle {},
        renderers: List<MarkdownCodeBlockRenderer<*>> = emptyList(),
    ) = prepareForDisplay(context, width, style, codeBlockRenderers = renderers) { calls++ }

    /** Runs all jobs, and what the main thread does after them. */
    private fun runJobs() {
        onMainThread { while (workers.runJob()) Unit }
        waitForMainThread()
    }

    private fun waitForMainThread() = onMainThread {}

    private fun <T : Any> onMainThreadGet(work: () -> T): T {
        lateinit var result: T
        onMainThread { result = work() }
        return result
    }
}
