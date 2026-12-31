package com.rork.markdown.drawing

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.os.Build
import android.os.LocaleList
import android.text.TextDirectionHeuristics
import com.rork.markdown.MarkdownDocument
import com.rork.markdown.MarkdownStyle
import com.rork.markdown.brightView
import com.rork.markdown.drawing.Drawing.Layer
import com.rork.markdown.ink
import com.rork.markdown.layoutAt
import com.rork.markdown.onMainThread
import com.rork.markdown.picture
import com.rork.markdown.text.SharedFonts
import com.rork.markdown.text.Sample
import kotlin.test.Test
import kotlin.test.assertTrue
import org.junit.Assume.assumeTrue

/** Compares the glyphs of the core with what Android draws. */
internal class GlyphDrawingTest {
    /** Android 10 and 11 draw each glyph as a character, and later versions can do that too. */
    @Test
    fun aCharacterDrawsTheSamePixelsAsItsGlyph() = onMainThread {
        assumeTrue(Build.VERSION.SDK_INT >= Build.VERSION_CODES.S)
        val texts = Sample.all.map { "$it **$it** *$it* `$it`" to it.language }
        val formula = "\$\\sqrt{x_1^2} + \\text{если } \\sum_{i=1}^n \\frac{a}{b}\$" to "ru"
        for ((text, language) in texts + formula) {
            val languages = LocaleList.forLanguageTags(language)
            val view = brightView(languages)
            view.document = MarkdownDocument(text).apply { finish() }
            val core = view.layoutAt().document!!.core
            val fragment = core.places(0, view.height).fragments.single()
            val (glyphs, characters) = listOf(false, true).map { drawsText ->
                val fonts = SharedFonts.of(emptySet()).state(view.resources.configuration.locales)
                val colors = DocumentColors(view.context, MarkdownStyle.DEFAULT, contrast = 0f)
                val picture = Bitmap.createBitmap(view.width, fragment.height, Bitmap.Config.ARGB_8888)
                val player = DrawingPlayer(fonts, colors, drawsText)
                assertTrue(player.draw(core.drawing(fragment)[Layer.CONTENT], Canvas(picture)))
                picture
            }
            assertTrue(glyphs.sameAs(characters), text)
        }
    }

    /**
     * Each character is a text of its own, because Android draws the letters of a word either on whole
     * pixels or without the hints of their font. A letter in Hindi or Marathi has several glyphs with
     * hints, so Android has no picture of it to compare with.
     */
    @Test
    fun aCharacterLooksAsAndroidDrawsIt() = onMainThread {
        for (sample in Sample.all.filter { it.language !in setOf("hi", "mr") }) {
            val languages = LocaleList.forLanguageTags(sample.language)
            val view = brightView(languages)
            val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.SUBPIXEL_TEXT_FLAG)
            paint.color = Color.BLUE
            paint.textSize = 16 * view.resources.displayMetrics.density
            paint.textLocales = languages
            for (cluster in sample.clusters.distinct().filter { it.first().code > 0x7F }) {
                view.document = MarkdownDocument(cluster).apply { finish() }
                val picture = view.layoutAt(WIDTH).picture().rows()
                val expected = listOf(false, true).map { paint.picture(cluster, it) }
                assertTrue(expected.any(picture::sameAs), "$cluster in $sample")
            }
        }
    }

    /** Draws a text from the edge where it starts, with the hints of its font or with exact places. */
    private fun Paint.picture(text: String, isExact: Boolean): Bitmap {
        val isRtl = TextDirectionHeuristics.FIRSTSTRONG_LTR.isRtl(text, 0, text.length)
        val end = text.length
        isLinearText = true
        val left = if (isRtl) WIDTH - getRunAdvance(text, 0, end, 0, end, isRtl, end) else 0f
        isLinearText = isExact
        val picture = Bitmap.createBitmap(WIDTH, 4 * textSize.toInt(), Bitmap.Config.ARGB_8888)
        picture.eraseColor(Color.WHITE)
        Canvas(picture).drawTextRun(text, 0, end, 0, end, left, 2 * textSize, isRtl, this)
        return picture.rows()
    }

    /** Returns the rows of a picture that have ink. */
    private fun Bitmap.rows(): Bitmap =
        ink().let { Bitmap.createBitmap(this, 0, it.top, width, it.height()) }

    private companion object {
        /** The width of the pictures in pixels, which has room for every character. */
        const val WIDTH = 160
    }
}
