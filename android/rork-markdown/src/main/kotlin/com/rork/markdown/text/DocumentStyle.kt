package com.rork.markdown.text

import android.content.res.Resources
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * The sizes of a document in pixels, which follow the settings of the reader.
 *
 * Sizes of text are in scale-independent pixels (sp) here, and distances in density-independent
 * pixels (dp). Distances between texts grow with the size of the body text. Every distance ends up
 * as a whole number of pixels, so that lines and shapes lie on pixels.
 */
internal class DocumentStyle(resources: Resources) {
    private val settings = TextSettings(resources)
    private val density = resources.displayMetrics.density
    private val scale = settings.pixels(BODY_SIZE) / BODY_SIZE

    private val body = text(BODY_SIZE, REGULAR, 1.5f)

    /** The headings from level 1 to level 6. */
    private val headings =
        text(24f, BOLD, 1.33f) +
            text(20f, BOLD, 1.4f) +
            text(18f, SEMIBOLD, 1.4f) +
            text(BODY_SIZE, SEMIBOLD, 1.5f) +
            text(14f, SEMIBOLD, 1.43f) +
            text(14f, SEMIBOLD, 1.43f)
    private val code = text(14f, REGULAR, 1.43f)
    private val codeSpan = text(14.5f, REGULAR, 1.43f)

    /** The weight of strong text, unless the text around it is bolder. */
    private val boldWeight = settings.weight(BOLD).toFloat()

    /** The space between two blocks. */
    private val blockSpacing = grown(12f)

    /** The space between two items of a loose list and between two blocks in an item or a quote. */
    private val paragraphSpacing = grown(8f)
    private val tabInterval = indent(22f)

    /** The space between the marker of a list item and its text. */
    private val markerSpacing = grown(8f)
    private val taskBox = grown(16f)
    private val taskBoxRadius = grown(4f)

    /** The width of the outline of an open task. */
    private val taskLine = line(1.5f)
    private val quoteIndent = indent(16f)
    private val quoteRule = line(3f)

    /** The height of thematic breaks. */
    private val rule = line(1f)
    private val thematicBreakPadding = grown(12f)

    /** The space above and below a display formula. */
    private val formulaPadding = line(4f)
    private val cardRadius = line(16f)
    private val tableRadius = line(12f)

    /** The width of the border of a code block or a table, and of the lines in a table. */
    private val cardBorder = line(1f)

    /** The space between a card and its code, first above and below it and then beside it. */
    private val codePadding = floatArrayOf(line(12f), line(16f))

    /** The space around the text of a table cell, first above and below it and then beside it. */
    private val cellPadding = floatArrayOf(grown(8f), line(12f))

    /**
     * The numbers in the order in which the core reads them, as `Sizes::read` in
     * `crates/rork-markdown-android/src/style.rs` names them.
     */
    val numbers: FloatArray =
        body +
            headings +
            code +
            codeSpan +
            floatArrayOf(
                boldWeight,
                blockSpacing,
                paragraphSpacing,
                tabInterval,
                markerSpacing,
                taskBox,
                taskBoxRadius,
                taskLine,
                quoteIndent,
                quoteRule,
                rule,
                thematicBreakPadding,
                formulaPadding,
                cardRadius,
                tableRadius,
                cardBorder,
            ) +
            codePadding +
            cellPadding +
            density

    /** Returns the size of a text, its weight and the distance between its baselines. */
    private fun text(size: Float, weight: Int, lineHeight: Float): FloatArray {
        val pixels = settings.pixels(size)
        return floatArrayOf(pixels, settings.weight(weight).toFloat(), whole(pixels * lineHeight))
    }

    /** Returns a distance that grows with the text. */
    private fun grown(distance: Float): Float = whole(distance * scale)

    /**
     * Returns a distance that grows with the text up to twice its length, so that text in nested
     * lists and quotes keeps room at the largest sizes.
     */
    private fun indent(distance: Float): Float = min(grown(distance), whole(2 * distance * density))

    /** Returns a distance that the size of the text does not change. */
    private fun line(distance: Float): Float = max(whole(distance * density), 1f)

    private fun whole(pixels: Float): Float = pixels.roundToInt().toFloat()

    private companion object {
        const val BODY_SIZE = 16f
        const val REGULAR = 400
        const val SEMIBOLD = 600
        const val BOLD = 700
    }
}
