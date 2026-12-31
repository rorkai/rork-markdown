package com.rork.markdown.frames

import com.rork.markdown.core.CoreLibrary
import com.rork.markdown.core.CoreObject
import java.lang.ref.Reference

/**
 * Something that can start, pause or end the following, in the order in which the core counts it.
 *
 * `docs/TextEngine.md` lists the rules.
 */
internal enum class ScrollEvent {
    TOUCHED,
    LET_GO,

    /** The reader or the app scrolled. */
    SCROLLED,

    /** The view moved on by itself, as in a fling, or in a scroll that the app animates. */
    FLUNG,

    /** A text grew, or a new row shows a text that is still open. */
    TEXT_GREW,
    TEXT_FINISHED,

    /** The reader selected text, or a screen reader reads a line. */
    TEXT_SELECTED,
    SELECTION_ENDED,
    DOCUMENT_REPLACED,
    RESIZED,
}

/**
 * Decides whether the reader of a scrolling view follows its end, and how far the view scrolls in a
 * frame.
 *
 * The core does this for every platform. All distances are in pixels.
 */
internal class EndFollower(density: Float) {
    private val follower =
        CoreObject(this, CoreLibrary.endFollowerCreate(density), CoreLibrary::endFollowerFree)

    /** Whether the content still moves. */
    val needsFrame: Boolean
        get() = call(CoreLibrary::endFollowerNeedsFrame)

    /** Whether the reader follows the end, so that they are there again in another view. */
    val followsEnd: Boolean
        get() = call(CoreLibrary::endFollowerFollowsEnd)

    /** Whether the content glides to the end or goes there at once. */
    var glides = true
        set(value) {
            if (value == field) return
            field = value
            call { CoreLibrary.endFollowerSetGlides(it, value) }
        }

    /** Takes the reader to the end in the next step, because they followed it in another view. */
    fun returnToEnd() {
        call(CoreLibrary::endFollowerReturnToEnd)
    }

    /**
     * Notes what happened in the scrolling view.
     *
     * @param distance How far the view scrolled down, for [ScrollEvent.SCROLLED] and
     *   [ScrollEvent.FLUNG].
     */
    fun handle(event: ScrollEvent, distance: Int = 0) {
        call { CoreLibrary.endFollowerHandle(it, event.ordinal, distance) }
    }

    /**
     * Returns how far the view scrolls down in this frame.
     *
     * @param distance How far the end of the content is below what the view shows.
     * @param isExact Whether nothing is below that end.
     * @param height The height of what the view shows.
     * @param seconds The time since the latest step.
     */
    fun step(distance: Int, isExact: Boolean, height: Int, seconds: Float): Int = call {
        CoreLibrary.endFollowerStep(it, distance, isExact, height, seconds)
    }

    private inline fun <T> call(work: (Long) -> T): T {
        try {
            return work(follower.requireAddress())
        } finally {
            Reference.reachabilityFence(this)
        }
    }
}
