package com.rork.markdown.frames

import android.view.animation.AnimationUtils

/**
 * The time that the first layouts of a frame share.
 *
 * A short document has its exact height in its first frame thanks to it. Several documents that
 * appear together share it, so that they do not hold up the frame.
 */
internal object FirstLayoutTime {
    const val NANOSECONDS = 4_000_000L

    /** The time in each frame, which a test sets to 0 to get the same layout on every device. */
    var nanoseconds = NANOSECONDS
    private var frame = 0L
    private var rest = 0L

    /** Runs a layout with the time in nanoseconds that is left, and takes from it what it needs. */
    inline fun <T> use(layout: (Long) -> T): T {
        val now = AnimationUtils.currentAnimationTimeMillis()
        if (now != frame) {
            frame = now
            rest = nanoseconds
        }
        val start = System.nanoTime()
        try {
            return layout(rest)
        } finally {
            rest = maxOf(0, rest - (System.nanoTime() - start))
        }
    }
}
