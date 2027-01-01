package com.rork.markdown.text

import android.content.res.Resources
import android.graphics.Typeface
import com.rork.markdown.MarkdownSide
import com.rork.markdown.MarkdownStyle
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * The sizes of a document in pixels, which follow the style of the app and the settings of the
 * reader.
 *
 * Sizes of text are in scale-independent pixels (sp) here, and distances in density-independent
 * pixels (dp). Distances between texts grow with the size of the body text. Every distance ends up
 * as a whole number of pixels, so that lines and shapes lie on pixels. A distance that an app sets
 * grows, or stays, like the one that it replaces.
 *
 * @property isRightToLeft Whether the view has a layout from right to left, which turns the row above
 *   code around.
 */
internal class DocumentStyle(
    resources: Resources,
    style: MarkdownStyle,
    val isRightToLeft: Boolean,
) {
    /**
     * The look of a text, with the number of its typeface in [Typefaces] and the line height as a
     * multiple of the size.
     */
    private class Text(val typeface: Int, val size: Float, val weight: Int, val lineHeight: Float)

    private val parts = style.parts
    private val settings = TextSettings(resources)
    private val density = resources.displayMetrics.density
    private val typefacesOfApp = LinkedHashSet<TextTypeface>()

    private val body = text(parts.text, Text(Typefaces.SANS_SERIF, 16f, REGULAR, 1.5f))
    private val scale = settings.pixels(body.size) / body.size
    private val blockSpacing = grown(parts.blockSpacing ?: 12f)

    /**
     * The numbers in the order in which the core reads them, as `Sizes::read` in
     * `crates/rork-markdown-android/src/style.rs` names them.
     */
    val numbers: FloatArray =
        numbers(body) +
            headings() +
            codeBlock() +
            codeSpan() +
            flag(parts.link.isUnderlined ?: true) +
            quote() +
            lists() +
            table() +
            mathBlock() +
            flag(parts.inlineMath.color != null) +
            thematicBreak() +
            settings.weight(BOLD).toFloat() +
            blockSpacing +
            density +
            flag(isRightToLeft)

    /**
     * The fonts of the texts in this style, whose typefaces [numbers] found.
     *
     * The style of the app keeps them as well. An app that closes its last text and opens another one
     * would otherwise wait until all fonts are read again.
     */
    val fonts = SharedFonts.of(typefacesOfApp).also { style.fonts = it }

    private fun headings(): FloatArray {
        val defaults =
            listOf(
                Text(body.typeface, 24f, BOLD, 1.33f),
                Text(body.typeface, 20f, BOLD, 1.4f),
                Text(body.typeface, 18f, SEMIBOLD, 1.4f),
                Text(body.typeface, 16f, SEMIBOLD, 1.5f),
                Text(body.typeface, 14f, SEMIBOLD, 1.43f),
                Text(body.typeface, 14f, SEMIBOLD, 1.43f),
            )
        return defaults.foldIndexed(floatArrayOf()) { index, numbers, default ->
            val heading = parts.heading(index + 1)
            val space =
                block(
                    heading.blockSpacing,
                    top = grown(heading.topPadding ?: 0f),
                    side = line(heading.horizontalPadding ?: 0f),
                    bottom = grown(heading.bottomPadding ?: 0f),
                )
            val box =
                box(
                    heading.backgroundColor,
                    heading.cornerRadius,
                    heading.borderWidth,
                    heading.borderSides,
                )
            numbers + numbers(text(heading, default)) + space + box
        }
    }

    /**
     * Returns whether a block has a box, the radius of its corners, the width of its border and the
     * sum of the numbers that the core has for the sides with a border.
     */
    private fun box(
        color: Int?,
        radius: Float?,
        border: Float?,
        sides: Set<MarkdownSide>?,
    ): FloatArray {
        val width = line(border ?: 0f)
        val sidesWithBorder = if (width > 0) sides ?: MarkdownSide.entries else emptySet()
        val (left, right) =
            if (isRightToLeft) MarkdownSide.END to MarkdownSide.START
            else MarkdownSide.START to MarkdownSide.END
        val numbers =
            listOf(left to 1, MarkdownSide.TOP to 2, right to 4, MarkdownSide.BOTTOM to 8)
        val sum = numbers.sumOf { (side, number) -> if (side in sidesWithBorder) number else 0 }
        return flag(color != null || sum > 0) +
            floatArrayOf(line(radius ?: 0f), width, sum.toFloat())
    }

    private fun codeBlock(): FloatArray {
        val code = parts.codeBlock
        val vertical = line(code.verticalPadding ?: 12f)
        val horizontal = line(code.horizontalPadding ?: 16f)
        return numbers(text(code, Text(Typefaces.MONOSPACE, 14f, REGULAR, 1.43f))) +
            block(code.blockSpacing, vertical, horizontal, vertical) +
            line(code.cornerRadius ?: 16f) +
            line(code.borderWidth ?: 1f) +
            codeHeader()
    }

    private fun codeHeader(): FloatArray {
        val code = parts.codeBlock
        val typeface = code.headerTypeface?.let(::numberOf) ?: body.typeface
        val name = Text(typeface, code.headerSize ?: 13f, code.headerWeight ?: MEDIUM, 1.5f)
        return flag(code.isHeaderVisible ?: true) +
            numbers(name) +
            line(code.headerBorderWidth ?: code.borderWidth ?: 1f)
    }

    private fun codeSpan(): FloatArray {
        val code = parts.codeSpan
        val typeface = code.typeface?.let(::numberOf) ?: Typefaces.MONOSPACE
        val text = Text(typeface, code.size ?: 14.5f, code.weight ?: REGULAR, 1.43f)
        return numbers(text) + flag(code.color != null)
    }

    private fun quote(): FloatArray {
        val quote = parts.quote
        return numbers(text(quote, body)) +
            indent(quote.indentation ?: 16f) +
            line(quote.borderWidth ?: 3f) +
            grown(quote.paragraphSpacing ?: PARAGRAPH_SPACING)
    }

    private fun lists(): FloatArray {
        val all = parts.list
        val spacing = all.paragraphSpacing ?: PARAGRAPH_SPACING
        val shared = floatArrayOf(indent(22f), grown(16f), grown(4f), line(1.5f), grown(spacing))
        return parts.lists.fold(shared) { numbers, list ->
            numbers +
                floatArrayOf(
                    (list.indentation ?: all.indentation)?.let(::indent) ?: NOT_SET,
                    max(grown(list.markerSpacing ?: all.markerSpacing ?: 8f), 1f),
                    (list.bulletSize ?: all.bulletSize)?.let(::grown) ?: NOT_SET,
                    grown(list.paragraphSpacing ?: spacing),
                )
        }
    }

    private fun table(): FloatArray {
        val table = parts.table
        val rows = text(table, body)
        val quotedRows = text(table, text(parts.quote, body))
        fun header(rows: Text): FloatArray {
            val typeface = table.headerTypeface?.let(::numberOf) ?: rows.typeface
            val weight = table.headerWeight ?: rows.weight
            return numbers(Text(typeface, rows.size, weight, rows.lineHeight))
        }
        val border = line(table.borderWidth ?: 1f)
        val vertical = max(grown(table.verticalPadding ?: 8f), border)
        val horizontal = max(line(table.horizontalPadding ?: 12f), border)
        return numbers(rows) +
            header(rows) +
            numbers(quotedRows) +
            header(quotedRows) +
            flag(table.headerWeight == null) +
            block(table.blockSpacing, vertical, horizontal, vertical) +
            line(table.cornerRadius ?: 12f) +
            border
    }

    private fun mathBlock(): FloatArray {
        val formula = parts.mathBlock
        val vertical = line(formula.verticalPadding ?: 4f)
        val horizontal = line(formula.horizontalPadding ?: 0f)
        val box =
            box(
                formula.backgroundColor,
                formula.cornerRadius,
                formula.borderWidth,
                formula.borderSides,
            )
        return floatArrayOf(formula.size?.let(settings::pixels) ?: NOT_SET) +
            block(formula.blockSpacing, vertical, horizontal, vertical) +
            box +
            flag(formula.color != null)
    }

    private fun thematicBreak(): FloatArray {
        val padding = grown(parts.thematicBreak.verticalPadding ?: 12f)
        return floatArrayOf(line(1f)) +
            block(parts.thematicBreak.blockSpacing, padding, bottom = padding)
    }

    /** Returns what an app set for a text, and the look of another text for the rest. */
    private fun text(part: MarkdownStyle.TextStyle, otherwise: Text): Text {
        val size = part.size ?: otherwise.size
        val lineHeight = part.lineHeight?.let { min(it / size, Float.MAX_VALUE) }
        return Text(
            part.typeface?.let(::numberOf) ?: otherwise.typeface,
            size,
            part.weight ?: otherwise.weight,
            lineHeight ?: otherwise.lineHeight,
        )
    }

    private fun numberOf(typeface: Typeface): Int {
        val known = Typefaces.of(typeface)
        if (known.isOfApp) typefacesOfApp += known
        return known.number
    }

    /** Returns the typeface of a text, its size, its weight and the distance between baselines. */
    private fun numbers(text: Text): FloatArray {
        val pixels = settings.pixels(text.size)
        val weight = settings.weight(text.weight).toFloat()
        val lineHeight = whole(pixels * text.lineHeight)
        return floatArrayOf(text.typeface.toFloat(), pixels, weight, lineHeight)
    }

    /** Returns the space around the text of a block, and the space below the block. */
    private fun block(
        spacing: Float?,
        top: Float = 0f,
        side: Float = 0f,
        bottom: Float = 0f,
    ): FloatArray = floatArrayOf(top, side, bottom, spacing?.let(::grown) ?: blockSpacing)

    private fun flag(isSet: Boolean): FloatArray = floatArrayOf(if (isSet) 1f else 0f)

    /** Returns a distance that grows with the text. */
    private fun grown(distance: Float): Float = whole(distance * scale)

    /**
     * Returns a distance that grows with the text up to twice its length, so that text in nested
     * lists and quotes keeps room at the largest sizes.
     */
    private fun indent(distance: Float): Float = min(grown(distance), whole(2 * distance * density))

    /** Returns a distance that the size of the text does not change, which is a pixel at least. */
    private fun line(distance: Float): Float =
        if (distance > 0) max(whole(distance * density), 1f) else 0f

    private fun whole(pixels: Float): Float = pixels.roundToInt().toFloat()

    private companion object {
        const val REGULAR = 400
        const val MEDIUM = 500
        const val SEMIBOLD = 600
        const val BOLD = 700

        /** The space between two items of a loose list and between two blocks in an item or a quote. */
        const val PARAGRAPH_SPACING = 8f

        /** What stands for a number that the core chooses. */
        const val NOT_SET = -1f
    }
}
