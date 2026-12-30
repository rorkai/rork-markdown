package com.rork.markdown

import android.animation.ValueAnimator
import android.annotation.TargetApi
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
    fun whatArrivesWhileTheViewIsAwayShowsAtOnce() = withAnimations {
        lateinit var view: MarkdownView
        TestScreen { context ->
            view = fadingView("Swing")
            val below = View(context).apply { minimumHeight = 2 * TestScreen.SCREEN_HEIGHT }
            context.scrollViewOf(view, below).apply { translationY = 300f }
        }.use { screen ->
            screen.frame { view.document!!.append(" low") }
            assertTrue(screen.onScreen { view.isFading() })
            screen.frame { view.visibility = View.INVISIBLE }
            screen.frame { view.document!!.append(" sweet") }
            screen.frame { view.visibility = View.VISIBLE }
            assertFalse(screen.onScreen { view.isFading() })

            screen.frame { view.document!!.append(" chariot") }
            assertTrue(screen.onScreen { view.isFading() })
            screen.frame { screen.scrollView.scrollTo(0, 2 * view.height) }
            screen.frame { view.document!!.append(" coming") }
            screen.frame { screen.scrollView.scrollTo(0, 0) }
            assertFalse(screen.onScreen { view.isFading() })

            screen.frame { screen.scrollView.scrollTo(0, 2 * view.height) }
            screen.frame { screen.scrollView.scrollTo(0, 0) }
            screen.frame { view.document!!.append(" home") }
            assertTrue(screen.onScreen { view.isFading() })

            fun setWidth(width: Int) =
                screen.frame { view.layoutParams = view.layoutParams.apply { this.width = width } }
            setWidth(0)
            screen.frame { view.document!!.append(" to") }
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
            screen.frame { view.document!!.append("Swing") }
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
            screen.frame { view.document!!.append(" low") }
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
            document = MarkdownDocument(text)
            if (text.isNotEmpty()) layoutAt().hardwarePicture()
        }

    /** Whether something in a view that drew its text does not show whole yet. */
    private fun MarkdownView.isFading(): Boolean =
        contentFades.frame(document!!.core, renderer!!.recorded) != null

    private fun MarkdownView.add(text: String) {
        document!!.append(text)
        layoutAt()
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

    /** Runs a test with or without the animations of Android, which Gradle turns off. */
    @TargetApi(Build.VERSION_CODES.TIRAMISU)
    private fun withAnimations(isOn: Boolean = true, test: () -> Unit) {
        val setScale = ValueAnimator::class.java.getMethod("setDurationScale", Float::class.java)
        val scale = ValueAnimator.getDurationScale()
        onMainThread { setScale.invoke(null, if (isOn) 1f else 0f) }
        try {
            test()
        } finally {
            onMainThread { setScale.invoke(null, scale) }
        }
    }

    private companion object {
        /** The largest space in pixels between two letters of a word. */
        const val LETTER_GAP = 3
    }
}
