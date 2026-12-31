package com.rork.markdown.drawing

import android.content.Context
import android.graphics.Color
import com.rork.markdown.MarkdownStyle
import kotlin.math.roundToInt

/**
 * What a color of a document is for.
 *
 * The core names a color by its place in this list, which `Color` in
 * `crates/rork-markdown-android/src/style.rs` repeats.
 */
internal enum class ColorRole {
    TEXT,
    HEADING_1,
    HEADING_2,
    HEADING_3,
    HEADING_4,
    HEADING_5,
    HEADING_6,
    QUOTED_TEXT,
    CODE,
    CODE_BACKGROUND,
    CODE_BORDER,

    /** The name of the language above code, and the symbol of the button beside it. */
    CODE_HEADER,

    /** The line between that row and the code. */
    CODE_HEADER_BORDER,
    CODE_SPAN,
    CODE_SPAN_BACKGROUND,
    LINK,

    /** The numbers and the bullets of lists, and the outline of an open task. */
    MARKER,

    /** The box of a done task. */
    TASK_BOX,
    CHECK_MARK,
    QUOTE_RULE,

    /** Thematic breaks. */
    RULE,
    TABLE,
    TABLE_HEADER,

    /** The text of tables in quotes. */
    QUOTED_TABLE,
    QUOTED_TABLE_HEADER,
    TABLE_BACKGROUND,
    TABLE_HEADER_BACKGROUND,

    /** The border of tables and the lines in them. */
    TABLE_BORDER,

    /** Formulas that stand alone. */
    FORMULA,

    /** Formulas between words. */
    INLINE_FORMULA,
}

/** Returns the color behind selected text and a pressed link, which is that of a `TextView`. */
internal fun Context.highlightColor(): Int = themeColor(android.R.attr.textColorHighlight)

/** Returns the color over a pressed image, which is that of a pressed button and translucent. */
internal fun Context.pressedColor(): Int = themeColor(android.R.attr.colorControlHighlight)

/** Returns a color of the theme, or a transparent one when the theme does not have it. */
internal fun Context.themeColor(attribute: Int): Int {
    val values = obtainStyledAttributes(intArrayOf(attribute))
    return values.getColor(0, Color.TRANSPARENT).also { values.recycle() }
}

/**
 * The colors of a document, which come from the style that the app set and from its Android theme.
 *
 * Cards and lines take the color of the text and let the background through, so they fit a light
 * theme and a dark one.
 *
 * With more contrast, borders, rules, the fills behind table headers and code in a text, and the
 * secondary color of the theme come closer to the color of the text. The colors of the style stay as
 * the app set them.
 *
 * @param contrast How much contrast the reader asks for, as [ContrastSetting.level] tells it.
 */
internal class DocumentColors(
    context: Context,
    style: MarkdownStyle,
    private val contrast: Float,
) {
    private val colors = IntArray(ColorRole.entries.size)

    init {
        val parts = style.parts
        val text =
            parts.text.color ?: color(context, android.R.attr.textColorPrimary, Color.BLACK)
        val secondary = mixed(color(context, android.R.attr.textColorSecondary, text), text)
        val quoted = parts.quote.color ?: secondary
        val border = faded(text, 0.12f, highest = 0.6f)
        val rule = faded(text, 0.2f, highest = 0.6f)
        set(ColorRole.TEXT, text)
        for (level in 1..6) {
            colors[ColorRole.HEADING_1.ordinal + level - 1] = parts.heading(level).color ?: text
        }
        set(ColorRole.QUOTED_TEXT, quoted)
        val code = parts.codeBlock
        val codeBorder = code.borderColor ?: border
        set(ColorRole.CODE, code.color ?: text)
        set(ColorRole.CODE_BACKGROUND, code.backgroundColor ?: faded(text, 0.04f))
        set(ColorRole.CODE_BORDER, codeBorder)
        set(ColorRole.CODE_HEADER, code.headerColor ?: secondary)
        set(ColorRole.CODE_HEADER_BORDER, code.headerBorderColor ?: codeBorder)
        set(ColorRole.CODE_SPAN, parts.codeSpan.color ?: text)
        val span = parts.codeSpan.backgroundColor ?: faded(text, 0.08f, highest = 0.16f)
        set(ColorRole.CODE_SPAN_BACKGROUND, span)
        set(ColorRole.LINK, parts.link.color ?: color(context, android.R.attr.textColorLink, text))
        set(ColorRole.MARKER, parts.list.markerColor ?: secondary)
        set(ColorRole.TASK_BOX, parts.list.tint ?: text)
        set(ColorRole.CHECK_MARK, color(context, android.R.attr.colorBackground, Color.WHITE))
        set(ColorRole.QUOTE_RULE, parts.quote.borderColor ?: rule)
        set(ColorRole.RULE, parts.thematicBreak.color ?: rule)
        val table = parts.table
        set(ColorRole.TABLE, table.color ?: text)
        set(ColorRole.TABLE_HEADER, table.headerColor ?: table.color ?: text)
        set(ColorRole.QUOTED_TABLE, table.color ?: quoted)
        set(ColorRole.QUOTED_TABLE_HEADER, table.headerColor ?: table.color ?: quoted)
        set(ColorRole.TABLE_BACKGROUND, table.backgroundColor ?: Color.TRANSPARENT)
        val header = table.headerBackgroundColor ?: faded(text, 0.04f, highest = 0.12f)
        set(ColorRole.TABLE_HEADER_BACKGROUND, header)
        set(ColorRole.TABLE_BORDER, table.borderColor ?: border)
        set(ColorRole.FORMULA, parts.mathBlock.color ?: text)
        set(ColorRole.INLINE_FORMULA, parts.inlineMath.color ?: text)
    }

    /**
     * Returns the color that the core names by a number.
     *
     * A number past the first 64 is a color of the highlighter itself.
     */
    operator fun get(number: Int): Int = if (number in 0 until 64) colors[number] else number

    private fun set(role: ColorRole, color: Int) {
        colors[role.ordinal] = color
    }

    private fun color(context: Context, attribute: Int, otherwise: Int): Int {
        val values = context.obtainStyledAttributes(intArrayOf(attribute))
        return values.getColor(0, otherwise).also { values.recycle() }
    }

    /**
     * Returns a color that lets the background through.
     *
     * @param highest The opacity at the highest contrast.
     */
    private fun faded(color: Int, opacity: Float, highest: Float = opacity): Int {
        val alpha = (255 * (opacity + (highest - opacity) * contrast)).roundToInt()
        return Color.argb(alpha, Color.red(color), Color.green(color), Color.blue(color))
    }

    /** Returns a color that comes closer to that of the text with more contrast. */
    private fun mixed(color: Int, text: Int): Int {
        fun part(of: (Int) -> Int) = (of(color) + (of(text) - of(color)) * contrast).roundToInt()
        return Color.argb(part(Color::alpha), part(Color::red), part(Color::green), part(Color::blue))
    }
}
