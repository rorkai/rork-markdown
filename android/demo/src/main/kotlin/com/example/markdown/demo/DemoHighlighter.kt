package com.example.markdown.demo

import android.content.Context
import com.rork.markdown.MarkdownCode
import com.rork.markdown.MarkdownCodeHighlight
import com.rork.markdown.MarkdownCodeHighlighter

/** Colors the keywords and the strings of Kotlin, and leaves other code as it is. */
internal class DemoHighlighter(context: Context) : MarkdownCodeHighlighter {
    private val keywordColor = context.getColor(R.color.code_keyword)
    private val stringColor = context.getColor(R.color.code_string)
    private val keyword = Regex("""\b(else|for|fun|if|in|return|val|var|when)\b""")
    private val string = Regex(""""[^"\n]*"""")

    override fun highlight(code: MarkdownCode): List<MarkdownCodeHighlight> {
        if (code.language != "kotlin") return emptyList()
        return parts(keyword, code, keywordColor) + parts(string, code, stringColor)
    }

    private fun parts(regex: Regex, code: MarkdownCode, color: Int) = buildList {
        val matcher = regex.toPattern().matcher(code.text)
        while (matcher.find()) {
            add(MarkdownCodeHighlight(matcher.start() until matcher.end(), color))
        }
    }
}
