package com.rork.markdown.drawing

import android.graphics.Color
import android.graphics.ColorSpace
import kotlin.math.hypot

/**
 * The colors of text with outlines, which are nearly those that a `TextView` of Android 16 takes.
 *
 * A dark color gets darker and a light one lighter, and each keeps its hue. Grays become black or
 * white, except for those in the middle.
 */
internal object OutlinedColors {
    private val space = ColorSpace.get(ColorSpace.Named.SRGB)
    private val toLab = ColorSpace.connect(space, ColorSpace.get(ColorSpace.Named.CIE_LAB))
    private val fromLab = ColorSpace.connect(ColorSpace.get(ColorSpace.Named.CIE_LAB), space)

    /** Returns whether a color is so light that its letters get a black outline. */
    fun isLight(color: Int): Boolean = lab(color)[0] >= MIDDLE

    /** Returns the color that text in a color takes. */
    fun of(color: Int): Int {
        val (lightness, a, b) = lab(color)
        val isGray = hypot(a, b) < LEAST_CHROMA
        val next =
            when {
                lightness < MIDDLE && isGray && lightness < MIDDLE - STEP -> 0f
                lightness < MIDDLE -> 20f
                !isGray -> 90f
                lightness < MIDDLE + STEP -> 80f
                else -> 100f
            }
        val (red, green, blue) = fromLab.transform(next, a, b)
        return Color.argb(Color.alpha(color) / 255f, red, green, blue)
    }

    private fun lab(color: Int): FloatArray =
        toLab.transform(Color.red(color) / 255f, Color.green(color) / 255f, Color.blue(color) / 255f)

    /** The lightness between dark and light text, on a scale from 0 to 100. */
    private const val MIDDLE = 50f

    /** How far from the middle a gray becomes black or white. */
    private const val STEP = 10f

    /** The chroma from which a color is no gray. */
    private const val LEAST_CHROMA = 12f
}
