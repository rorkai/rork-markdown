package com.example.markdown.benchmark

import android.content.res.AssetManager
import kotlin.random.Random

/** A script whose paragraphs the benchmark lays out, with words of a language that uses it. */
internal enum class Script(private val words: String, private val separator: String) {
    LATIN(
        "the train leaves early and we walk along the river until a small café opens near the " +
            "old bridge where people read, talk and watch the boats pass",
        " ",
    ),
    ARABIC(
        "يغادر القطار مبكرا ثم نمشي على ضفة النهر حتى يفتح مقهى صغير قرب الجسر القديم حيث " +
            "يقرأ الناس ويتحدثون ويشاهدون القوارب",
        " ",
    ),
    CHINESE(
        "火车 很早 出发， 我们 沿着 河边 散步， 直到 旧桥 旁边 的 小 咖啡馆 开门。 人们 在 那里 读书、 聊天， 看着 船只 经过。",
        "",
    ),
    ;

    /** Returns a paragraph of a length in UTF-16 code units, which is the same in every run. */
    fun paragraph(length: Int): String {
        val random = Random(length)
        val words = words.split(' ')
        return buildString {
            while (this.length < length) append(words.random(random)).append(separator)
        }.take(length).trimEnd()
    }
}

/** The Markdown documents that the benchmark shows. */
internal class Texts(assets: AssetManager) {
    private val mixed = assets.open("mixed.md").bufferedReader().use { it.readText() }

    /** Returns the start of `mixed.md`, or of its repetition, with a length in UTF-16 code units. */
    fun mixed(length: Int): String = mixed.repeat(length / mixed.length + 1).take(length)
}
