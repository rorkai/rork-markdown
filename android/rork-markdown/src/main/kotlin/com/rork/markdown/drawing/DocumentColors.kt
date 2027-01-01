package com.rork.markdown.drawing

import android.content.Context
import android.graphics.Color
import com.rork.markdown.MarkdownStyle
import kotlin.math.roundToInt

/**
 * What the colors of a document are for, by the numbers that the core has for them.
 *
 * `Color` in `crates/rork-markdown-android/src/style.rs` repeats them.
 */
internal object ColorRole {
    const val TEXT = 0

    /** Headings of level 1. The numbers after it are for the other levels. */
    const val HEADING = 1
    const val QUOTED_TEXT = 7
    const val CODE = 8
    const val CODE_BACKGROUND = 9
    const val CODE_BORDER = 10

    /** The name of the language above code, and the symbol of the button beside it. */
    const val CODE_HEADER = 11

    /** The line between that row and the code. */
    const val CODE_HEADER_BORDER = 12
    const val CODE_SPAN = 13
    const val CODE_SPAN_BACKGROUND = 14
    const val LINK = 15
    const val CHECK_MARK = 16
    const val QUOTE_RULE = 17

    /** Thematic breaks. */
    const val RULE = 18
    const val TABLE = 19
    const val TABLE_HEADER = 20

    /** The text of tables in quotes. */
    const val QUOTED_TABLE = 21
    const val QUOTED_TABLE_HEADER = 22
    const val TABLE_BACKGROUND = 23
    const val TABLE_HEADER_BACKGROUND = 24

    /** The border of tables and the lines in them. */
    const val TABLE_BORDER = 25

    /** Formulas that stand alone. */
    const val FORMULA = 26

    /** Formulas between words. */
    const val INLINE_FORMULA = 27

    /** The box behind headings of level 1. The numbers after it are for the other levels. */
    const val HEADING_BACKGROUND = 29

    /** The border of that box, with a number for each level too. */
    const val HEADING_BORDER = 35

    /** The box behind formulas that stand alone. */
    const val FORMULA_BACKGROUND = 41
    const val FORMULA_BORDER = 42

    /**
     * The numbers and the bullets of the lists at level 1 without numbers, and the outline of an open
     * task there. The numbers after it are for the rest of [MarkdownStyle.Builder.lists].
     */
    const val MARKER = 43

    /** The box of a done task, with a number for each of the lists too. */
    const val TASK_BOX = 63

    /** The number of colors. */
    const val COUNT = 83

    /** The colors of text and formulas, and of the markers of lists. */
    val ofText: List<Int> =
        listOf(QUOTED_TEXT, CODE, CODE_HEADER, CODE_SPAN, LINK) +
            listOf(TABLE, TABLE_HEADER, QUOTED_TABLE, QUOTED_TABLE_HEADER, FORMULA, INLINE_FORMULA) +
            (TEXT until QUOTED_TEXT) + (MARKER until TASK_BOX)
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
 * With outlines, every color of text gets darker or lighter, also one that the app set.
 *
 * @param contrast How much contrast the reader asks for, as [ContrastSetting.level] tells it.
 * @param outlinesText Whether letters get outlines, as [ContrastSetting.outlinesText] tells it.
 */
internal class DocumentColors(
    context: Context,
    style: MarkdownStyle,
    private val contrast: Float,
    val outlinesText: Boolean = false,
) {
    private val colors = IntArray(ColorRole.COUNT)

    /** The colors of outlined text by those that they take the place of. */
    private val outlined = HashMap<Int, Int>()

    init {
        val parts = style.parts
        val text =
            parts.text.color ?: color(context, android.R.attr.textColorPrimary, Color.BLACK)
        val secondary = mixed(color(context, android.R.attr.textColorSecondary, text), text)
        val quoted = parts.quote.color ?: secondary
        val border = faded(text, 0.12f, highest = 0.6f)
        val rule = faded(text, 0.2f, highest = 0.6f)
        colors[ColorRole.TEXT] = text
        for (index in 0 until 6) {
            val heading = parts.heading(index + 1)
            colors[ColorRole.HEADING + index] = heading.color ?: text
            colors[ColorRole.HEADING_BACKGROUND + index] =
                heading.backgroundColor ?: Color.TRANSPARENT
            colors[ColorRole.HEADING_BORDER + index] = heading.borderColor ?: border
        }
        colors[ColorRole.QUOTED_TEXT] = quoted
        val code = parts.codeBlock
        val codeBorder = code.borderColor ?: border
        colors[ColorRole.CODE] = code.color ?: text
        colors[ColorRole.CODE_BACKGROUND] = code.backgroundColor ?: faded(text, 0.04f)
        colors[ColorRole.CODE_BORDER] = codeBorder
        colors[ColorRole.CODE_HEADER] = code.headerColor ?: secondary
        colors[ColorRole.CODE_HEADER_BORDER] = code.headerBorderColor ?: codeBorder
        colors[ColorRole.CODE_SPAN] = parts.codeSpan.color ?: text
        val span = parts.codeSpan.backgroundColor ?: faded(text, 0.08f, highest = 0.16f)
        colors[ColorRole.CODE_SPAN_BACKGROUND] = span
        colors[ColorRole.LINK] =
            parts.link.color ?: color(context, android.R.attr.textColorLink, text)
        parts.lists.forEachIndexed { index, list ->
            colors[ColorRole.MARKER + index] =
                list.markerColor ?: parts.list.markerColor ?: secondary
            colors[ColorRole.TASK_BOX + index] = list.tint ?: parts.list.tint ?: text
        }
        colors[ColorRole.CHECK_MARK] = color(context, android.R.attr.colorBackground, Color.WHITE)
        colors[ColorRole.QUOTE_RULE] = parts.quote.borderColor ?: rule
        colors[ColorRole.RULE] = parts.thematicBreak.color ?: rule
        val table = parts.table
        colors[ColorRole.TABLE] = table.color ?: text
        colors[ColorRole.TABLE_HEADER] = table.headerColor ?: table.color ?: text
        colors[ColorRole.QUOTED_TABLE] = table.color ?: quoted
        colors[ColorRole.QUOTED_TABLE_HEADER] = table.headerColor ?: table.color ?: quoted
        colors[ColorRole.TABLE_BACKGROUND] = table.backgroundColor ?: Color.TRANSPARENT
        val header = table.headerBackgroundColor ?: faded(text, 0.04f, highest = 0.12f)
        colors[ColorRole.TABLE_HEADER_BACKGROUND] = header
        colors[ColorRole.TABLE_BORDER] = table.borderColor ?: border
        val formula = parts.mathBlock
        colors[ColorRole.FORMULA] = formula.color ?: text
        colors[ColorRole.FORMULA_BACKGROUND] = formula.backgroundColor ?: Color.TRANSPARENT
        colors[ColorRole.FORMULA_BORDER] = formula.borderColor ?: border
        colors[ColorRole.INLINE_FORMULA] = parts.inlineMath.color ?: text
        if (outlinesText) {
            for (role in ColorRole.ofText) colors[role] = OutlinedColors.of(colors[role])
        }
    }

    /**
     * Returns the color that the core names by a number.
     *
     * A number past all of [ColorRole] is a color of the highlighter itself.
     */
    operator fun get(number: Int): Int =
        colors.getOrElse(number) {
            if (outlinesText) outlined.getOrPut(number) { OutlinedColors.of(number) } else number
        }

    /** Returns whether text in a color is light, so that it stands out from a dark background. */
    fun isLight(number: Int): Boolean = OutlinedColors.isLight(get(number))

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
