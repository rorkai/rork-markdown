package com.rork.markdown.frames

import android.view.ViewGroup
import android.view.animation.AnimationUtils
import java.util.WeakHashMap

/**
 * The scrolling views that move themselves, as a `ScrollView` does in a fling.
 *
 * All texts in a scrolling view share this. Only the first one that asks the scrolling view to move
 * on in a frame sees it move.
 */
internal object Flings {
    private class Frame(val time: Long, var hasMoved: Boolean)

    /** The latest frame of each scrolling view that has moved itself before. */
    private val frames = WeakHashMap<ViewGroup, Frame>()

    /** Notes for this frame whether a scrolling view moved when a text asked it to move on. */
    fun note(parent: ViewGroup, hasMoved: Boolean) {
        val time = AnimationUtils.currentAnimationTimeMillis()
        val latest = frames[parent]
        if (latest?.time == time) {
            latest.hasMoved = latest.hasMoved || hasMoved
        } else if (hasMoved || latest != null) {
            frames[parent] = Frame(time, hasMoved)
        }
    }

    /** Returns whether a scrolling view moved itself in the latest frame. */
    fun moves(parent: ViewGroup): Boolean = frames[parent]?.hasMoved == true
}
