package com.rork.markdown.frames

import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout

/**
 * The topmost and the lowest row that a list showed in a frame, and where they were.
 *
 * In a layout, a list that starts at its top keeps the upper edge of its topmost row, and one that
 * starts at its end keeps the lower edge of its lowest one. If neither stays, the app scrolled.
 *
 * @property wasAtEnd Whether the list showed its end.
 */
internal class ListRows
private constructor(
    private val list: ViewGroup,
    private val topmost: View,
    private val top: Int,
    private val lowest: View,
    private val below: Int,
    val wasAtEnd: Boolean,
) {
    private val width = list.width

    /** Whether the list got another width since. */
    val hasNewWidth: Boolean
        get() = list.width != width

    /** Returns the rows after all of them moved down by a distance. */
    fun movedBy(distance: Int): ListRows =
        if (distance == 0) {
            this
        } else {
            ListRows(list, topmost, top + distance, lowest, below + distance, wasAtEnd = false)
        }

    /**
     * Returns whether a reader keeps their line after the layout.
     *
     * A list that showed its end and shows it again stays there. One that came to its new end,
     * because its rows became shorter, did not scroll.
     */
    fun keepReader(): Boolean {
        val isAtEnd = !ScrollAnchor.canScroll(list, 1)
        if (list.indexOfChild(lowest) >= 0 && lowest.bottom - spaceIn(list) == below) {
            return !wasAtEnd || !isAtEnd
        }
        if (list.indexOfChild(topmost) < 0) return false
        return topmost.top == top || topmost.top > top && isAtEnd
    }

    companion object {
        /** Returns the rows of a list, or `null` for an empty one or a view like a `ScrollView`. */
        fun of(list: ViewGroup): ListRows? {
            if (list is FrameLayout) return null
            var topmost = list.getChildAt(0) ?: return null
            var lowest = topmost
            for (index in 1 until list.childCount) {
                val row = list.getChildAt(index)
                if (row.top < topmost.top) topmost = row
                if (row.bottom > lowest.bottom) lowest = row
            }
            val isAtEnd = !ScrollAnchor.canScroll(list, 1)
            val below = lowest.bottom - spaceIn(list)
            return ListRows(list, topmost, topmost.top, lowest, below, isAtEnd)
        }

        /** Returns the height that a list has for its rows, without its padding. */
        private fun spaceIn(list: ViewGroup): Int =
            list.height - list.paddingTop - list.paddingBottom
    }
}
