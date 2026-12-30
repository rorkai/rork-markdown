package com.rork.markdown.text

import android.graphics.Typeface
import android.graphics.fonts.Font
import android.graphics.fonts.FontFamily
import android.graphics.fonts.FontVariationAxis
import com.rork.markdown.core.CoreLibrary
import java.io.IOException
import java.nio.ByteBuffer
import java.util.concurrent.ConcurrentHashMap

/**
 * The fonts that draw single glyphs on Android 10 and 11, whose canvas takes only text.
 *
 * Each glyph has a character of its own in them, which starts at [FIRST_CHARACTER] for the glyph with
 * the id 0. They stay until the process ends. The file of a font lies in memory once more for that,
 * but only the few pages that differ take any.
 */
internal object GlyphFonts {
    /** The first of the characters that Unicode leaves to private use past U+FFFF. */
    const val FIRST_CHARACTER = 0xF0000

    /** The path that stands for the math font of the library. */
    const val MATH_FONT = ""

    private val files = ConcurrentHashMap<Pair<String, Int>, ByteBuffer>()

    /**
     * Returns the typeface for a font, or `null` when Android cannot read its file.
     *
     * @param path The path of a font file of the system, or [MATH_FONT].
     * @param index The index of the font in a file that holds several, or 0.
     */
    fun typeface(path: String, index: Int, axes: List<FontVariationAxis>): Typeface? {
        val file =
            files[path to index]
                ?: CoreLibrary.glyphFont(path.encodeToByteArray(), index)
                    ?.also { files[path to index] = it }
                ?: return null
        val font =
            try {
                Font.Builder(file)
                    .setTtcIndex(index)
                    .setFontVariationSettings(axes.toTypedArray())
                    .build()
            } catch (_: IOException) {
                return null
            }
        return Typeface.CustomFallbackBuilder(FontFamily.Builder(font).build()).build()
    }
}
