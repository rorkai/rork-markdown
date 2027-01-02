package com.rork.markdown

import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Rect
import android.os.SystemClock
import android.util.Size
import android.view.MotionEvent
import android.view.View
import com.rork.markdown.images.PlacedImage
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

/** Shows images in the cells of a table, which scrolls sideways. */
internal class TableImagesTest {
    private val loader = TestLoader()

    /** The words push the last column past the edge of the card. */
    private val table =
        "| ![First](first) | ${"Some words ".repeat(8)} | [![Linked](linked)](https://example.com) " +
            "| ![Last](last) |\n| - | - | - | - |\n"

    @Test
    fun aPictureMovesWithItsTableAndEndsAtTheEdgeOfTheCard() {
        val view = viewInWindow()
        TestScreen(view).use { screen ->
            screen.rest()
            screen.frame {
                loader.target("first").drawable = picture(FIRST)
                loader.target("last").drawable = picture(LAST)
            }
            screen.rest()
            val end = screen.onScreen { view.cards.single().offsets.last }
            assertTrue(end > 0)
            for (offset in listOf(0, end / 2, end - 10, end)) {
                screen.frame { view.scroll(view.cards.single(), offset) }
                val shown = screen.pictureOf(view)
                for ((source, color) in listOf("first" to FIRST, "last" to LAST)) {
                    val frame = screen.onScreen { view.shown(source) }
                    assertEquals(frame, shown.areaOf(color), "$source at $offset")
                }
            }
            assertNull(screen.onScreen { view.shown("first") })
            assertNotNull(screen.onScreen { view.shown("last") })
        }
    }

    /** The text decides how many columns a table has, and each picture takes memory of the app. */
    @Test
    fun aPictureFarBesideTheCardLoadsOnceTheTableScrollsThere() {
        for (word in listOf("Word", "كلمة")) {
            loader.loads.clear()
            val cells = (0 until 40).joinToString(" | ") { "![$word]($it)" }
            val names = (0 until 40).joinToString(" | ") { word }
            val view = viewInWindow("| $names |\n|${" - |".repeat(40)}\n| $cells |")
            TestScreen(view).use { screen ->
                screen.rest()
                val (offsets, width) =
                    screen.onScreen { view.cards.single().let { it.offsets to it.frame.width() } }
                val end = if (offsets.last > 0) offsets.last else offsets.first
                for (offset in listOf(0, end / 2, 0)) {
                    screen.frame { view.scroll(view.cards.single(), offset) }
                    screen.rest()
                    val near = screen.onScreen {
                        val card = view.cards.single().frame
                        val left = card.left + offset - width / 2
                        val right = card.right + offset + width / 2
                        view.boxes().filter { it.frame.right > left && it.frame.left < right }
                    }
                    assertTrue(near.size in 3..20, "${near.size}")
                    val open = screen.onScreen { loader.open.toSet() }
                    assertEquals(near.map { it.image.source }.toSet(), open, "$word at $offset")
                }
            }
        }
    }

    @Test
    fun aTapFindsThePictureWhereTheTableShowsIt() {
        val view = viewInWindow()
        val taps = mutableListOf<String>()
        onMainThread {
            view.setOnLinkClickListener { _, uri -> taps.add("$uri") }
            view.setOnImageClickListener { _, image -> taps += image.source }
        }
        TestScreen(view).use { screen ->
            screen.rest()
            screen.onScreen { view.tap(view.shown("first")!!) }
            screen.frame { view.scroll(view.cards.single(), view.cards.single().offsets.last) }
            screen.onScreen {
                val place = view.boxes().first { it.image.source == "first" }.frame
                view.tap(place)
                view.tap(view.shown("linked")!!)
                view.tap(view.shown("last")!!)
            }
            val expected = listOf("first", "https://example.com", "last")
            assertEquals(expected, screen.onScreen { taps.toList() })
        }
    }

    /**
     * A reader at the end goes up while the pictures of the last table arrive and make it higher.
     * The text must not take them back.
     */
    @Test
    fun aReaderWhoLeavesTheEndStaysAwayWhilePicturesArrive() {
        loader.sizes.clear()
        val rows = (1..12).joinToString("\n") { "| $it | ![Tall]($it) |" }
        val view = viewInWindow("Text\n\n".repeat(40) + "| a | b |\n| - | - |\n$rows")
        TestScreen(view).use { screen ->
            screen.rest()
            screen.frame { screen.scrollView.fullScroll(View.FOCUS_DOWN) }
            screen.rest()
            fun distanceToEnd(): Int = screen.onScreen {
                view.bottom - screen.scrollView.height - screen.scrollView.scrollY
            }
            assertEquals(0, distanceToEnd())
            val time = SystemClock.uptimeMillis()
            fun send(action: Int, step: Int) {
                val (now, y) = time + 10 * step to 200f + 25 * step
                val event = MotionEvent.obtain(time, now, action, 200f, y, 0)
                screen.scrollView.dispatchTouchEvent(event)
                event.recycle()
            }
            screen.frame { send(MotionEvent.ACTION_DOWN, 0) }
            for (step in 1..12) {
                screen.frame {
                    send(MotionEvent.ACTION_MOVE, step)
                    val load = loader.loads.getOrNull(step - 1)?.takeIf { !it.isClosed }
                    load?.target?.drawable = picture(Color.RED, 40, 120)
                }
            }
            screen.frame { send(MotionEvent.ACTION_UP, 12) }
            screen.rest()
            assertTrue(distanceToEnd() > 150, "${distanceToEnd()}")
        }
    }

    private fun viewInWindow(text: String = table): MarkdownView {
        lateinit var view: MarkdownView
        onMainThread {
            for (source in listOf("first", "linked", "last")) loader.sizes[source] = Size(90, 60)
            if (text != table) loader.sizes.clear()
            view =
                brightView().apply {
                    document = MarkdownDocument(text).withWorkers(ThreadedWorkers)
                    imageLoader = loader
                }
        }
        return view
    }

    private fun TestLoader.target(source: String): MarkdownImageTarget =
        loads.last { it.image.source == source }.target

    /** Returns the part of an image that the reader sees, in pixels of the view. */
    private fun MarkdownView.shown(source: String): Rect? {
        val image: PlacedImage = boxes().first { it.image.source == source }
        return shownFrame(image, cards.single())
    }

    private fun MarkdownView.tap(frame: Rect) {
        val time = SystemClock.uptimeMillis()
        for (action in listOf(MotionEvent.ACTION_DOWN, MotionEvent.ACTION_UP)) {
            val (x, y) = frame.exactCenterX() to frame.exactCenterY()
            dispatchTouchEvent(MotionEvent.obtain(time, time, action, x, y, 0))
        }
    }

    private fun Bitmap.areaOf(color: Int): Rect? {
        val area = Rect()
        for (y in 0 until height) {
            for (x in 0 until width) {
                if (getPixel(x, y) == color) area.union(Rect(x, y, x + 1, y + 1))
            }
        }
        return area.takeIf { !it.isEmpty }
    }

    private companion object {
        /** The colors of two pictures, which nothing else in the view has. */
        val FIRST = Color.rgb(250, 120, 10)
        val LAST = Color.rgb(10, 120, 250)
    }
}
