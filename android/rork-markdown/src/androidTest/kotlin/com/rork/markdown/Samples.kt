package com.rork.markdown

import android.icu.text.BreakIterator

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
            )
    }
}

/** A font family with a style, as a paint takes it and as [SystemFont.pick] does. */
internal class Face(val family: String, val weight: Int, val isItalic: Boolean) {
    override fun toString(): String = "$family $weight${if (isItalic) " italic" else ""}"

    companion object {
        val all =
            listOf(
                Face("sans-serif", 400, isItalic = false),
                Face("sans-serif", 700, isItalic = false),
                Face("sans-serif", 400, isItalic = true),
                Face("sans-serif", 700, isItalic = true),
                Face("serif", 400, isItalic = false),
                Face("monospace", 400, isItalic = false),
                Face("monospace", 700, isItalic = true),
            )
    }
}
