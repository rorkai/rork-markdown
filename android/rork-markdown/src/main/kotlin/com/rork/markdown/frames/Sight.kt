package com.rork.markdown.frames

import android.graphics.Rect
import android.os.SystemClock
import android.view.MotionEvent
import android.widget.AbsListView
import android.widget.FrameLayout
import com.rork.markdown.InternalMarkdownApi
import com.rork.markdown.MarkdownView
import kotlin.math.min

/**
 * Scrolls the views around this one until the reader sees a frame of it.
 *
 * Views scroll at once, so that the next key finds the text where the reader sees it then. A
 * `ScrollView` takes what its padding covers for a place in sight, such as a line behind the
 * navigation bar, so it scrolls on until the frame is past the padding.
 */
internal fun MarkdownView.bringIntoSight(frame: Rect) {
    stopScrolling()
    askForSight(frame, isAtOnce = true)
    val parent = scrollingParent() ?: return
    val place = Rect(frame).also { parent.offsetDescendantRectToMyCoords(this, it) }
    place.offset(0, -parent.scrollY)
    val above = place.top - parent.paddingTop
    val below = place.bottom - (parent.height - parent.paddingBottom)
    if (above < 0) {
        ScrollAnchor.scroll(parent, above)
    } else if (below > 0) {
        ScrollAnchor.scroll(parent, min(below, above))
    }
}

/**
 * Moves the page up to half a screen up or down while the text goes on there, and returns whether
 * anything around the view heard that.
 *
 * A `ScrollView` and a `ListView` do this themselves when a key reaches them. A `RecyclerView` and a
 * layout of Compose give the focus to what comes after the text, however far that is.
 *
 * @param visible The part of the view that the reader sees.
 */
@OptIn(InternalMarkdownApi::class)
internal fun MarkdownView.scrollPage(visible: Rect, isDown: Boolean): Boolean {
    val parent = scrollingParent()
    if (parent is FrameLayout || parent is AbsListView) return false
    val rest = if (isDown) scrollY + height - visible.bottom else visible.top - scrollY
    if (rest <= 0) return false
    val screen = parent?.height ?: scrollingLayout?.height ?: rootView.height
    val distance = min(rest, screen / 2)
    val edge = if (isDown) visible.bottom + distance else visible.top - distance + 1
    return askForSight(Rect(visible.left, edge - 1, visible.right, edge), isAtOnce = false)
}

/** Asks the views around this one, or else a layout of Compose, to show a frame of it. */
@OptIn(InternalMarkdownApi::class)
private fun MarkdownView.askForSight(frame: Rect, isAtOnce: Boolean): Boolean {
    if (requestRectangleOnScreen(Rect(frame), isAtOnce)) return true
    val scroll = frameScroller ?: return false
    scroll(frame)
    return true
}

/**
 * Ends a scroll of the view around this one that goes on by itself, such as one to the top of a row.
 *
 * It ends when that view hears that a touch was canceled.
 */
internal fun MarkdownView.stopScrolling() {
    val time = SystemClock.uptimeMillis()
    val cancellation = MotionEvent.obtain(time, time, MotionEvent.ACTION_CANCEL, 0f, 0f, 0)
    scrollingParent()?.onInterceptTouchEvent(cancellation)
    cancellation.recycle()
}
