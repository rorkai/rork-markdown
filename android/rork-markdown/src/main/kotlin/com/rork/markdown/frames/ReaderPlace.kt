package com.rork.markdown.frames

import android.view.ViewGroup

/**
 * Where a reader was in a scrolling view before a layout.
 *
 * @property start How many pixels the view with the text started below where the reader reads from,
 *   which is the top of the scrolling view or the lower edge of its padding. It is negative when
 *   they had scrolled into the text.
 * @property rows What a list showed before the layout, or `null` for any other scrolling view.
 */
internal class ReaderPlace(private val parent: ViewGroup, val start: Int, val rows: ListRows?) {
    private val content = parent.getChildAt(0)
    private val offset = parent.scrollY

    /**
     * Returns whether the reader still belongs there after the layout.
     *
     * When the scrolling view moved, the app moved it, and its place counts. The exception is a
     * scrolling view that came to its new end. A list moves its rows instead of its content, so
     * [ListRows] tells whether it moved.
     *
     * @param scrollingParent The view that scrolls the text now, or `null` without any. It is a view
     *   around the earlier one once everything in that one fits.
     */
    fun isIn(scrollingParent: ViewGroup?): Boolean {
        if (scrollingParent != null && scrollingParent !== parent) return false
        if (rows != null) return rows.keepReader()
        if (parent.indexOfChild(content) < 0) return false
        return parent.scrollY.let {
            it == offset || it < offset && !ScrollAnchor.canScroll(parent, 1)
        }
    }
}
