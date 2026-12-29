package com.rork.markdown.selection

import android.graphics.Rect
import android.graphics.RectF
import android.view.View
import android.widget.Magnifier

/**
 * Enlarges the text at the end of a selection that a finger moves, because the finger covers it.
 *
 * It follows the finger along the line and shows the middle of the line, as in a `TextView`.
 */
internal class SelectionMagnifier(private val view: View) {
    private val magnifier by lazy(LazyThreadSafetyMode.NONE) { Magnifier.Builder(view).build() }
    private val update = Runnable { if (isShown) magnifier.update() }
    private var isShown = false

    /** What it covers in the window, or `null` while it is hidden. */
    val frame: Rect?
        get() {
            val corner = magnifier.takeIf { isShown }?.position ?: return null
            return Rect(corner.x, corner.y, corner.x + magnifier.width, corner.y + magnifier.height)
        }

    /**
     * Shows the text under the finger, or hides the magnifier when the finger is far from the
     * selected text or the letters are too large to become larger.
     *
     * It goes no further than the selected text, so that it still shows letters when the finger is
     * past the end of the line. A window that is hidden while the finger is down has no magnifier,
     * because Android could not tell its place there and would throw.
     *
     * All places are in pixels from the corner of the view.
     *
     * @param finger The distance of the finger from the left edge.
     * @param selected The selected part of the line that the end of the selection is in. It has no
     *   width when the selection ends at the start of the line.
     */
    fun follow(finger: Float, selected: RectF) {
        val scale = view.scale()
        if (scale == null || view.windowVisibility != View.VISIBLE) return hide()
        val width = magnifier.width / magnifier.zoom / scale.x
        val height = magnifier.height / magnifier.zoom / scale.y
        val isNear = finger in selected.left - width..selected.right + width
        if (!isNear || selected.height() * LETTERS > height) return hide()
        val middle = finger.coerceIn(selected.left, selected.right)
        magnifier.show(middle * scale.x, selected.centerY() * scale.y)
        isShown = true
        view.post(update)
    }

    fun hide() {
        if (!isShown) return
        isShown = false
        view.removeCallbacks(update)
        magnifier.dismiss()
    }

    private companion object {
        /** The part of the height of a line that its letters take up. */
        const val LETTERS = 0.75f
    }
}
