package com.rork.markdown.drawing

import android.annotation.TargetApi
import android.graphics.BlendMode
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ColorMatrix
import android.graphics.ColorMatrixColorFilter
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.os.Build
import java.nio.ByteBuffer
import kotlin.math.max

/**
 * Draws what a `TextView` of Android 16 adds to its text when the reader asks for outlines.
 *
 * Each line gets a box behind it that lets some of the background through, and each letter an
 * outline. Both are white for dark letters and black for light ones. Android draws them only for
 * text and not for the glyphs of this library.
 */
@TargetApi(Build.VERSION_CODES.S)
internal class TextOutlines(private val player: DrawingPlayer, private val colors: DocumentColors) {
    /** A box behind some glyphs, which are all dark or all light. */
    private class Box(val frame: RectF, val isLight: Boolean, val size: Float, var isFormula: Boolean) {
        /**
         * Covers the next glyphs too if they lie beside these on the same line.
         *
         * The parts of a formula can also lie a little above and below each other.
         */
        fun takes(glyphs: DrawingPlayer.Glyphs, next: RectF, isLight: Boolean): Boolean {
            if (isLight != this.isLight) return false
            val isBeside = next.left <= frame.right + size && next.right >= frame.left - size
            val reach = if (isFormula) FORMULA_REACH * size else 0f
            val isOnLine =
                if (glyphs.isFormula) {
                    next.top < frame.bottom + reach && next.bottom > frame.top - reach
                } else {
                    glyphs.places[1] in frame.top..frame.bottom
                }
            if (!isBeside || !isOnLine) return false
            frame.union(next)
            isFormula = isFormula && glyphs.isFormula
            return true
        }
    }

    private val boxPaint = Paint(Paint.ANTI_ALIAS_FLAG)

    /** Draws the boxes behind the glyphs of some content. */
    fun drawBoxes(content: ByteBuffer, canvas: Canvas) {
        val boxes = ArrayList<Box>()
        player.forEachGlyphs(content) { glyphs ->
            val frame = frameOf(glyphs) ?: return@forEachGlyphs
            val isLight = colors.isLight(glyphs.color)
            if (boxes.lastOrNull()?.takes(glyphs, frame, isLight) != true) {
                boxes.add(Box(frame, isLight, glyphs.font.size, glyphs.isFormula))
            }
        }
        for ((isLight, group) in boxes.groupBy { it.isLight }) {
            val path = Path()
            for (box in group) {
                val radius = box.size * CORNER
                path.addRoundRect(box.frame, radius, radius, Path.Direction.CW)
            }
            boxPaint.color = if (isLight) DARK_BOX else LIGHT_BOX
            canvas.drawPath(path, boxPaint)
        }
    }

    /**
     * Returns the part of the line that some glyphs take without spaces at their ends, or `null` when
     * they are all spaces.
     *
     * For a formula it is what the ink covers, because the font of formulas has room above and below
     * its letters for a whole formula.
     */
    private fun frameOf(glyphs: DrawingPlayer.Glyphs): RectF? {
        val font = glyphs.font
        val paint = Paint().apply { textSize = font.size }
        val ink = RectF()
        val covered = RectF()
        var left = 0f
        var right = 0f
        for ((index, id) in glyphs.ids.withIndex()) {
            val x = glyphs.places[2 * index]
            val advance = font.opened.getGlyphBounds(id, paint, ink)
            if (ink.isEmpty) continue
            if (covered.isEmpty) left = x
            right = max(right, x + advance)
            ink.offset(x, glyphs.places[2 * index + 1])
            covered.union(ink)
        }
        if (covered.isEmpty || glyphs.isFormula) return covered.takeUnless { it.isEmpty }
        val metrics = Paint.FontMetrics().also { font.opened.getMetrics(paint, it) }
        val baseline = glyphs.places[1]
        return RectF(left, baseline + metrics.ascent, right, baseline + metrics.descent)
    }

    /** Draws the outlines around the glyphs of some content. */
    fun drawOutlines(content: ByteBuffer, canvas: Canvas) {
        player.forEachGlyphs(content) { glyphs ->
            val outline = if (colors.isLight(glyphs.color)) Color.BLACK else Color.WHITE
            player.drawOutline(glyphs, outline, glyphs.font.size * OUTLINE, canvas)
        }
    }

    companion object {
        /** The width of an outline for a text size of 1, half of which lies below the letter. */
        private const val OUTLINE = 0.2f

        /** The radius of the corners of a box for a text size of 1. */
        private const val CORNER = 0.3f

        /** The most space between two parts of a formula in one box, for a text size of 1. */
        private const val FORMULA_REACH = 0.4f

        /** The color of a box, which covers 70% of what is behind it. */
        private const val LIGHT_BOX = 0xB3FFFFFF.toInt()
        private const val DARK_BOX = 0xB3000000.toInt()

        /**
         * Draws a highlight over outlined text in yellow, which leaves dark letters black and turns
         * light ones blue.
         */
        fun drawHighlight(isTextLight: Boolean, canvas: Canvas, drawHighlight: (Canvas) -> Unit) {
            val paint = Paint()
            paint.blendMode = if (isTextLight) BlendMode.DIFFERENCE else BlendMode.MULTIPLY
            paint.colorFilter = ColorMatrixColorFilter(TO_YELLOW)
            val layer = canvas.saveLayer(null, paint)
            drawHighlight(canvas)
            canvas.restoreToCount(layer)
        }

        /** Turns every color into yellow, which is opaque unless the color is nearly transparent. */
        private val TO_YELLOW =
            ColorMatrix(
                floatArrayOf(
                    0f, 0f, 0f, 0f, 255f,
                    0f, 0f, 0f, 0f, 255f,
                    0f, 0f, 0f, 0f, 0f,
                    0f, 0f, 0f, 20f, 0f,
                ),
            )
    }
}
