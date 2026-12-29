package com.rork.markdown

import android.graphics.drawable.Drawable

/**
 * The place of an image in a [MarkdownView], to which a [MarkdownImageLoader] gives the picture.
 *
 * The [drawable], the [placeholder] and [showAlternativeText] belong on the main thread, and a call
 * on another thread throws an [IllegalStateException]. The size can be read on any thread. Once the
 * view closed what [MarkdownImageLoader.load] returned, the target ignores what it gets.
 */
public interface MarkdownImageTarget {
    /**
     * The largest width in pixels that the picture can show at.
     *
     * Load the picture at no more than this width and [maxHeight], because more pixels only take
     * memory. Android refuses to draw a very large bitmap in a window. The limit depends on the
     * device and is at least 100 MB, while a photo of 12,000 by 9,000 pixels takes 432 MB. The view
     * drops such a picture, writes a warning into the log and shows the alternative text.
     *
     * Without a size from [MarkdownImageLoader.size], the box takes the shape of the picture. It
     * then gets at most this size, so the picture needs to load only once.
     */
    public val maxWidth: Int

    /** The largest height in pixels that the picture can show at. */
    public val maxHeight: Int

    /**
     * The picture, or `null` as long as there is none.
     *
     * Without a size from [MarkdownImageLoader.size], the box takes the shape of the picture. The
     * picture shows together with its new box, a moment after it is set. One that fills [maxWidth]
     * or [maxHeight] gets a box of that width or height, and a smaller one shows at one dp for each
     * pixel. The document remembers the shape for every image with the same address. A drawable
     * without a size, such as a color, leaves the box as it is.
     *
     * The view draws the picture as large as it fits into the box, and starts and stops an animated
     * one.
     *
     * A `Drawable` has room for one place at a time, so each target needs one of its own. The
     * library that made it can want it back, as Glide does in `onLoadCleared`. Set `null` there.
     *
     * A picture of the view on a canvas without hardware acceleration, such as that of a bitmap,
     * cannot hold a bitmap of `Bitmap.Config.HARDWARE`, as in an `ImageView`.
     */
    public var drawable: Drawable?

    /**
     * What shows in the box while [drawable] is `null`, or `null` for an empty box.
     *
     * It never changes the size of the box, so it can stand for a picture that still loads or for
     * one that failed. When both are set, only the [drawable] shows, once the box has its shape. The
     * view draws both in the same way, and each target needs drawables of its own here too.
     */
    public var placeholder: Drawable?

    /**
     * Shows the alternative text of the image in place of its box, for example when the picture
     * does not load.
     *
     * The document remembers this for every image with the same address until
     * [MarkdownView.retryFailedImages], a view with another loader or a new text without such an
     * image. The view closes what [MarkdownImageLoader.load] returned soon after this call.
     */
    public fun showAlternativeText()
}
