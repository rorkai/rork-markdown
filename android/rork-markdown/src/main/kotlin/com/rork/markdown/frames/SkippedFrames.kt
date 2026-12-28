package com.rork.markdown.frames

import android.view.View
import java.util.WeakHashMap

/**
 * The frames that windows leave out because a view needs another size first.
 *
 * All views of a window share them. Two views that keep changing each other's size could otherwise
 * stop the window from ever drawing again.
 */
internal object SkippedFrames {
    /** The time of the last drawing before a window left out a frame, by the root of its views. */
    private val drawingTimes = WeakHashMap<View, Long>()

    /** Returns whether the window of a view may leave out a frame, which it may once in a row. */
    fun skip(view: View): Boolean {
        val time = view.drawingTime
        return drawingTimes.put(view.rootView, time) != time
    }
}
