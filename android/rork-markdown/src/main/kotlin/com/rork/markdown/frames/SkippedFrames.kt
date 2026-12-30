package com.rork.markdown.frames

import android.view.Choreographer
import android.view.View
import java.util.WeakHashMap

/**
 * The frames that windows leave out because a view needs another size first.
 *
 * All views of a window share them. Two views that keep changing each other's size could otherwise
 * stop the window from ever drawing again.
 */
internal object SkippedFrames {
    /**
     * A frame that a window left out, with the time of its last drawing before that.
     *
     * The time of the frame itself does not tell it from the next one. After a late frame, Android
     * can give two frames in a row the same time.
     */
    private class SkippedFrame(val drawingTime: Long) {
        /** Whether the next frame of the screen has begun. */
        var isOver = false
    }

    /** The latest frame that each window left out, by the root of its views. */
    private val frames = WeakHashMap<View, SkippedFrame>()

    /**
     * Returns whether the window of a view may leave out this frame, which it may once in a row.
     *
     * Any number of views can ask for the same frame.
     */
    fun skip(view: View): Boolean {
        val latest = frames[view.rootView]
        if (latest?.drawingTime == view.drawingTime) return !latest.isOver
        val frame = SkippedFrame(view.drawingTime)
        frames[view.rootView] = frame
        Choreographer.getInstance().postFrameCallback { frame.isOver = true }
        return true
    }
}
