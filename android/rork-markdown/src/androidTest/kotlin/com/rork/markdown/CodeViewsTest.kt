package com.rork.markdown

import android.content.Context
import android.graphics.Color
import android.view.View
import android.widget.ScrollView
import com.rork.markdown.drawing.Heights
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotEquals
import kotlin.test.assertNotSame
import kotlin.test.assertSame
import kotlin.test.assertTrue

/** How views of an app show blocks of code. */
internal class CodeViewsTest {
    private val workers = TestWorkers()

    /** A view that counts how often it was measured. */
    private class Chart(context: Context) : View(context) {
        var code = ""
        var measureCount = 0

        /** Returns the height at a width, or `null` for a chart that has the same one at any width. */
        var heightAt: ((Int) -> Int)? = null

        override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
            measureCount++
            heightAt?.let { minimumHeight = it(MeasureSpec.getSize(widthMeasureSpec)) }
            super.onMeasure(widthMeasureSpec, heightMeasureSpec)
        }
    }

    /** Draws a chart as high as its code says. */
    private class Charts(val name: String = "charts") : MarkdownCodeBlockRenderer<Chart> {
        val created = ArrayList<Chart>()
        val bound = ArrayList<String>()
        var recycled = 0

        /** How long a view takes to show its code, in milliseconds. */
        var bindingTime = 0L

        override fun drawsBlocks(language: String?): Boolean = language == "chart"

        override fun onCreateView(context: Context): Chart = Chart(context).also { created += it }

        override fun onBindView(view: Chart, code: MarkdownCode) {
            bound += code.text
            Thread.sleep(bindingTime)
            view.code = code.text
            view.minimumHeight = code.text.trim().toInt()
            view.setBackgroundColor(Color.RED)
        }

        override fun onViewRecycled(view: Chart) {
            recycled++
        }

        override fun equals(other: Any?): Boolean = other is Charts && other.name == name

        override fun hashCode(): Int = name.hashCode()
    }

    /** The built-in block shows until the fence ends the code, and other languages keep it. */
    @Test
    fun aBlockThatEndedShowsInAViewOfTheApp() {
        val charts = Charts()
        val view = view("Above\n\n```chart\n30", charts, isFinished = false)
        TestScreen(view).use { screen ->
            screen.onScreen { assertEquals(0, view.childCount) }
            screen.frame { view.document!!.append("0\n```\n\nBelow\n\n```kotlin\nval a = 1\n```\n") }
            screen.runJobs()
            screen.onScreen {
                val chart = view.getChildAt(0) as Chart
                assertEquals(listOf("300"), charts.bound)
                assertEquals(1, view.childCount)
                assertEquals(VIEW_WIDTH, chart.width)
                assertEquals(300, chart.height)
                val core = view.document!!.core
                val place = core.codeViews(0, core.height).single()
                assertEquals(chart.top, view.textTop + place.frame.top)
                assertEquals(chart.bottom, view.textTop + place.frame.bottom)
                val rows = core.codeRows(0, core.height)!!.rows
                assertEquals(1, rows.size)
                assertTrue(rows.single().card.top > place.frame.bottom)
                assertFalse(view.document!!.isHeightEstimated)
            }
        }
    }

    /** The heights stay with the document, and only the blocks near the screen have views. */
    @Test
    fun onlyTheBlocksNearTheScreenHaveViews() {
        val charts = Charts()
        val text = (1..60).joinToString("\n\n") { "Part $it\n\n```chart\n${200 + it}\n```" }
        val view = view(text, charts)
        TestScreen(view).use { screen ->
            screen.rest()
            screen.onScreen { assertTrue(view.childCount in 4..12, "${view.childCount}") }
            repeat(40) { screen.frame { screen.scrollView.scrollBy(0, 400) } }
            screen.rest()
            screen.onScreen {
                assertTrue(view.childCount in 4..16, "${view.childCount}")
                assertTrue(charts.created.size < 24, "${charts.created.size}")
                assertTrue(charts.recycled > 20, "${charts.recycled}")
                val visible = view.visiblePart()!!
                val area = Heights(visible.top - view.textTop, visible.bottom - view.textTop)
                val places = view.document!!.core.codeViews(area.top, area.bottom)
                assertTrue(places.isNotEmpty())
                for (place in places) {
                    val chart = view.codeViews.viewOf(place.id.block) as Chart
                    assertEquals(place.frame.top, chart.top - view.textTop)
                    assertEquals(chart.minimumHeight, chart.height)
                }
            }
        }
    }

    /**
     * Each view takes longer than a frame has time for views ahead of the screen.
     *
     * The time passes too while a busy device runs something else, so a frame can have none left for
     * a view. The next frame then goes on.
     */
    @Test
    fun theBlocksAheadOfTheScreenShareTheTimeOfAFrame() {
        val charts = Charts()
        charts.bindingTime = 20
        val text = (1..60).joinToString("\n\n") { "Part $it\n\n```chart\n60\n```" }
        val view = view(text, charts)
        TestScreen(view).use { screen ->
            screen.rest()
            val counts = ArrayList<Int>()
            screen.frames { step ->
                if (step == 0) {
                    charts.bound.clear()
                    view.document = MarkdownDocument(text).apply { finish() }
                }
                counts += charts.bound.size
                step == 0 || !view.hasViewsNearTheScreen()
            }
            val steps = counts.dropWhile { it == 0 }.zipWithNext { before, after -> after - before }
            assertTrue(steps.size > 3 && steps.all { it <= 1 }, "$counts")
            assertTrue(counts.first { it > 0 } > 4, "$counts")
        }
    }

    @Test
    fun aListThatEqualsTheEarlierOneMakesNoViewAgain() {
        val charts = Charts()
        val view = view("```chart\n100\n```", charts)
        TestScreen(view).use { screen ->
            val chart = screen.onScreen { view.getChildAt(0) as Chart }
            val measured = screen.onScreen { chart.measureCount }
            screen.frame { view.codeBlockRenderers = listOf(Charts()) }
            screen.onScreen {
                assertSame(chart, view.getChildAt(0))
                assertEquals(measured, chart.measureCount)
            }
            val others = Charts("others")
            screen.frame { view.codeBlockRenderers = listOf(others) }
            screen.onScreen {
                assertEquals(listOf(view.getChildAt(0)), others.created.toList<View>())
                assertEquals(1, charts.recycled)
            }
            screen.frame { view.codeBlockRenderers = emptyList() }
            screen.onScreen { assertEquals(0, view.childCount) }
        }
    }

    /** A text that changes elsewhere keeps the view of its chart, which can hold a state. */
    @Test
    fun aBlockWithTheSameCodeKeepsItsViewWhenTheTextChanges() {
        val charts = Charts()
        val view = view("Old\n\n```chart\n100\n```", charts)
        TestScreen(view).use { screen ->
            val chart = screen.onScreen { view.getChildAt(0) }
            screen.frame { view.document!!.show("New\n\nMore\n\n```chart\n100\n```") }
            screen.rest()
            screen.onScreen {
                assertSame(chart, view.getChildAt(0))
                assertEquals(listOf("100"), charts.bound)
            }
            screen.frame { view.document!!.show("New\n\nMore\n\n```chart\n150\n```") }
            screen.rest()
            screen.onScreen {
                assertEquals(150, view.getChildAt(0).height)
                assertEquals(listOf("100", "150"), charts.bound)
            }
        }
    }

    /** A reader below the chart keeps their line, and one above it sees the text below move. */
    @Test
    fun aViewThatAsksForAnotherHeightMovesOnlyWhatIsBelowTheReader() {
        val view = view("${numberedText(4)}\n\n```chart\n100\n```\n\n${longText(20)}", Charts())
        TestScreen(view).use { screen ->
            screen.runJobs()
            val chart = screen.onScreen { view.getChildAt(0) as Chart }
            screen.frame { screen.scrollView.scrollTo(0, chart.bottom + 50) }
            for (height in listOf(400, 60)) {
                val text = screen.onScreen(view::shownText)
                val (start, end) = screen.onScreen { screen.scrollView.scrollY to view.height }
                screen.afterDrawing = { assertEquals(text, view.shownText()) }
                screen.frame { chart.minimumHeight = height }
                screen.rest()
                screen.onScreen {
                    assertEquals(height, chart.height)
                    assertNotEquals(start, screen.scrollView.scrollY)
                    assertEquals(view.height - end, screen.scrollView.scrollY - start)
                }
            }
        }
    }

    /** The document still has the height for the first width from before the change. */
    @Test
    fun aViewThatChangedAtAnotherWidthHasItsNewHeightAtTheFirstOne() {
        val charts = Charts()
        val view = view("Above\n\n```chart\n300\n```\n\nBelow", charts)
        TestScreen(view).use { screen ->
            val chart = charts.created.single()
            screen.frame { chart.heightAt = { width -> if (width < VIEW_WIDTH) 100 else 300 } }
            screen.frame { view.setPadding(0, 0, 100, 0) }
            screen.frame {
                chart.heightAt = { 100 }
                chart.requestLayout()
            }
            screen.frame { view.setPadding(0, 0, 0, 0) }
            screen.rest()
            screen.onScreen {
                val place = view.document!!.core.codeViews(0, view.height).single()
                assertEquals(100, place.frame.height())
                assertEquals(100, chart.height)
            }
        }
    }

    /**
     * Each view has another height after each layout, and then asks the next one for a layout, or
     * itself when it is alone. Once they keep their heights, the window comes to rest although they
     * go on asking.
     */
    @Test
    fun viewsThatNeverSettleLeaveTheMainThreadItsTime() {
        for (count in 1..2) {
            val views = ArrayList<Restless>()
            val renderer =
                object : MarkdownCodeBlockRenderer<Restless> {
                    override fun onCreateView(context: Context): Restless =
                        Restless(context, views).also { views += it }

                    override fun onBindView(view: Restless, code: MarkdownCode) = Unit
                }
            val view = view("Above\n\n" + "```\ncode\n```\n\nBelow\n\n".repeat(count), Charts())
            onMainThread { view.codeBlockRenderers = listOf(renderer) }
            TestScreen(view).use { screen ->
                fun layouts() = views.sumOf(Restless::layoutCount) / count
                val earlier = screen.onScreen { layouts() to screen.preparedFrames }
                repeat(10) { screen.idleFrame() }
                val (layouts, frames) =
                    screen.onScreen {
                        layouts() - earlier.first to screen.preparedFrames - earlier.second
                    }
                assertTrue(frames >= 5, "$frames")
                assertTrue(layouts in frames..3 * frames, "$layouts in $frames")
                screen.onScreen { for (restless in views) restless.isRestless = false }
                screen.rest()
                screen.onScreen {
                    val places = view.document!!.core.codeViews(0, view.height)
                    assertEquals(views.map(View::getHeight), places.map { it.frame.height() })
                }
            }
        }
    }

    private class Restless(context: Context, val views: List<Restless>) : View(context) {
        var layoutCount = 0
        var isRestless = true

        override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
            val width = MeasureSpec.getSize(widthMeasureSpec)
            setMeasuredDimension(width, 100 + layoutCount % 50)
        }

        override fun layout(left: Int, top: Int, right: Int, bottom: Int) {
            super.layout(left, top, right, bottom)
            if (isRestless) layoutCount++
            views[(views.indexOf(this) + 1) % views.size].requestLayout()
        }
    }

    @Test
    fun aTextWithoutAWindowIsAsHighAsItsViews() = onMainThread {
        val charts = Charts()
        val text = (1..9).joinToString("\n\n") { "Part $it\n\n```chart\n${100 * it}\n```" }
        val view = brightView()
        view.codeBlockRenderers = listOf(charts)
        view.document = MarkdownDocument(text).apply { finish() }
        view.layoutAt()
        assertFalse(view.document!!.isHeightEstimated)
        assertEquals(1, charts.created.size)
        assertEquals(0, view.childCount)
        val height = view.height
        assertTrue(height > 4500, "$height")
        val picture = view.picture()
        assertEquals(9, view.childCount)
        assertEquals(4500, (0 until height).count { picture.getPixel(9, it) == Color.RED })
        assertNotSame(view.getChildAt(0), view.getChildAt(1))
    }

    private fun view(text: String, charts: Charts, isFinished: Boolean = true): MarkdownView {
        lateinit var view: MarkdownView
        onMainThread {
            view = brightView()
            view.codeBlockRenderers = listOf(charts)
            val document = MarkdownDocument(text).withWorkers(workers)
            if (isFinished) document.finish()
            view.document = document
        }
        return view
    }

    /** Returns whether every block has its view down to half a window below the window. */
    private fun MarkdownView.hasViewsNearTheScreen(): Boolean {
        val place = IntArray(2).also(::getLocationInWindow)
        val bottom = rootView.height * 3 / 2 - place[1] - textTop
        return document!!.core.codeViews(0, bottom).all { codeViews.viewOf(it.id.block) != null }
    }

    private fun MarkdownDocument.show(text: String) {
        this.text = text
        finish()
    }

    private fun TestScreen<ScrollView>.runJobs() {
        frames { workers.runJob() }
        rest()
    }
}
