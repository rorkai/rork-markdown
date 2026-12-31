package com.rork.markdown.views

import android.view.View
import android.view.animation.AnimationUtils

/**
 * The time that all texts of a frame spend on the views of the app for blocks of code.
 *
 * A block on the screen gets its view whatever that takes. The views ahead of the screen wait for
 * the next frame once this one has spent its share.
 */
internal object CodeViewTime {
    /** The part of a frame for the views, which is 4 ms at 120 Hz. */
    private const val SHARE = 0.48

    /** What a display shows in a second that does not tell. */
    private const val USUAL_RATE = 60f
    private const val SECOND = 1_000_000_000L
    private var frame = 0L
    private var spent = 0L

    /** Returns whether there is time in this frame for a view ahead of the screen. */
    fun isLeft(view: View): Boolean {
        val rate = view.display?.refreshRate?.takeIf { it > 0 } ?: USUAL_RATE
        startFrame()
        return spent < SECOND * SHARE / rate
    }

    inline fun <T> spend(work: () -> T): T {
        startFrame()
        val start = System.nanoTime()
        try {
            return work()
        } finally {
            spent += System.nanoTime() - start
        }
    }

    private fun startFrame() {
        val now = AnimationUtils.currentAnimationTimeMillis()
        if (now == frame) return
        frame = now
        spent = 0
    }
}
