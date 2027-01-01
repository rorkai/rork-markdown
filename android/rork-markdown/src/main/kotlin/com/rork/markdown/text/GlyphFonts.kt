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
 * the id 0. Those of the system stay until the process ends. The file of such a font lies in memory
 * once more for that, but only the few pages that differ take any. A font of the app needs a whole
 * copy, which its [TextTypeface] keeps.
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
        return typeface(file, index, axes)
    }

    /**
     * Returns a copy of the file of a font from the app whose glyphs have characters, or `null` when
     * its tables leave no room for them.
     */
    fun fileOf(font: Font): ByteBuffer? {
        val bytes = font.buffer.duplicate().apply { clear() }
        val file = ByteBuffer.allocateDirect(bytes.capacity()).put(bytes)
        return file.takeIf { CoreLibrary.nameGlyphs(it, font.ttcIndex) }
    }

    /** Returns the typeface for a font in a file whose glyphs have characters. */
    fun typeface(file: ByteBuffer, index: Int, axes: List<FontVariationAxis>): Typeface? {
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
