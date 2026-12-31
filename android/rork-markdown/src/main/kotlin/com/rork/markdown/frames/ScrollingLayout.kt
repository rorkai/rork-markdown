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

    /**
     * What the layout shows, whose end a reader can follow.
     *
     * The result is `null` before the text has a place, and for a layout that cannot scroll to it.
     */
    @get:JvmSynthetic
    public val content: ScrolledLayout?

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

    /**
     * Whether the layout still shows the text after its latest scroll.
     *
     * A list can let go of a text later than it scrolls the item off the screen.
     */
    @get:JvmSynthetic
    public val isShown: Boolean

    /**
     * How far the layout has scrolled down since it gave the text its place.
     *
     * The text moves up by that distance in the next pass. What the texts asked for does not count,
     * because their new heights come in the same pass.
     */
    @get:JvmSynthetic
    public val pendingScroll: Int

    /** The height of what the layout shows. */
    @get:JvmSynthetic
    public val height: Int

    /**
     * Whether the layout keeps the lower edge of a text that gets another height, as a list does that
     * starts at its bottom. Any other layout keeps the upper edge.
     */
    @get:JvmSynthetic
    public val keepsLowerEdge: Boolean

    /**
     * Whether the layout is at the edge of its content where it starts.
     *
     * It stays there by itself, so a reader at the start of a list from its bottom follows new text.
     */
    @get:JvmSynthetic
    public val isAtStart: Boolean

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

    /**
     * Scrolls in the next pass until a height of the view of this text is at [readerTop].
     *
     * @param viewHeight The height that the view gets in that pass.
     */
    @JvmSynthetic
    public fun scrollTo(height: Int, viewHeight: Int)

    /**
     * Returns the height that keeps the view in the layout at a new width until that scrolls to the
     * line of the reader, or 0 when it stays there anyway.
     *
     * The layout first shows the offset that it had at the earlier width. If the text is so much
     * shorter now that it ends before that, a list would drop the view before its first frame.
     *
     * @param start How far below [readerTop] the view starts at the earlier width.
     * @param viewHeight The height of the view at the earlier width.
     */
    @JvmSynthetic
    public fun heightToKeep(start: Int, viewHeight: Int): Int
}
