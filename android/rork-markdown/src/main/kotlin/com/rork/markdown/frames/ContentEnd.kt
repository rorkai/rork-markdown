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

    /** The space that a list keeps below its last row beside its padding, such as for a divider. */
    private var spaceBelow = 0

    /** Finds the end in the latest layout. */
    fun update() {
        val lowest = lowestEdge()
        val space = parent.height - parent.paddingBottom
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
     * Returns whether a list shows its last row.
     *
     * A `RecyclerView` tells this only to a screen reader. One with a layout manager of the app can
     * tell nothing, and its lowest row then counts as the last.
     */
    private fun showsLastRow(): Boolean {
        if (parent is AbsListView) return parent.lastVisiblePosition == parent.count - 1
        @Suppress("DEPRECATION")
        val event = AccessibilityEvent.obtain(AccessibilityEvent.TYPE_VIEW_SCROLLED)
        parent.onInitializeAccessibilityEvent(event)
        return event.toIndex < 0 || event.itemCount < 0 || event.toIndex == event.itemCount - 1
    }
}
