package com.rork.markdown.frames

import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.ScrollView

/**
 * Where a reader was in a scrolling view before a layout.
 *
 * @property start How many pixels the view with the text started below where the reader reads from,
 *   which is the top of the scrolling view or the lower edge of its padding. It is negative when
 *   they had scrolled into the text.
 */
internal class ReaderPlace(private val parent: ViewGroup, val start: Int) {
    private val firstRow = parent.getChildAt(0)
    private val offset = offset()

    /**
     * Returns whether the reader still belongs there after the layout.
     *
     * When the scrolling view moved, the app moved it, and its place counts. The exception is a
     * scrolling view that came to its new end.
     *
     * @param scrollingParent The view that scrolls the text now, or `null` without any. It is a view
     *   around the earlier one once everything in that one fits.
     */
    fun isIn(scrollingParent: ViewGroup?): Boolean {
        if (scrollingParent != null && scrollingParent !== parent) return false
        if (parent.indexOfChild(firstRow) < 0) return false
        return offset() == offset || offset() < offset && !ScrollAnchor.canScroll(parent, 1)
    }

    /**
     * Returns how far the scrolling view is scrolled.
     *
     * A list moves its rows instead of its content, so the place of the row counts that was its
     * first one. The only child of a [ScrollView] also moves when the view gets another padding.
     */
    private fun offset(): Int =
        if (parent is FrameLayout) parent.scrollY else -(firstRow?.top ?: 0)
}
