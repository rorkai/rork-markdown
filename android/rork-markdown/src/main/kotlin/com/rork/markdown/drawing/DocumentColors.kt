package com.rork.markdown.drawing

import android.content.Context
import android.graphics.Color
import kotlin.math.roundToInt

/**
 * What a color of a document is for.
 *
 * The core names a color by its place in this list, which `Color` in
 * `crates/rork-markdown-android/src/style.rs` repeats.
 */
internal enum class ColorRole {
    TEXT,
    QUOTED_TEXT,
    CODE,
    LINK,
    CODE_SPAN_BACKGROUND,

    /** The numbers and the bullets of lists, and the outline of an open task. */
    MARKER,

    /** The box of a done task. */
    TASK_BOX,
    CHECK_MARK,
    QUOTE_RULE,

    /** Thematic breaks. */
    RULE,

    /** The background of code blocks and of the header rows of tables. */
    CARD,

    /** The border of code blocks and tables, and the lines in a table. */
    CARD_BORDER,
}

/** Returns the color behind selected text and a pressed link, which is that of a `TextView`. */
internal fun Context.highlightColor(): Int = themeColor(android.R.attr.textColorHighlight)

/** Returns the color over a pressed image, which is that of a pressed button and translucent. */
internal fun Context.pressedColor(): Int = themeColor(android.R.attr.colorControlHighlight)

private fun Context.themeColor(attribute: Int): Int {
    val values = obtainStyledAttributes(intArrayOf(attribute))
    return values.getColor(0, Color.TRANSPARENT).also { values.recycle() }
}

/**
 * The colors of a document, which come from the Android theme of an app.
 *
 * Cards and lines take the color of the text and let the background through, so they fit a light
 * theme and a dark one.
 */
internal class DocumentColors(context: Context) {
    private val colors: List<Int>

    init {
        val text = color(context, android.R.attr.textColorPrimary, Color.BLACK)
        val secondary = color(context, android.R.attr.textColorSecondary, text)
        val link = color(context, android.R.attr.textColorLink, text)
        val background = color(context, android.R.attr.colorBackground, Color.WHITE)
        colors =
            ColorRole.entries.map { role ->
                when (role) {
                    ColorRole.TEXT, ColorRole.CODE, ColorRole.TASK_BOX -> text
                    ColorRole.QUOTED_TEXT, ColorRole.MARKER -> secondary
                    ColorRole.LINK -> link
                    ColorRole.CHECK_MARK -> background
                    ColorRole.CODE_SPAN_BACKGROUND -> faded(text, 0.08f)
                    ColorRole.QUOTE_RULE, ColorRole.RULE -> faded(text, 0.2f)
                    ColorRole.CARD -> faded(text, 0.04f)
                    ColorRole.CARD_BORDER -> faded(text, 0.12f)
                }
            }
    }

    /** Returns the color that the core names by a number. */
    operator fun get(role: Int): Int = colors[role]

    private fun color(context: Context, attribute: Int, otherwise: Int): Int {
        val values = context.obtainStyledAttributes(intArrayOf(attribute))
        return values.getColor(0, otherwise).also { values.recycle() }
    }

    private fun faded(color: Int, opacity: Float): Int =
        Color.argb((255 * opacity).roundToInt(), Color.red(color), Color.green(color), Color.blue(color))
}
