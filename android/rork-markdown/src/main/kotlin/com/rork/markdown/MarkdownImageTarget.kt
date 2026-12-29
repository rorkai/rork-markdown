package com.rork.markdown

import android.graphics.drawable.Drawable

/**
 * The place of an image in a [MarkdownView], to which a [MarkdownImageLoader] gives the picture.
 *
 * The [drawable] and [showAlternativeText] belong on the main thread, and a call on another thread
 * throws an [IllegalStateException]. The size can be read on any thread. Once the view closed what
 * [MarkdownImageLoader.load] returned, the target ignores what it gets.
 */
public interface MarkdownImageTarget {
    /**
     * The largest width in pixels that the picture can show at.
     *
     * Load the picture at no more than this width and [maxHeight], and it takes no more memory than
     * the part of the screen that it covers. Android refuses to draw a very large bitmap in a
     * window. The limit depends on the device and is at least 100 MB, while a photo of 12,000 by
     * 9,000 pixels takes 432 MB. The view drops such a picture, writes a warning into the log and
     * shows the alternative text.
     */
    public val maxWidth: Int

    /** The largest height in pixels that the picture can show at. */
    public val maxHeight: Int

    /**
     * The picture, or `null` for an empty box.
     *
     * The app can set a placeholder first and replace it later, and it can set its own picture for
     * a failure. The view draws the picture as large as it fits into the box, and starts and stops an
     * animated one.
     *
     * A `Drawable` has room for one place at a time, so each target needs one of its own. The
     * library that made it can want it back, as Glide does in `onLoadCleared`. Set `null` there.
     *
     * A picture of the view on a canvas without hardware acceleration, such as that of a bitmap,
     * cannot hold a bitmap of `Bitmap.Config.HARDWARE`, as in an `ImageView`.
     */
    public var drawable: Drawable?

    /**
     * Shows the alternative text of the image in place of its box, for example when the picture
     * does not load.
     *
     * The document remembers this for every image with the same address until
     * [MarkdownView.retryFailedImages] or a view with another loader. The view also closes what
     * [MarkdownImageLoader.load] returned.
     */
    public fun showAlternativeText()
}
