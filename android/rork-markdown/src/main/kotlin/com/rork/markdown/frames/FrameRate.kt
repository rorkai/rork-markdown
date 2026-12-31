package com.rork.markdown.frames

import android.os.Build
import android.view.View
import java.util.EnumSet

/** What can move in a view for some time without a finger. */
internal enum class Motion {
    /** New words fade in. */
    FADE,

    /** The content glides to its end. */
    GLIDE,
}

/**
 * Asks for fewer frames than a fast display shows while something moves in a [view], unless the app
 * chose a rate for the view itself.
 *
 * All that moves in the view shares one request, which ends with the last of them. A touch still gets
 * all frames, because Android takes the highest rate that something in the window asks for. Without a
 * request, Android would raise the rate for a view that grows or moves. Android 15 is the first
 * version with such requests.
 */
internal class FrameRate(private val view: View) {
    private val motions = EnumSet.noneOf(Motion::class.java)
    private var isAsked = false

    /** Notes whether something moves in the view. */
    fun follow(motion: Motion, isMoving: Boolean) {
        if (isMoving) motions += motion else motions -= motion
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.VANILLA_ICE_CREAM) return
        if (motions.isNotEmpty() && !isAsked && view.requestedFrameRate.isNaN()) {
            view.requestedFrameRate = FRAMES_PER_SECOND
            isAsked = true
        } else if (motions.isEmpty() && isAsked) {
            if (view.requestedFrameRate == FRAMES_PER_SECOND) {
                view.requestedFrameRate = View.REQUESTED_FRAME_RATE_CATEGORY_DEFAULT
            }
            isAsked = false
        }
    }

    /**
     * Notes before a frame that the view moves its children for a [Motion].
     *
     * Android would otherwise ask for all frames for each child that moves, and the children can be
     * views of the app. It does not for the content of a view that says that it moves slowly, and it
     * forgets that after the frame.
     */
    fun noteMove() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.VANILLA_ICE_CREAM) return
        if (isAsked) view.frameContentVelocity = SLOW
    }

    private companion object {
        /** As many frames as a fade gets on iOS. */
        const val FRAMES_PER_SECOND = 60f

        /** A speed in pixels a second for which Android asks for no more than 60 frames. */
        const val SLOW = 1f
    }
}
