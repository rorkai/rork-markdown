package com.rork.markdown

import android.widget.ScrollView
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue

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

    /** Runs a test on the main thread while the rest of a long text waits for its job. */
    private fun withJob(test: (MarkdownView, TestScreen<ScrollView>) -> Unit) {
        val view = viewOf(TEXT)
        TestScreen(view).use { screen ->
            screen.onScreen {
                assertEquals(1, workers.jobs.size)
                test(view, screen)
            }
        }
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
