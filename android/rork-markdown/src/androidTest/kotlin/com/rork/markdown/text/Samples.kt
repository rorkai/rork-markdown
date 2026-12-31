package com.rork.markdown.text

import android.graphics.Paint
import android.graphics.Typeface
import android.icu.text.BreakIterator
import android.os.Build
import android.os.LocaleList
import android.text.TextPaint
import java.util.Locale

/** A text in the language that it is written in. */
internal class Sample(val language: String, val text: String) {
    /** The grapheme clusters of the text, without the spaces. */
    val clusters: List<String>
        get() {
            val iterator = BreakIterator.getCharacterInstance()
            iterator.setText(text)
            return generateSequence(iterator.first() to iterator.next()) { (_, end) -> end to iterator.next() }
                .takeWhile { (_, end) -> end != BreakIterator.DONE }
                .map { (start, end) -> text.substring(start, end) }
                .filter { it.isNotBlank() }
                .toList()
        }

    override fun toString(): String = "$language \"$text\""

    companion object {
        val all =
            listOf(
                Sample("en", "Hello, office affine WAVE To"),
                Sample("uk", "Привіт, світе"),
                Sample("he", "שלום עולם"),
                Sample("ar", "مرحبا بالعالم"),
                Sample("hi", "नमस्ते दुनिया"),
                Sample("th", "สวัสดีชาวโลก"),
                Sample("zh-Hans", "你好世界"),
                Sample("ja", "こんにちは骨"),
                Sample("ko", "안녕하세요"),
                Sample("en", "👩‍👩‍👧 👍🏽 🇺🇦 1️⃣ ☺︎"),
                Sample("en", "x² + ∑ → ≤ ∈ ℝ"),
                Sample("vi", "Tiếng Việt ệ"),
                Sample("tr", "fikir ışık"),
                Sample("ro", "Ţară şi oraş"),
                Sample("mr", "शाळा श्री"),
                Sample("ur", "گفتگو کہ"),
                Sample("ko", "네! 서울-부산, 정말? 1: 가; 나."),
                Sample("ar", "نعم، لا. حقا! كيف:"),
                Sample("hi", "हाँ, नहीं! क्या? अब; तब: एक-दो."),
                Sample("en", "设置→通用 한국어↔中文 🚶♂ 女♀ ✅\u00A0ok"),
            ) + listOf(Sample("en", "😀✈")).filterNot { colorsSymbolsAfterEmoji }
    }
}

/**
 * Whether Android draws a symbol such as ✈ in color when it comes directly after an emoji.
 *
 * Only Android 12 does, for each symbol that the emoji font has. Everywhere else it draws the
 * symbol as text there too. The library draws it as text on every version, because the look of a
 * symbol should not depend on what stands before it.
 */
internal val colorsSymbolsAfterEmoji =
    Build.VERSION.SDK_INT in Build.VERSION_CODES.S..Build.VERSION_CODES.S_V2

/** A typeface with a style, as a paint takes it and as [AndroidFont.pick] does. */
internal class Face(
    private val name: String,
    val typeface: Typeface,
    val weight: Int,
    val isItalic: Boolean,
) {
    constructor(family: String, weight: Int, isItalic: Boolean) :
        this(family, Typeface.create(family, Typeface.NORMAL), weight, isItalic)

    /** What the core knows the typeface by. */
    val known = Typefaces.of(typeface)
    val number: Int
        get() = known.number

    /**
     * Returns the font that Android picks for a cluster.
     *
     * On Android 10 and 11, only the core knows whether a font of the app has the characters.
     */
    fun pick(languages: LocaleList, cluster: String): AndroidFont {
        fun pick(isFallback: Boolean) =
            AndroidFont.pick(number, weight, isItalic, isFallback, languages, cluster)
        val font = pick(isFallback = false)
        if (font.file != null || Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) return font
        val characters = CharacterMap(font.opened.buffer, font.collectionIndex)
        val hasAll = cluster.codePoints().allMatch(characters::has)
        return if (hasAll) font else pick(isFallback = true)
    }

    /** Returns a paint with this face at 100 pixels, which places glyphs between whole pixels. */
    fun paint(language: String): TextPaint =
        TextPaint(Paint.ANTI_ALIAS_FLAG).apply {
            textSize = 100f
            isSubpixelText = true
            isLinearText = true
            textLocale = Locale.forLanguageTag(language)
            typeface = Typeface.create(this@Face.typeface, weight, isItalic)
        }

    override fun toString(): String = "$name $weight${if (isItalic) " italic" else ""}"

    companion object {
        val all: List<Face> by lazy {
            val system =
                listOf(
                    Face("sans-serif", 400, isItalic = false),
                    Face("sans-serif", 700, isItalic = false),
                    Face("sans-serif", 400, isItalic = true),
                    Face("sans-serif", 700, isItalic = true),
                    Face("serif", 400, isItalic = false),
                    Face("monospace", 400, isItalic = false),
                    Face("monospace", 700, isItalic = true),
                )
            system + ofTheApp()
        }

        /** The typefaces that are not of the system, for the [FontState] of a test. */
        val typefaces: Set<TextTypeface>
            get() = all.map { it.known }.filter { it.isOfApp }.toSet()

        private fun ofTheApp(): List<Face> =
            AppTypefaces.all.flatMap { (name, typeface) ->
                listOf(400 to false, 700 to false, 400 to true, 700 to true).map { (weight, isItalic) ->
                    Face(name, typeface, weight, isItalic)
                }
            }
    }
}
