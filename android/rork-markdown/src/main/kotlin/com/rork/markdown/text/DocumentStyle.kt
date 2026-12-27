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

    /**
     * The numbers in the order in which the core reads them, as `Sizes::read` in
     * `crates/rork-markdown-android/src/style.rs` names them.
     */
    val numbers: FloatArray =
        floatArrayOf(
            *text(BODY_SIZE, REGULAR, 1.5f),
            *text(24f, BOLD, 1.33f),
            *text(20f, BOLD, 1.4f),
            *text(18f, SEMIBOLD, 1.4f),
            *text(BODY_SIZE, SEMIBOLD, 1.5f),
            *text(14f, SEMIBOLD, 1.43f),
            *text(14f, SEMIBOLD, 1.43f),
            *text(14f, REGULAR, 1.43f),
            *text(14.5f, REGULAR, 1.43f),
            settings.weight(BOLD).toFloat(),
            grown(12f),
            grown(8f),
            indent(22f),
            grown(8f),
            grown(16f),
            grown(4f),
            line(1.5f),
            indent(16f),
            line(3f),
            line(1f),
            grown(12f),
            line(16f),
            line(1f),
            line(12f),
            line(16f),
            grown(8f),
            line(12f),
        )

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
