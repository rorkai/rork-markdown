package com.rork.markdown

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.os.Build
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.LinearLayout
import android.widget.ScrollView
import com.rork.markdown.drawing.Heights
import java.nio.ByteBuffer
import kotlin.math.abs
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before

/** Counts the render nodes of long texts in a window, which hold the drawing of their fragments. */
internal class RenderNodesTest {
    private val workers = TestWorkers()

    /** How often a view asked to be drawn. */
    private var invalidations = 0

    @Before
    fun skipVersionsWithoutText() {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.S)
    }

    @Test
    fun aFrameThatShowsNewTextRecordsOnlyTheScreenAndTheNextOneItsNeighbors() {
        val view = viewOf(longText())
        screenOf(view).use { screen ->
            for (place in listOf(0, view.height / 2, view.height, 0)) {
                val counts = mutableListOf<Int>()
                screen.afterDrawing = { counts += view.nodeCount }
                screen.frame { screen.scrollView.scrollTo(0, place) }
                screen.afterDrawing = {}
                screen.rest()
                screen.onScreen {
                    if (place != 0) assertEquals(view.fragmentsNear(0f), counts.first())
                    assertEquals(view.fragmentsNear(1f), view.nodeCount)
                }
            }
        }
    }

    @Test
    fun aScrollDrawsNothingUntilHalfAWindowIsLeft() {
        val view = viewOf(longText())
        screenOf(view).use { screen ->
            screen.frame { screen.scrollView.scrollTo(0, view.height / 2) }
            screen.rest()
            val step = view.rootView.height / 8
            val drawn = screen.onScreen { view.nodeCount to invalidations }
            for (distance in listOf(step, step, step, -4 * step, -2 * step)) {
                screen.frame { screen.scrollView.scrollBy(0, distance) }
                assertEquals(drawn, screen.onScreen { view.nodeCount to invalidations })
            }
            screen.frame { screen.scrollView.scrollBy(0, -2 * step) }
            screen.rest()
            screen.onScreen {
                assertEquals(drawn.second + 1, invalidations)
                assertEquals(view.fragmentsNear(1f), view.nodeCount)
            }
        }
    }

    @Test
    fun aTextFarFromTheWindowHasNoNodes() {
        val first = viewOf(longText())
        val second = viewOf(longText())
        screenOf(first, second).use { screen ->
            screen.onScreen { assertEquals(0, second.nodeCount) }
            screen.frame { screen.scrollView.scrollTo(0, first.height + second.height / 2) }
            screen.rest()
            screen.onScreen {
                assertEquals(0, first.nodeCount)
                assertTrue(second.nodeCount > 0)
                screen.removeViews()
                assertNull(second.renderer)
            }
        }
    }

    @Test
    fun aViewThatIsScaledOrScrolledItselfHasNodesForWhatTheWindowShows() {
        val view = viewOf(longText())
        screenOf(view).use { screen ->
            val changes =
                listOf(
                    { view.scaleY = 0.25f },
                    { view.scaleY = 1f },
                    { view.scrollTo(0, view.height / 2) },
                )
            screen.onScreen { view.pivotY = 0f }
            for (change in changes) {
                screen.frame(change)
                screen.rest()
                screen.onScreen { assertEquals(view.fragmentsNear(1f), view.nodeCount) }
            }
        }
    }

    /**
     * Draws a text one row of pixels at a time, also those between two cards in a quote, where only
     * the rule of the quote shows.
     *
     * Android blends the round corners of a card and of the symbol of a button a little differently
     * when it draws a part of them. A red part that is missing would differ by 255.
     */
    @Test
    fun theRowsOfATextDrawTheWholeText() = onMainThread {
        val view = brightView()
        view.document =
            MarkdownDocument(
                """
                > Quote
                >
                > ```
                > one
                > ```
                >
                > ```
                > two
                > ```
                >
                > 1. ```
                >    three
                >    ```
                >
                >    Text of the item
                > 2. > ```
                >    > four
                >    > ```
                >
                > The end

                ```
                five
                ```
                """
                    .trimIndent(),
            )
        val whole = view.layoutAt().picture()
        val rows = Bitmap.createBitmap(view.width, view.height, Bitmap.Config.ARGB_8888)
        rows.eraseColor(Color.WHITE)
        for (row in 0 until view.height) {
            val canvas = Canvas(rows)
            canvas.clipRect(0, row, view.width, row + 1)
            view.draw(canvas)
        }
        assertTrue(Color.RED in whole.colors())
        val difference = whole.largestDifference(rows)
        assertTrue(difference < 100, "A pixel differs by $difference.")
    }

    /** Returns how far a channel of a pixel is from the same one in another picture at most. */
    private fun Bitmap.largestDifference(other: Bitmap): Int {
        val channels = { bitmap: Bitmap ->
            ByteBuffer.allocate(bitmap.byteCount).also(bitmap::copyPixelsToBuffer).array()
        }
        val (own, others) = channels(this) to channels(other)
        return own.indices.maxOf { abs(own[it].toUByte().toInt() - others[it].toUByte().toInt()) }
    }

    private fun viewOf(text: String): MarkdownView {
        lateinit var view: MarkdownView
        onMainThread {
            view = brightView()
            view.document = MarkdownDocument(text).withWorkers(workers)
        }
        return view
    }

    /** Opens a window with views below each other, whose texts are laid out and at rest. */
    private fun screenOf(vararg views: MarkdownView): TestScreen<ScrollView> {
        val screen = TestScreen { context ->
            val content =
                object : LinearLayout(context) {
                    override fun onDescendantInvalidated(child: View, target: View) {
                        super.onDescendantInvalidated(child, target)
                        if (target is MarkdownView) invalidations++
                    }
                }
            content.orientation = LinearLayout.VERTICAL
            for (view in views) content.addView(view, MATCH_PARENT, WRAP_CONTENT)
            ScrollView(context).apply { addView(content) }
        }
        screen.onScreen { while (workers.runJob()) Unit }
        screen.rest()
        return screen
    }

    private val MarkdownView.nodeCount: Int
        get() = renderer?.nodeCount ?: 0

    /** Returns the number of fragments in the window and in a part of a window around it. */
    private fun MarkdownView.fragmentsNear(windows: Float): Int {
        val place = IntArray(2)
        getLocationInWindow(place)
        val size = (rootView.height / scaleY).toInt()
        val top = (-place[1] / scaleY).toInt() + scrollY - textTop
        val near = Heights(top, top + size).extended((windows * size).toInt())
        return document!!.core.allPlaces().count { near.overlaps(it.heights) }
    }

    private companion object {
        fun longText(): String =
            (1..80).joinToString("\n\n") { "$it " + "some words of a text ".repeat(10 + it % 9) }
    }
}
