package com.rork.markdown.frames

import android.view.View
import android.view.animation.AnimationUtils
import java.util.WeakHashMap

/**
 * The frames that windows leave out because a view needs another size first.
 *
 * All views of a window share them. Two views that keep changing each other's size could otherwise
 * stop the window from ever drawing again.
 */
internal object SkippedFrames {
    /**
     * The frame that a window left out last and its last drawing before that, both by their time.
     */
    private class SkippedFrame(val time: Long, val drawingTime: Long)

    /** The latest frame that each window left out, by the root of its views. */
    private val frames = WeakHashMap<View, SkippedFrame>()

    /**
     * Returns whether the window of a view may leave out this frame, which it may once in a row.
     *
     * Any number of views can ask for the same frame.
     */
    fun skip(view: View): Boolean {
        val time = AnimationUtils.currentAnimationTimeMillis()
        val latest = frames[view.rootView]
        if (latest?.drawingTime == view.drawingTime) return latest.time == time
        frames[view.rootView] = SkippedFrame(time, view.drawingTime)
        return true
    }
}
