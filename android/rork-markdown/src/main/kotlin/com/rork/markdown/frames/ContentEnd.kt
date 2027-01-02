package com.rork.markdown.frames

import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityEvent
import android.widget.AbsListView
import android.widget.FrameLayout
import kotlin.math.max

/**
 * How far the end of the content of a scrolling view is below what the view shows, in pixels.
 *
 * A list lays out only the rows on the screen. The distance then goes to the end of the last one of
 * them, which need not be the end of the content.
 */
internal class ContentEnd(private val parent: ViewGroup) {
    var distance = 0
        private set

    /** Whether nothing is below the [distance]. */
    var isExact = true
        private set

    /** The number of rows in a list, or `null` for another view and for a list that does not tell. */
    val rowCount: Int?
        get() =
            when (parent) {
                is FrameLayout -> null
                is AbsListView -> parent.count
                else -> shownRows().count.takeIf { it >= 0 }
            }

    /** The space that a list keeps below its last row beside its padding, such as for a divider. */
    private var spaceBelow = 0

    /** Whether the row that the list counts first is the lowest one, as with `reverseLayout`. */
    private var isReversed = false

    /** Finds the end in the latest layout. */
    fun update() {
        val lowest = lowestEdge()
        val space = parent.height - parent.paddingBottom
        if (parent !is FrameLayout) noteOrder()
        when {
            !ScrollAnchor.canScroll(parent, 1) -> {
                if (ScrollAnchor.canScroll(parent, -1)) spaceBelow = max(space - lowest, 0)
                distance = 0
                isExact = true
            }
            parent is FrameLayout -> {
                distance = max(lowest - parent.scrollY - space, 0)
                isExact = true
            }
            else -> {
                distance = max(lowest + spaceBelow - space, 0)
                isExact = distance > 0 && showsLastRow()
            }
        }
    }

    /** Returns the lower edge of the lowest child with its margin. */
    private fun lowestEdge(): Int =
        (0 until parent.childCount).maxOfOrNull { parent.getChildAt(it).lowerEdge() } ?: 0

    private fun View.lowerEdge(): Int =
        bottom + ((layoutParams as? ViewGroup.MarginLayoutParams)?.bottomMargin ?: 0)

    /**
     * Returns whether a list shows the row at its end.
     *
     * A `RecyclerView` tells this only to a screen reader. One with a layout manager of the app can
     * tell nothing, and its lowest row then counts as the last.
     */
    private fun showsLastRow(): Boolean {
        if (parent is AbsListView) return parent.lastVisiblePosition == parent.count - 1
        val rows = shownRows()
        if (rows.last < 0 || rows.count < 0) return true
        return if (isReversed) rows.first == 0 else rows.last == rows.count - 1
    }

    /**
     * Notes whether the list counts its rows from the lowest one.
     *
     * The order of two rows shows it. If a long text leaves room for no other row, a list at its end
     * shows it by the row that is there.
     */
    private fun noteOrder() {
        if (parent is AbsListView || parent.childCount == 0) return
        val order = parent.getChildAt(0).top - parent.getChildAt(parent.childCount - 1).top
        if (order != 0) {
            isReversed = order > 0
        } else if (!ScrollAnchor.canScroll(parent, 1)) {
            isReversed = shownRows().let { it.last >= 0 && it.last < it.count - 1 }
        }
    }

    /**
     * The first and the last row that a list shows, as it counts them, and the number of all rows.
     *
     * Each of them is negative if the list does not tell it.
     */
    private class ShownRows(val first: Int, val last: Int, val count: Int)

    private fun shownRows(): ShownRows {
        @Suppress("DEPRECATION")
        val event = AccessibilityEvent.obtain(AccessibilityEvent.TYPE_VIEW_SCROLLED)
        parent.onInitializeAccessibilityEvent(event)
        return ShownRows(event.fromIndex, event.toIndex, event.itemCount)
    }
}
