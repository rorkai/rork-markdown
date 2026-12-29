package com.rork.markdown.drawing

import kotlin.math.max
import kotlin.math.min

/** Some heights of a document in pixels, from [top] to [bottom]. */
internal data class Heights(val top: Int, val bottom: Int) {
    val size: Int
        get() = bottom - top

    fun extended(distance: Int): Heights = Heights(top - distance, bottom + distance)

    fun overlaps(other: Heights): Boolean = top < other.bottom && bottom > other.top

    /** Returns whether all of [other] that lies in a text of some height lies in these heights. */
    fun holds(other: Heights, textHeight: Int): Boolean {
        val start = max(other.top, 0)
        val end = min(other.bottom, textHeight)
        return start >= end || start >= top && end <= bottom
    }
}
