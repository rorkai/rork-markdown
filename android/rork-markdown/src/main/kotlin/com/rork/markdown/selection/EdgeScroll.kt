package com.rork.markdown.selection

import android.graphics.Rect
import android.view.animation.AnimationUtils
import android.widget.AbsListView
import com.rork.markdown.MarkdownView
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * Scrolls the views around a text while a finger that selects rests at the edge of what they show.
 *
 * It asks them to show a little more of the text in each frame. A `ScrollView`, a `RecyclerView` and
 * a `ListView` do so, and nothing happens in a view that does not scroll. The nearer the finger is
 * to the edge, the faster the text moves.
 *
 * @param onScroll Runs after each step, because other text is under the finger then.
 */
internal class EdgeScroll(private val view: MarkdownView, private val onScroll: () -> Unit) {
    private val step = Runnable(::scroll)

    /** The part of the view that shows, in the places of its content, which the app can scroll. */
    private val visible = Rect()
    private val bottom: Int
        get() = view.scrollY + view.height
    private val density = view.resources.displayMetrics.density

    /** The height on the screen that the finger points at. */
    private var screenY = 0f
    private var isScrolling = false
    private var lastTime = 0L

    /** How far the text should have moved, with the part of a pixel that no view can show. */
    private var distance = 0f

    /** Follows the finger to a height on the screen. */
    fun follow(screenY: Float) {
        this.screenY = screenY
        if (isScrolling || speed() == 0f) return
        isScrolling = true
        lastTime = AnimationUtils.currentAnimationTimeMillis()
        distance = 0f
        view.postOnAnimation(step)
    }

    fun stop() {
        view.removeCallbacks(step)
        isScrolling = false
    }

    private fun scroll() {
        val speed = speed()
        if (speed == 0f) return stop()
        val time = AnimationUtils.currentAnimationTimeMillis()
        distance += speed * min(time - lastTime, LONGEST_FRAME) / 1000
        lastTime = time
        val pixels = distance.roundToInt()
        distance -= pixels
        if (pixels != 0) {
            show(pixels)
            onScroll()
        }
        if (isScrolling) view.postOnAnimation(step)
    }

    /**
     * Asks for a line of pixels that lies beyond the edge.
     *
     * A `ListView` counts its padding as a part of what it shows, so it would not move for a line
     * that is under its padding.
     */
    private fun show(pixels: Int) {
        val list = view.scrollingParent() as? AbsListView
        if (list != null) {
            val (above, below) = visible.top - view.scrollY to bottom - visible.bottom
            return list.scrollListBy(pixels.coerceIn(-above, below))
        }
        if (pixels > 0) {
            val end = min(visible.bottom + pixels, bottom)
            visible.top = end - 1
            visible.bottom = end
        } else {
            visible.top = max(visible.top + pixels, view.scrollY)
            visible.bottom = visible.top + 1
        }
        view.requestRectangleOnScreen(visible, true)
    }

    /**
     * Returns how many pixels the text has to move in a second, which is a negative number upwards
     * and 0 when the finger is at no edge or no more text is there.
     */
    private fun speed(): Float {
        if (!view.getLocalVisibleRect(visible)) return 0f
        val y = view.placeFromScreen(0f, screenY).y + view.scrollY
        val edge = min(EDGE * density, visible.height() / 4f)
        val above = ((visible.top + edge - y) / edge).coerceIn(0f, 1f)
        val below = ((y - visible.bottom + edge) / edge).coerceIn(0f, 1f)
        return when {
            above > 0 && visible.top > view.scrollY -> -above * HIGHEST_SPEED * density
            below > 0 && visible.bottom < bottom -> below * HIGHEST_SPEED * density
            else -> 0f
        }
    }

    private companion object {
        /** The height in dp of the area at an edge in which a finger scrolls. */
        const val EDGE = 56

        /** The speed at the very edge, in dp in a second. */
        const val HIGHEST_SPEED = 900

        /** The longest time in milliseconds that a step makes up for, after a late frame. */
        const val LONGEST_FRAME = 50L
    }
}
