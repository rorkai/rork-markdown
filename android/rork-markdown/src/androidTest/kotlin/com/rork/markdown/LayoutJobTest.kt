package com.rork.markdown

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.os.Build
import android.widget.ScrollView
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import org.junit.Assume.assumeTrue

/** Lets jobs end at the wrong time for their document. */
internal class LayoutJobTest {
    private val workers = TestWorkers()

    @Test
    fun aJobThatEndsAfterItsDocumentIsClosedChangesNothing() = withJob { view, _ ->
        view.document!!.close()
        assertTrue(workers.runJob())
        assertFalse(workers.runJob())
    }

    @Test
    fun aDocumentThatIsClosedWhileItsJobRunsTakesNoResult() = withJob { view, _ ->
        val (work, followUp) = workers.jobs.removeFirst()
        work()
        view.document!!.close()
        followUp()
        assertEquals(0, workers.jobs.size)
    }

    @Test
    fun aNewWidthStopsTheJobAndStartsAnother() {
        val view = viewOf(TEXT)
        TestScreen(view).use { screen ->
            val (work, followUp) = screen.onScreen { workers.jobs.single() }
            screen.frame { screen.setWidth(VIEW_WIDTH / 2) }
            screen.onScreen {
                assertEquals(2, workers.jobs.size)
                workers.jobs.removeFirst()
                work()
                val revision = view.document!!.core.revision
                followUp()
                assertEquals(revision, view.document!!.core.revision)
                while (workers.runJob()) Unit
                assertEquals(wholeHeight(VIEW_WIDTH / 2), view.document!!.core.height)
            }
        }
    }

    @Test
    fun textThatArrivesWhileAJobRunsShowsAfterTheNextOne() = withJob { view, screen ->
        view.document!!.append("\n\nMore text")
        assertEquals(1, workers.jobs.size)
        while (workers.runJob()) Unit
        val whole = brightView()
        whole.document = MarkdownDocument("$TEXT\n\nMore text")
        assertEquals(whole.layoutAt().height, view.document!!.core.height)
        assertTrue(screen.scrollView.isLayoutRequested)
    }

    @Test
    fun aDocumentThatNoWindowShowsStartsNoJobs() {
        val view = viewOf(TEXT)
        TestScreen(view).use { screen ->
            screen.onScreen {
                screen.removeViews()
                while (workers.runJob()) Unit
                view.document!!.append("\n\n$TEXT")
                assertEquals(0, workers.jobs.size)
            }
        }
    }

    @Test
    fun aViewOutsideAWindowIsAsHighAsItsTextWhileAJobRuns() = withJob { view, screen ->
        screen.removeViews()
        assertEquals(wholeHeight(VIEW_WIDTH), view.layoutAt().height)
        assertTrue(workers.runJob())
        assertEquals(wholeHeight(VIEW_WIDTH), view.layoutAt().height)
    }

