package com.rork.markdown

import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Rect
import android.os.Build
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import kotlin.math.abs
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before

/** Checks how much of the new content shows at times that the tests set. */
internal class ContentFadesTest {
    private var time = 0L
    private val workers = TestWorkers()

    /** Hardware bitmaps of a view take Android 13. */
    @Before
    fun skipEarlierVersions() {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU)
    }

    @Test
    fun newWordsFadeInOneAfterAnother() = withAnimations {
        onMainThread {
            val whole = picture("Swing low sweet chariot")
            val words = whole.words()
            assertEquals(4, words.size)
            val view = fadingView("Swing")
            assertEquals(1f, view.hardwarePicture().opacity(words[0], whole))
            view.add(" low sweet chariot")
            assertEquals(listOf(1f, 0f, 0f, 0f), view.opacities(words, whole))
            time += 120
            val opacities = view.opacities(words, whole)
            assertEquals(1f, opacities[0])
            assertEquals(opacities.sortedDescending(), opacities)
            assertTrue(opacities.toSet().size == 4 && opacities.all { it > 0 }, "$opacities")
            time += 1_000
            assertTrue(view.hardwarePicture().sameAs(whole))
        }
    }

    @Test
    fun aCardFadesInWithAllThatLiesOnIt() = withAnimations {
        onMainThread {
            val code = "\n\n```kotlin\nval length = 1\n```"
            val whole = picture("Swing$code")
            val view = fadingView("Swing")
            view.add(code)
            view.hardwarePicture()
            time += 100
            val card = Rect(whole.ink()).apply { top = height() / 3 }
            val parts = card.split(columns = 4, rows = 3)
            val opacities = view.opacities(parts, whole)
            val shown = opacities.average().toFloat()
            assertTrue(shown in 0.3f..0.8f, "$opacities")
            assertTrue(opacities.all { abs(it - shown) < 0.1f }, "$opacities")
            time += 1_000
            assertTrue(view.hardwarePicture().sameAs(whole))
        }
    }

    @Test
    fun theBoxOfAHeadingFadesInWithItsFirstWord() = withAnimations {
        onMainThread {
            val view = fadingView("Swing")
            view.style = MarkdownStyle { heading(1).backgroundColor = Color.BLACK }
            view.hardwarePicture()
            view.add("\n\n# Low")
            view.hardwarePicture()
            fun box() = Color.red(view.hardwarePicture().run { getPixel(width - 1, height - 1) })
            assertEquals(255, box())
            time += 100
            assertTrue(box() in 1..254)
            time += 1_000
            assertEquals(0, box())
        }
    }

    @Test
    fun aViewOfTheAppFadesInWithTheTextAroundIt() = withAnimations {
        onMainThread {
            val view = fadingView("Swing")
            view.codeBlockRenderers = listOf(TestBoxes)
            view.hardwarePicture()
            view.add("\n\n```\n```\n\nLow")
            view.hardwarePicture()
            fun box(): Int {
                val picture = view.hardwarePicture()
                val box = view.getChildAt(0)
                return Color.red(picture.getPixel(box.width / 2, box.top + box.height / 2))
            }
            assertEquals(255, box())
            time += 100
            assertTrue(box() in 1..254)
            time += 1_000
            assertEquals(0, box())
        }
    }

    /** The lowest line of the view is the border, and the formula scrolls inside it. */
    @Test
    fun aWideFormulaFadesInLikeItsBox() = withAnimations {
        onMainThread {
            val formula = "\n\n$$" + List(40) { "x" }.joinToString(" + ") + "$$"
            val view = fadingView("Swing")
            view.style = MarkdownStyle {
                mathBlock.borderWidth = 4f
                mathBlock.borderColor = Color.BLACK
                mathBlock.horizontalPadding = 20f
            }
            view.hardwarePicture()
            view.add(formula)
            view.hardwarePicture()
            time += 100
            val early = view.hardwarePicture()
            time += 1_000
            val whole = view.hardwarePicture()
            val (width, height) = whole.width to whole.height
            val box = early.opacity(Rect(0, height - 4, width, height), whole)
            assertTrue(box in 0.3f..0.8f, "$box")
            val inside = early.opacity(Rect(20, height - 20, width - 20, height - 6), whole)
            assertEquals(box, inside, 0.05f)
        }
    }

    @Test
    fun whatArrivesWhileTheViewIsAwayShowsAtOnce() = withAnimations {
        lateinit var view: MarkdownView
        TestScreen { context ->
            view = fadingView("Swing")
            val below = View(context).apply { minimumHeight = 2 * TestScreen.SCREEN_HEIGHT }
            context.scrollViewOf(view, below).apply { translationY = 300f }
        }.use { screen ->
            screen.add(" low", view)
            assertTrue(screen.onScreen { view.isFading() })
            screen.frame { view.visibility = View.INVISIBLE }
            screen.add(" sweet", view)
            screen.frame { view.visibility = View.VISIBLE }
            assertFalse(screen.onScreen { view.isFading() })

            screen.add(" chariot", view)
            assertTrue(screen.onScreen { view.isFading() })
            screen.frame { screen.scrollView.scrollTo(0, 2 * view.height) }
            screen.add(" coming", view)
            screen.frame { screen.scrollView.scrollTo(0, 0) }
            assertFalse(screen.onScreen { view.isFading() })

            screen.frame { screen.scrollView.scrollTo(0, 2 * view.height) }
            screen.frame { screen.scrollView.scrollTo(0, 0) }
            screen.add(" home", view)
            assertTrue(screen.onScreen { view.isFading() })

            fun setWidth(width: Int) =
                screen.frame { view.layoutParams = view.layoutParams.apply { this.width = width } }
            setWidth(0)
            screen.add(" to", view)
            setWidth(MATCH_PARENT)
            assertFalse(screen.onScreen { view.isFading() })
        }
    }

    /** Android draws no view without a height. */
    @Test
    fun theFirstWordsOfAnEmptyTextFadeIn() = withAnimations {
        lateinit var view: MarkdownView
        TestScreen { context ->
            view = fadingView("")
            context.scrollViewOf(view)
        }.use { screen ->
            screen.onScreen { assertEquals(0, view.height) }
            screen.add("Swing", view)
            assertTrue(screen.onScreen { view.isFading() })
        }
    }

    @Test
    fun framesStopOnceEverythingHasFadedIn() = withAnimations {
        lateinit var view: MarkdownView
        TestScreen { context ->
            view = fadingView("Swing")
            context.scrollViewOf(view)
        }.use { screen ->
            fun framesOfIdleScreen(): Int {
                val before = screen.onScreen { screen.drawnFrames }
                repeat(10) { screen.idleFrame() }
                return screen.onScreen { screen.drawnFrames } - before
            }
            fun rate(): Float? =
                if (Build.VERSION.SDK_INT < Build.VERSION_CODES.VANILLA_ICE_CREAM) {
                    null
                } else {
                    screen.onScreen(view::getRequestedFrameRate)
                }
            screen.rest()
            assertEquals(0, framesOfIdleScreen())
            screen.add(" low", view)
            assertTrue(framesOfIdleScreen() > 5)
            assertTrue(rate() == null || rate() == 60f)
            time += 1_000
            screen.rest()
            assertEquals(0, framesOfIdleScreen())
            assertTrue(rate()?.isNaN() != false)
        }
    }

    @Test
    fun nothingFadesInWithoutAnimations() = withAnimations(isOn = false) {
        onMainThread {
            val view = fadingView("Swing")
            view.add(" low")
            assertTrue(view.hardwarePicture().sameAs(picture("Swing low")))
        }
    }

    /** Returns a view that drew a text, and in which new content fades in from now on. */
    private fun fadingView(text: String): MarkdownView =
        brightView(densityDpi = 160).apply {
            contentFades.time = { time }
            contentTransition = MarkdownContentTransition.FADE_IN
            document = MarkdownDocument(text).withWorkers(workers)
            if (text.isNotEmpty()) layoutAt().hardwarePicture()
        }

    /** Whether something in a view that drew its text does not show whole yet. */
    private fun MarkdownView.isFading(): Boolean =
        contentFades.frame(document!!.core, renderer!!.recorded) != null

    private fun MarkdownView.add(text: String) {
        document!!.append(text)
        layoutAt()
    }

    /** Adds text in a frame that shows it, because a worker can need more time than one frame. */
    private fun TestScreen<*>.add(text: String, view: MarkdownView) = frame {
        view.document!!.append(text)
        while (workers.runJob()) Unit
    }

    private fun picture(text: String): Bitmap =
        brightView(densityDpi = 160).run {
            document = MarkdownDocument(text)
            layoutAt().hardwarePicture()
        }

    private fun MarkdownView.opacities(parts: List<Rect>, whole: Bitmap): List<Float> {
        val picture = hardwarePicture()
        return parts.map { picture.opacity(it, whole) }
    }

    /** Returns how much of a part shows on white, from 0 to 1, beside a picture that shows it whole. */
    private fun Bitmap.opacity(part: Rect, whole: Bitmap): Float =
        ink(part).toFloat() / whole.ink(part)

    private fun Bitmap.ink(part: Rect): Int {
        val pixels = IntArray(part.width() * part.height())
        getPixels(pixels, 0, part.width(), part.left, part.top, part.width(), part.height())
        return pixels.sumOf { 255 - Color.red(it) }
    }

    /** Returns the words on the only line of a picture. */
    private fun Bitmap.words(): List<Rect> {
        val columns = (0 until width).filter { ink(Rect(it, 0, it + 1, height)) > 0 }
        val ends = columns.zipWithNext().filter { (left, right) -> right - left > LETTER_GAP }
        val starts = listOf(columns.first()) + ends.map { it.second }
        return starts.zip(ends.map { it.first } + columns.last()) { left, right ->
            Rect(left, 0, right + 1, height)
        }
    }

    private fun Rect.split(columns: Int, rows: Int): List<Rect> {
        val (width, height) = width() / columns to height() / rows
        return List(columns * rows) {
            val (x, y) = left + it % columns * width to top + it / columns * height
            Rect(x, y, x + width, y + height)
        }
    }

    private companion object {
        /** The largest space in pixels between two letters of a word. */
        const val LETTER_GAP = 3
    }
}
