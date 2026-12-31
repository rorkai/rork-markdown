package com.rork.markdown.core

import android.os.LocaleList
import com.rork.markdown.images.ImageSizes
import com.rork.markdown.text.AndroidFont
import com.rork.markdown.text.FontsInMemory
import com.rork.markdown.text.MathFont
import com.rork.markdown.text.TextBreaks
import com.rork.markdown.views.DrawnCode
import java.nio.ByteBuffer
import java.util.Locale

/**
 * The functions that the Rust core calls while it lays out text.
 *
 * The core finds them by their names while the library loads, so `consumer-rules.pro` keeps them in
 * an app that shrinks its code. They run on the thread that lays out. An exception ends the layout
 * and goes on in the call that started it.
 */
internal object CoreCallbacks {
    /**
     * Returns the font that Android picks for the start of a text, as [AndroidFont.toBytes] writes
     * it.
     *
     * @param typeface The number of the typeface in [Typefaces][com.rork.markdown.text.Typefaces].
     * @param languages BCP 47 tags in the order of preference, with commas between them.
     */
    @JvmStatic
    fun pickFont(
        typeface: Int,
        weight: Int,
        isItalic: Boolean,
        languages: ByteArray,
        text: ByteArray,
    ): ByteArray {
        val locales = languages.decodeToString().split(',').map(Locale::forLanguageTag).distinct()
        return AndroidFont.pick(
            typeface,
            weight,
            isItalic,
            LocaleList(*locales.toTypedArray()),
            text.decodeToString(),
        ).toBytes()
    }

    /** Returns the bytes of a font without a file of the system, as [FontsInMemory] keeps them. */
    @JvmStatic
    fun fontInMemory(number: Int): ByteBuffer = FontsInMemory[number]

    /** Returns the file of the math font, or `null` when the app does not have it. */
    @JvmStatic
    fun mathFont(): ByteBuffer? = MathFont.bytes

    /** Returns the offsets in UTF-16 code units where a line can start in a text. */
    @JvmStatic
    fun lineBreaks(text: ByteArray): IntArray = TextBreaks.LINES.find(text.decodeToString())

    /** Returns the offsets in UTF-16 code units where a word or the text between two words ends. */
    @JvmStatic
    fun wordBreaks(text: ByteArray): IntArray = TextBreaks.WORDS.find(text.decodeToString())

    /** Returns the width and the height of an image in pixels, as [ImageSizes.find] does. */
    @JvmStatic
    fun imageSize(image: ByteArray, maxWidth: Int, lineHeight: Int): IntArray =
        ImageSizes.find(image, maxWidth, lineHeight)

    /** Returns whether the app draws code in a language, as [DrawnCode.find] does. */
    @JvmStatic
    fun codeView(language: ByteArray): IntArray = DrawnCode.find(language)
}
