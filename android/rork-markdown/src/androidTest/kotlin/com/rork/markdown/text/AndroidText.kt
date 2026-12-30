package com.rork.markdown.text

import android.annotation.TargetApi
import android.graphics.fonts.Font
import android.graphics.text.TextRunShaper
import android.os.Build
import android.text.TextDirectionHeuristics
import android.text.TextPaint
import android.text.TextShaper

/**
 * The glyphs that Android draws for a text.
 *
 * It stands apart from the tests, because Android 10 lacks the classes that it uses.
 */
@TargetApi(Build.VERSION_CODES.S)
internal object AndroidText {
    class Glyph(val font: Font, val id: Int, val x: Float, val y: Float)

    fun glyphs(text: String, paint: TextPaint): List<Glyph> {
        val isRightToLeft = TextDirectionHeuristics.FIRSTSTRONG_LTR.isRtl(text, 0, text.length)
        val glyphs = TextRunShaper.shapeTextRun(text, 0, text.length, 0, text.length, 0f, 0f, isRightToLeft, paint)
        return List(glyphs.glyphCount()) {
            Glyph(glyphs.getFont(it), glyphs.getGlyphId(it), glyphs.getGlyphX(it), glyphs.getGlyphY(it))
        }
    }

    /** Returns the name of a font of the system, or the number of the bytes of one of the app. */
    fun name(font: Font): String {
        val file = font.file?.takeIf(AndroidFont::isOfSystem)
        return "${file?.name ?: font.sourceIdentifier} ${font.ttcIndex}"
    }

    /** Returns the font and the id of each glyph of a text with several directions or styles, in no order. */
    fun glyphsOfAllRuns(text: CharSequence, paint: TextPaint): List<Pair<Font, Int>> = buildList {
        val direction = TextDirectionHeuristics.FIRSTSTRONG_LTR
        TextShaper.shapeText(text, 0, text.length, direction, paint) { _, _, glyphs, _ ->
            for (index in 0 until glyphs.glyphCount()) {
                add(glyphs.getFont(index) to glyphs.getGlyphId(index))
            }
        }
    }
}
