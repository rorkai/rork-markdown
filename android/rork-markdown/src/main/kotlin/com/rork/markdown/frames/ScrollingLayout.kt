package com.rork.markdown.frames

import com.rork.markdown.InternalMarkdownApi

/**
 * A scrolling layout around a view that is no view itself, such as a list of Jetpack Compose, as one
 * of its texts sees it.
 *
 * All calls come on the main thread. Heights and distances are in pixels.
 *
 * @suppress
 */
@InternalMarkdownApi
public interface ScrollingLayout {
    /** What the texts in one scrolling layout have in common, such as its state. */
    @get:JvmSynthetic
    public val id: Any

    /** Whether the layout showed content before, so that its reader already read something. */
    @get:JvmSynthetic
    public val hasContent: Boolean

    /** Where the layout is, without all the distances that its texts asked for. */
    @get:JvmSynthetic
    public val position: Any

    /**
     * Whether the layout stays exactly where the app sent it when this text gets another height.
     *
     * That is so at the start of the content or of an item. It is also so when the app chose another
     * item than the one of this text. A scroll can still run then, because an animation reaches its
     * place before it ends.
     */
    @get:JvmSynthetic
    public val isAtExactPlace: Boolean

    /**
     * Whether the layout gave the text a place.
     *
     * A list also prepares rows that it does not show yet, and their views can still have the place
     * of an earlier row.
     */
    @get:JvmSynthetic
    public val isPlaced: Boolean

    /** The height of what the layout shows. */
    @get:JvmSynthetic
    public val height: Int

    /** Whether there is content above what the layout shows. */
    @get:JvmSynthetic
    public val canScrollUp: Boolean

    /**
     * Returns where the reader reads from in the window, which is below the padding at the start of
     * the layout.
     *
     * The result is `null` when the layout does not know that or cannot scroll to a line.
     */
    @JvmSynthetic
    public fun readerTop(): Int?

    /**
     * Returns whether the app or the reader moved the layout since it had an earlier [position].
     *
     * A layout that is at its end because the content became shorter did not move.
     */
    @JvmSynthetic
    public fun isMovedFrom(earlier: Any): Boolean

    /**
     * Returns how much of a distance the layout can scroll in its next pass, when the text gets as
     * much higher in the same pass.
     *
     * Down is positive. The result has the sign of the [distance] or is 0.
     */
    @JvmSynthetic
    public fun roomFor(distance: Int): Int

    /** Scrolls by a distance in the next pass, or at once if the layout moves anyway. */
    @JvmSynthetic
    public fun scrollBy(distance: Int)

    /** Scrolls in the next pass until a height of the view of this text is at [readerTop]. */
    @JvmSynthetic
    public fun scrollTo(height: Int)
}
