package com.rork.markdown.text

import android.annotation.TargetApi
import android.graphics.Paint
import android.graphics.Typeface
import android.graphics.fonts.Font
import android.graphics.fonts.FontStyle
import android.graphics.fonts.FontVariationAxis
import android.graphics.text.PositionedGlyphs
import android.graphics.text.TextRunShaper
import android.os.Build
import android.os.LocaleList
import com.rork.markdown.core.CoreLibrary
import java.io.File
import java.nio.ByteBuffer

/**
 * A font as Android draws a text with it, which is a font file and what Android adds to its glyphs.
 *
 * @property file The font file of the system, or `null` for a font of the app, whose bytes
 *   [FontsInMemory] has.
 * @property source The number of the font in [FontsInMemory], or 0 for a font with a [file].
 * @property collectionIndex The index of the font in a file that holds several, or 0.
 * @property axes The font's place on its axes, such as the weight, or none for a font that has no
 *   axes.
 * @property isMadeBolder Whether Android draws the outlines bolder, because the family has no face
 *   that is bold enough. `Paint.isFakeBoldText` does the same.
 * @property isSlanted Whether Android slants the glyphs, because the family has no italic face.
 *   `Paint.textSkewX` does the same with [SLANT].
 */
internal class AndroidFont private constructor(
    val file: File?,
    val source: Int,
    val collectionIndex: Int,
    val axes: List<FontVariationAxis>,
    val isMadeBolder: Boolean,
    val isSlanted: Boolean,
) {
    /**
     * The font to draw glyphs with in every size.
     *
     * Android takes memory for each font that is opened, also when the file is the same. The first
     * call throws a [java.io.IOException] when Android cannot read the file.
     */
    val opened: Font by lazy {
        val builder = if (file == null) Font.Builder(FontsInMemory[source]) else Font.Builder(file)
        builder
            .setTtcIndex(collectionIndex)
            .setFontVariationSettings(axes.toTypedArray())
            .build()
    }

    /** The typeface to draw glyphs with as [GlyphFonts] does, or `null` for a font of the app. */
    val glyphs: Typeface? by lazy {
        file?.let { GlyphFonts.typeface(it.path, collectionIndex, axes) }
    }

    /**
     * Writes the font for the core, which gives it back to [read].
     *
     * Every number has 32 bits and starts with its highest byte. They come in this order.
     *
     * 1. The font's index in its file.
     * 2. 1 for a font that is made bolder, or 0.
     * 3. 1 for a font that is slanted, or 0.
     * 4. The number of the font in [FontsInMemory], or 0 for a font with a file.
     * 5. The number of axes.
     * 6. For each axis its tag, and its value as a floating-point number.
     *
     * The remaining bytes are the path of the file as UTF-8. There are none for a font without one.
     */
    fun toBytes(): ByteArray {
        val path = file?.path.orEmpty().encodeToByteArray()
        val buffer = ByteBuffer.allocate(20 + 8 * axes.size + path.size)
        buffer.putInt(collectionIndex)
        buffer.putInt(if (isMadeBolder) 1 else 0)
        buffer.putInt(if (isSlanted) 1 else 0)
        buffer.putInt(source)
        buffer.putInt(axes.size)
        for (axis in axes) {
            axis.tag.forEach { buffer.put(it.code.toByte()) }
            buffer.putFloat(axis.styleValue)
        }
        return buffer.put(path).array()
    }

    companion object {
        /** How far Android slants the glyphs of a font without an italic face. */
        const val SLANT = -0.25f

        /**
         * The folders with fonts that only the system writes.
         *
         * The core maps a file from there into memory. Any other file can change or shrink
         * meanwhile, which would end the app, so the core reads those bytes where Android has them.
         */
        private val SYSTEM_FOLDERS =
            listOf("/system/", "/system_ext/", "/product/", "/vendor/", "/data/fonts/")

        /**
         * Returns the font that Android picks for the start of a text, as `TextView` does.
         *
         * That is the first font with glyphs for the start among those of the family, those for the
         * languages and all others. The rest of the text can need other fonts. When no font has
         * glyphs for the start, it is a font that draws the sign for a missing glyph. The function
         * may run on any thread.
         *
         * Scripts such as Arabic and Thai have two fonts, and Android takes the compact one, which
         * presses its marks into the height of a Latin line, up to Android 14. In an app that
         * targets Android 15 or later, Android 15 and later take the other one.
         *
         * @param typeface The number of the typeface in [Typefaces]. Android 10 and 11 cannot tell
         *   the fonts of a typeface, and take those of the system there.
         * @param weight The weight from 1 to 1000, where 400 is regular and 700 is bold.
         * @param languages At least one language, in the order of preference. They decide between
         *   the Chinese, Japanese and Korean forms of a character.
         * @param text The text, which is not empty, such as one grapheme cluster.
         */
        fun pick(
            typeface: Int,
            weight: Int,
            isItalic: Boolean,
            languages: LocaleList,
            text: String,
        ): AndroidFont {
            val shaped =
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                    shape(Typefaces[typeface], weight, isItalic, languages, text)
                } else {
                    null
                }
            return shaped ?: match(Typefaces.nameOf(typeface), weight, isItalic, languages, text)
        }

        /** Reads a font that [toBytes] wrote, up to the end of the buffer. */
        fun read(buffer: ByteBuffer): AndroidFont {
            val collectionIndex = buffer.getInt()
            val isMadeBolder = buffer.getInt() != 0
            val isSlanted = buffer.getInt() != 0
            val source = buffer.getInt()
            val axes = readAxes(buffer)
            val file = if (buffer.hasRemaining()) File(readPath(buffer)) else null
            return AndroidFont(file, source, collectionIndex, axes, isMadeBolder, isSlanted)
        }

        /** Returns whether only the system writes a font file. */
        fun isOfSystem(file: File): Boolean = SYSTEM_FOLDERS.any(file.path::startsWith)

        /** Returns the font of the first glyph, or `null` when there is none. */
        @TargetApi(Build.VERSION_CODES.S)
        private fun shape(
            typeface: Typeface,
            weight: Int,
            isItalic: Boolean,
            languages: LocaleList,
            text: String,
        ): AndroidFont? {
            val paint = Paint()
            paint.typeface = Typeface.create(typeface, weight, isItalic)
            paint.textLocales = languages
            val glyphs =
                TextRunShaper.shapeTextRun(text, 0, text.length, 0, text.length, 0f, 0f, false, paint)
            if (glyphs.glyphCount() == 0) {
                return null
            }
            val font = glyphs.getFont(0)
            val file = font.file?.takeIf(::isOfSystem)
            val source = if (file == null) FontsInMemory.keep(font) else 0
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.VANILLA_ICE_CREAM) {
                return AndroidFont(
                    file,
                    source,
                    font.ttcIndex,
                    drawnAxes(font, glyphs),
                    isMadeBolder = glyphs.getFakeBold(0),
                    isSlanted = glyphs.getFakeItalic(0),
                )
            }
            return AndroidFont(
                file,
                source,
                font.ttcIndex,
                font.axes.orEmpty().toList(),
                isMadeBolder = isMadeBolder(weight, font.style.weight),
                isSlanted = isItalic && font.style.slant == FontStyle.FONT_SLANT_UPRIGHT,
            )
        }

        /** Returns the axes of a font with the values that Android sets as it draws the first glyph. */
        @TargetApi(Build.VERSION_CODES.VANILLA_ICE_CREAM)
        private fun drawnAxes(font: Font, glyphs: PositionedGlyphs): List<FontVariationAxis> {
            val overrides =
                listOf("wght" to glyphs.getWeightOverride(0), "ital" to glyphs.getItalicOverride(0))
                    .filter { (_, value) -> value != PositionedGlyphs.NO_OVERRIDE }
                    .map { (tag, value) -> FontVariationAxis(tag, value) }
            val others = font.axes.orEmpty().filter { axis -> overrides.none { it.tag == axis.tag } }
            return others + overrides
        }

        private fun match(
            family: String,
            weight: Int,
            isItalic: Boolean,
            languages: LocaleList,
            text: String,
        ): AndroidFont {
            val description =
                CoreLibrary.systemFont(
                    family.encodeToByteArray(),
                    weight,
                    isItalic,
                    languages.toLanguageTags().encodeToByteArray(),
                    text.encodeToByteArray(),
                )
            val buffer = ByteBuffer.wrap(description)
            val collectionIndex = buffer.getInt()
            val fontWeight = buffer.getInt()
            val isFontItalic = buffer.getInt() != 0
            val axes = readAxes(buffer)
            return AndroidFont(
                File(readPath(buffer)),
                source = 0,
                collectionIndex,
                axes,
                isMadeBolder = isMadeBolder(weight, fontWeight),
                isSlanted = isItalic && !isFontItalic,
            )
        }

        /**
         * Returns whether Android makes the glyphs of a font bolder for a text of a weight.
         *
         * It does so only for a semibold text or a bolder one, and only when the font is at least
         * 200 lighter.
         */
        private fun isMadeBolder(textWeight: Int, fontWeight: Int): Boolean =
            textWeight >= 600 && textWeight - fontWeight >= 200

        /** Reads the number of axes, and then the tag and the value of each. */
        private fun readAxes(buffer: ByteBuffer): List<FontVariationAxis> =
            List(buffer.getInt()) { FontVariationAxis(tag(buffer.getInt()), buffer.getFloat()) }

        private fun readPath(buffer: ByteBuffer): String =
            ByteArray(buffer.remaining()).also { buffer.get(it) }.decodeToString()

        /** Returns the four characters of an axis, such as `wght`, from the number that holds them. */
        private fun tag(number: Int): String =
            String(CharArray(4) { (number ushr (24 - 8 * it) and 0xFF).toChar() })
    }
}
