package com.example.markdown.demo

import android.content.Context
import android.graphics.Typeface
import com.rork.markdown.MarkdownStyle

/** Returns the look of a magazine, in the colors of the day or the night that the screen shows. */
internal fun magazineStyle(context: Context): MarkdownStyle {
    val accent = context.getColor(R.color.accent)
    val soft = context.getColor(R.color.soft)
    return MarkdownStyle {
        text.typeface = Typeface.SERIF
        text.size = 17f
        text.lineHeight = 27f
        text.color = context.getColor(R.color.ink)
        blockSpacing = 16f
        heading(1).size = 34f
        heading(1).weight = 900
        heading(1).color = accent
        heading(2).size = 24f
        heading(2).topPadding = 12f
        heading(3).color = accent
        codeBlock.backgroundColor = soft
        codeBlock.borderWidth = 0f
        codeBlock.cornerRadius = 4f
        codeSpan.color = accent
        codeSpan.backgroundColor = soft
        link.color = accent
        quote.color = accent
        quote.borderColor = accent
        quote.borderWidth = 6f
        list.markerColor = accent
        list.tint = accent
        table.typeface = Typeface.SANS_SERIF
        table.size = 15f
        table.borderColor = accent
        table.headerBackgroundColor = soft
        table.cornerRadius = 0f
        mathBlock.size = 22f
        thematicBreak.color = accent
    }
}