    /** The image that gets larger lies between the line that the app leaves and the one it goes to. */
    @Test
    fun anAppThatScrollsBeforeAJobEndsGetsToItsPlace() {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.S)
        val loader = TestLoader()
        val view = viewOf("$TEXT\n\n![](image)\n\n$TEXT")
        onMainThread { view.imageLoader = loader }
        TestScreen(view).use { screen ->
            screen.onScreen { while (workers.runJob()) Unit }
            screen.rest()
            val image = screen.onScreen { view.boxes().single().frame }
            screen.frame { screen.scrollView.scrollTo(0, image.bottom) }
            screen.rest()
            val place = image.top - TestScreen.SCREEN_HEIGHT / 4
            screen.onScreen {
                loader.loads.single().target.drawable = picture(Color.RED, VIEW_WIDTH, 2 * VIEW_WIDTH)
                screen.scrollView.scrollTo(0, place)
                while (workers.runJob()) Unit
            }
            screen.rest()
            screen.onScreen {
                assertTrue(view.boxes().single().frame.height() > image.height())
                assertEquals(place, screen.scrollView.scrollY)
            }
        }
    }

    /** The text above gets its whole height below the line that the app left. */
    @Test
    fun anAppThatScrollsToTheNextTextBeforeAJobEndsGetsThere() {
        val view = viewOf(TEXT)
        val next = viewOf(TEXT)
        TestScreen(view, next).use { screen ->
            val height = view.height
            screen.onScreen {
                screen.scrollView.scrollTo(0, next.top + 100)
                while (workers.runJob()) Unit
            }
            screen.rest()
            screen.onScreen {
                assertTrue(view.height != height)
                assertEquals(next.top + 100, screen.scrollView.scrollY)
            }
        }
    }

    @Test
    fun anAppThatScrollsAndChangesATextGetsToItsPlace() {
        val upper = 500
        val changes =
            listOf<(MarkdownDocument) -> Unit>(
                { it.append("\n\n$TEXT") },
                { it.text = "$TEXT\n\n$TEXT" },
                { it.text = "Other text\n\n$TEXT\n\n$TEXT" },
                { it.text = "Other text\n\n" + TEXT.take(TEXT.length / 2) },
            )
        for ((index, change) in changes.withIndex()) for (goesDown in listOf(true, false)) {
            val view = viewOf(TEXT)
            val next = viewOf(TEXT)
            TestScreen(view, next).use { screen ->
                screen.runJobs()
                val lower = screen.onScreen { next.top + 100 }
                screen.frame { screen.scrollView.scrollTo(0, if (goesDown) upper else lower) }
                screen.rest()
                screen.onScreen {
                    screen.scrollView.scrollTo(0, if (goesDown) lower else upper)
                    change(view.document!!)
                }
                screen.runJobs()
                screen.onScreen {
                    val place = if (goesDown) next.top + 100 else upper
                    assertEquals(place, screen.scrollView.scrollY, "Change $index, down $goesDown")
                }
            }
        }
    }

    @Test
    fun anAppThatShowsAnotherTextAndScrollsToItGetsThere() {
        for (place in listOf(0, 500)) {
            val view = viewOf(TEXT)
            val next = viewOf(TEXT)
            TestScreen(view, next).use { screen ->
                screen.runJobs()
                screen.frame { screen.scrollView.scrollTo(0, next.top + 100) }
                screen.rest()
                screen.onScreen {
                    view.document!!.text = "Other text\n\n$TEXT\n\n$TEXT"
                    screen.scrollView.scrollTo(0, place)
                }
                screen.runJobs()
                screen.onScreen { assertEquals(place, screen.scrollView.scrollY) }
            }
        }
    }

    /** The reader is far below the end of the first piece of the new text. */
    @Test
    fun aTextThatStartsOverInPiecesLeavesTheReaderInTheirPlace() {
        val view = viewOf(TEXT)
        TestScreen(view).use { screen ->
            screen.runJobs()
            screen.frame { screen.scrollView.scrollTo(0, 5_000) }
            screen.rest()
            screen.onScreen {
                view.document!!.text = "Other text"
                view.document!!.append("\n\n$TEXT")
                view.document!!.append("\n\n$TEXT")
            }
            screen.runJobs()
            screen.onScreen { assertEquals(5_000f, screen.scrollView.scrollY.toFloat(), 500f) }
        }
    }

    @Test
    fun anAppThatScrollsToTheEndAndAddsTextGetsToItsPlace() {
        val view = viewOf(TEXT)
        TestScreen(view).use { screen ->
            screen.runJobs()
            val end = screen.onScreen { view.height - screen.scrollView.height }
            screen.onScreen {
                screen.scrollView.scrollTo(0, end)
                view.document!!.append("\n\nOne more paragraph.\n\nAnd another one.")
                while (workers.runJob()) Unit
            }
            screen.runJobs()
            screen.onScreen { assertEquals(end, screen.scrollView.scrollY) }
        }
    }

    /**
     * The first rows of the table give its first column room for a narrow letter only. A frame leaves
     * the rows from the wide one on to the job, but a picture shows every row. The view cuts off what
     * is below its height, so it gets that of the whole text first.
     */
    @Test
    fun aPictureShowsTheRowsThatWaitForAJob() {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.S)
        val rows = (1..150).joinToString("\n") { "| ${if (it == 100) 'W' else 'i'} | Acme |" }
        val table = "| i | Name |\n| - | - |\n$rows"
        withJob(table) { view, _ ->
            val whole = brightView()
            whole.document = MarkdownDocument(table)
            val height = whole.layoutAt(view.width).height
            view.layout(view.left, view.top, view.right, view.top + height)
            assertTrue(picture(whole, height).sameAs(picture(view, height)))
        }
    }

    /** Returns a small picture of the first pixels of a view. */
    private fun picture(view: MarkdownView, height: Int): Bitmap {
        val scale = 0.25f
        val size = listOf(view.width, height).map { (it * scale).toInt() }
        val picture = Bitmap.createBitmap(size[0], size[1], Bitmap.Config.ARGB_8888)
        view.draw(Canvas(picture).apply { scale(scale, scale) })
        return picture
    }

    /** Runs a test on the main thread while the rest of a long text waits for its job. */
    private fun withJob(
        text: String = TEXT,
        test: (MarkdownView, TestScreen<ScrollView>) -> Unit,
    ) {
        val view = viewOf(text)
        TestScreen(view).use { screen ->
            screen.onScreen {
                assertEquals(1, workers.jobs.size)
                test(view, screen)
            }
        }
    }

    private fun TestScreen<*>.runJobs() {
        onScreen { while (workers.runJob()) Unit }
        rest()
    }

    private fun viewOf(text: String): MarkdownView {
        lateinit var view: MarkdownView
        onMainThread {
            view = brightView()
            view.document = MarkdownDocument(text).withWorkers(workers)
        }
        return view
    }

    private fun wholeHeight(width: Int): Int {
        val view = brightView()
        view.document = MarkdownDocument(TEXT)
        return view.layoutAt(width).height
    }

    private companion object {
        val TEXT =
            (1..200).joinToString("\n\n") { "Paragraph $it " + "with some words ".repeat(20) }
    }
}
