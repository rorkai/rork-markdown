package com.rork.markdown.text

import android.annotation.TargetApi
import android.content.res.Configuration
import android.content.res.Resources
import android.os.Build
import android.util.TypedValue

/**
 * The size and the weight that a reader chose for text in Android's settings.
 *
 * The values are those of [resources] at each call, so a view asks again when its configuration
 * changes.
 */
internal class TextSettings(private val resources: Resources) {
    /**
     * Returns how many pixels a text size in scale-independent pixels (sp) has.
     *
     * From Android 14 on, a large text grows less than a small one, so no single factor converts
     * them all.
     */
    fun pixels(size: Float): Float =
        TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, size, resources.displayMetrics)

    /**
     * Returns the weight from 1 to 1000 that a text of a weight gets.
     *
     * The setting for bold text, which Android has from version 12 on, makes every text bolder.
     */
    fun weight(weight: Int): Int {
        val adjustment = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) adjustment() else 0
        return (weight + adjustment).coerceIn(1, 1000)
    }

    @TargetApi(Build.VERSION_CODES.S)
    private fun adjustment(): Int =
        when (val adjustment = resources.configuration.fontWeightAdjustment) {
            Configuration.FONT_WEIGHT_ADJUSTMENT_UNDEFINED -> 0
            else -> adjustment
        }
}
