package com.rork.markdown.frames

import android.view.View
import com.rork.markdown.InternalMarkdownApi

/**
 * The content of a [ScrollingLayout], which all texts in that layout share.
 *
 * All calls come on the main thread. Heights and distances are in pixels.
 */
@InternalMarkdownApi
public interface ScrolledLayout {
    /** The view that draws the content, or `null` without any. */
    @get:JvmSynthetic
    public val view: View?

    /** The width of the layout. */
    @get:JvmSynthetic
    public val width: Int

    /** The height of what the reader sees, without the padding. */
    @get:JvmSynthetic
    public val height: Int

    /** The padding above the first line. */
    @get:JvmSynthetic
    public val topPadding: Int

    /** The padding below the last line. */
    @get:JvmSynthetic
    public val bottomPadding: Int

    /**
     * How far the end is below what the reader sees.
     *
     * A list lays out only the items on the screen. The distance then goes to the end of the last one
     * of them.
     */
    @get:JvmSynthetic
    public val distanceToEnd: Int

    /** Whether nothing is below the [distanceToEnd]. */
    @get:JvmSynthetic
    public val isDistanceExact: Boolean

    /** Whether all of the content fits into the layout. */
    @get:JvmSynthetic
    public val fits: Boolean

    /** The number of items in a list, or `null` in another layout. */
    @get:JvmSynthetic
    public val itemCount: Int?

    /** Whether the layout always lays out all of its content. */
    @get:JvmSynthetic
    public val isWhole: Boolean

    /** Whether a finger scrolls the content or rests after it did. */
    @get:JvmSynthetic
    public val isDragged: Boolean

    /** What follows the end of the content, or `null` until a text in it needs that. */
    @get:JvmSynthetic
    @set:JvmSynthetic
    public var follower: Follower?

    /** Scrolls down by a distance in the frame that is drawn next. */
    @JvmSynthetic
    public fun scrollBy(distance: Int)

    /** Notes where the content is, for the next [scrolledDistance]. */
    @JvmSynthetic
    public fun notePlace()

    /**
     * Returns how far the content scrolled down since the latest [notePlace], apart from what its
     * texts asked for.
     *
     * If nothing is left of what the reader saw, the result has only the right sign.
     */
    @JvmSynthetic
    public fun scrolledDistance(): Int

    /** Something that takes the content to its end. */
    @InternalMarkdownApi
    public interface Follower {
        /**
         * Whether the follower takes a reader at the end to a new one, or holds them where they are.
         *
         * Otherwise the layout does with its end what it does without a follower.
         */
        @get:JvmSynthetic
        public val decidesAtEnd: Boolean

        /** Notes that the finger that scrolled the content has lifted. */
        @JvmSynthetic
        public fun onDragEnd()
    }
}
