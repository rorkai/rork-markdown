package com.rork.markdown

import android.content.Context
import android.view.View
import android.view.animation.AnimationUtils
import android.widget.ScrollView
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertSame

/** How views of an app show blocks of code while the code arrives. */
internal class StreamingCodeViewsTest {
    private val workers = TestWorkers()

    /** A view that is as high as its lines, and does not ask for a layout when it gets some. */
    private class Log(context: Context) : View(context) {
        var text = ""

        override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
            val height = LINE_HEIGHT * text.lines().size
            setMeasuredDimension(MeasureSpec.getSize(widthMeasureSpec), height)
        }
    }

    /** Notes what each view gets. */
    private class Logs : MarkdownStreamingCodeBlockRenderer<Log> {
        val calls = ArrayList<String>()

        /** The times of the frames of the calls. */
        val times = ArrayList<Long>()

        override fun drawsBlocks(language: String?): Boolean = language == "log"

        override fun onCreateView(context: Context): Log = Log(context)

        override fun onBindView(view: Log, code: MarkdownCode) {
            calls += "bind ${code.text}"
            times += AnimationUtils.currentAnimationTimeMillis()
            view.text = code.text
        }

        override fun onAppendCode(view: Log, code: String) {
            calls += "append $code"
            times += AnimationUtils.currentAnimationTimeMillis()
            view.text += code
        }
    }

    @Test
    fun aViewGetsWhatArrivesOnceInAFrame() {
        val logs = Logs()
        val view = view("Above\n\n```log\none", logs)
        TestScreen(view).use { screen ->
            val (document, log) = screen.onScreen { view.document!! to view.getChildAt(0) as Log }
            screen.frame { for (piece in listOf(" 1", "\n", "tw")) document.append(piece) }
            screen.frame { document.append("o\n") }
            screen.frame { document.append("\nfour\n```\n\nBelow") }
            screen.frame { document.finish() }
            screen.runJobs()
            screen.onScreen {
                assertEquals(
                    listOf("bind one", "append  1\ntw", "append o", "append \n\nfour"),
                    logs.calls,
                )
                assertSame(log, view.getChildAt(0))
                assertEquals(4 * LINE_HEIGHT, log.height)
                val place = document.core.codeViews(0, view.height).single()
                assertEquals(log.height, place.frame.height())
                assertEquals(place.frame.top, log.top - view.textTop)
            }
        }
    }

    /** A listener of a layout adds the second piece, after the view got the first one. */
    @Test
    fun aPieceBetweenTheLayoutAndTheDrawingWaitsForTheNextFrame() {
        val logs = Logs()
        val view = view("```log\none", logs)
        TestScreen(view).use { screen ->
            var pieces = listOf<String>()
            screen.onScreen {
                view.addOnLayoutChangeListener { _, _, _, _, _, _, _, _, _ ->
                    val document = view.document!!
                    pieces.forEach(document::append)
                    pieces = emptyList()
                }
            }
            screen.frame {
                pieces = listOf("\nthree")
                view.document!!.append("\ntwo")
                view.requestLayout()
            }
            screen.rest()
            screen.onScreen {
                assertEquals(listOf("bind one", "append \ntwo", "append \nthree"), logs.calls)
                assertEquals(3, logs.times.toSet().size)
                assertEquals(3 * LINE_HEIGHT, view.getChildAt(0).height)
            }
        }
    }

    /** The mark at the start of the second piece belongs to the letter before it. */
    @Test
    fun aViewGetsAllCodeAgainWhenItChangedBeforeItsEnd() {
        val logs = Logs()
        val view = view("```log\ncafe", logs)
        TestScreen(view).use { screen ->
            screen.frame { view.document!!.append("\u0301 open") }
            screen.frame { view.document!!.text = "```log\ntea" }
            screen.onScreen {
                assertEquals(listOf("bind cafe", "bind cafe\u0301 open", "bind tea"), logs.calls)
                assertEquals(1, view.childCount)
            }
        }
    }

    /** The text above the block changes, as when an app puts a corrected text in place of the first. */
    @Test
    fun aViewStaysWhenTheTextAroundTheCodeThatItGotChanges() {
        val logs = Logs()
        val view = view("Above\n\n```log\none", logs)
        TestScreen(view).use { screen ->
            val log = screen.onScreen { view.getChildAt(0) }
            for (piece in listOf("\ntwo", "\nthree")) screen.frame { view.document!!.append(piece) }
            screen.frame { view.document!!.text = "New\n\nText\n\n```log\none\ntwo\nthree" }
            screen.onScreen {
                assertEquals(listOf("bind one", "append \ntwo", "append \nthree"), logs.calls)
                assertSame(log, view.getChildAt(0))
            }
        }
    }

    /** The view goes far above the screen, where nothing asks for the code that arrives. */
    @Test
    fun aViewThatComesBackHasTheCodeThatArrivedSince() {
        val logs = Logs()
        val lines = "line\n".repeat(20)
        val view = view("${"Text\n\n".repeat(100)}```log\n$lines", logs)
        TestScreen(view).use { screen ->
            screen.onScreen { assertEquals(emptyList(), logs.calls) }
            screen.frame { view.document!!.append(lines) }
            screen.frame { screen.scrollView.scrollTo(0, view.height) }
            screen.rest()
            val log = screen.onScreen {
                assertEquals(listOf("bind ${(lines + lines).trimEnd()}"), logs.calls)
                view.getChildAt(0) as Log
            }
            screen.frame { screen.scrollView.scrollTo(0, 0) }
            screen.rest()
            screen.frame { view.document!!.append("last") }
            screen.frame { screen.scrollView.scrollTo(0, view.height) }
            screen.rest()
            screen.onScreen {
                assertEquals(2, logs.calls.size)
                assertEquals("bind $lines${lines}last", logs.calls.last())
                assertSame(log, view.getChildAt(0))
                assertEquals(41 * LINE_HEIGHT, log.height)
            }
        }
    }

    private fun view(text: String, logs: Logs): MarkdownView {
        lateinit var view: MarkdownView
        onMainThread {
            view = brightView()
            view.codeBlockRenderers = listOf(logs)
            view.document = MarkdownDocument(text).withWorkers(workers)
        }
        return view
    }

    private fun TestScreen<ScrollView>.runJobs() {
        frames { workers.runJob() }
        rest()
    }

    private companion object {
        const val LINE_HEIGHT = 40
    }
}
