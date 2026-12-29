package com.rork.markdown

import android.util.Size

/**
 * Loads the images of a [MarkdownView], for example with Coil or Glide.
 *
 * The library loads nothing itself. Without a loader, an image shows its alternative text. With
 * one, the text keeps a box free for each image, and the view draws the picture in it.
 *
 * ```kotlin
 * class CoilImages(
 *     private val context: Context,
 *     private val coil: ImageLoader,
 * ) : MarkdownImageLoader {
 *     override fun size(image: MarkdownImage, maxWidth: Int, lineHeight: Int): Size? =
 *         if (isTrusted(image.source)) null else Size(0, 0)
 *
 *     override fun load(image: MarkdownImage, target: MarkdownImageTarget): AutoCloseable {
 *         val request = ImageRequest.Builder(context)
 *             .data(image.source)
 *             .size(target.maxWidth, target.maxHeight)
 *             .precision(Precision.INEXACT)
 *             .target(
 *                 onStart = { target.placeholder = it?.asDrawable(context.resources) },
 *                 onSuccess = { target.drawable = it.asDrawable(context.resources) },
 *                 onError = { target.showAlternativeText() },
 *             )
 *             .build()
 *         return AutoCloseable(coil.enqueue(request)::dispose)
 *     }
 *
 *     private fun isTrusted(source: String): Boolean {
 *         val uri = Uri.parse(source)
 *         return uri.scheme == "https" && uri.host == "images.example.com"
 *     }
 * }
 *
 * markdownView.imageLoader = CoilImages(context, coil)
 * ```
 *
 * A picture can have fewer pixels than its place. Coil enlarges it then unless the precision is
 * `INEXACT` (Coil 3.3.0, 2026-12-29), and it would show as wide as the text.
 *
 * The text decides which images it has, and an app may show text that it did not write. A request
 * tells the server that the text was opened, and the address can carry data to that server. The app
 * chooses which addresses it loads, so load only from servers that you trust.
 *
 * A document keeps the sizes of its images while the loaders of its views are equal. Give the rows
 * of a list the same loader, because the document lays out its images again for each new one.
 *
 * An image in a table cell shows its alternative text.
 */
public fun interface MarkdownImageLoader {
    /**
     * Returns the size of the box that the text keeps free for an image, in pixels.
     *
     * The box keeps the size that it has here. A picture of another shape is fitted into its
     * middle. A box that is wider than [maxWidth] shrinks to that width in its proportions.
     *
     * The result is `null` when the app does not know the size, for which it needs no code of its
     * own. An image that is alone then gets a box in the shape 3:2, as wide as its line but at most
     * 480 dp wide and 320 dp high. One between words gets a square as high as the letters. Once the
     * picture is there, the box takes its shape. An image that is alone gets at most twice as high
     * as its line is wide, and one between words at most as high as the letters. The text on the
     * screen stays in its place when a box above it changes.
     *
     * An empty size, such as `Size(0, 0)`, stands for an image that the app does not show. Its
     * alternative text shows, and [load] is not called.
     *
     * The call runs on any thread, several times for one image and also at the same time on several
     * threads. While the text only estimates its height, both numbers are estimates too. The text
     * has to wait for the call, so take the size from what is in memory. The call must not wait for
     * the network, for a file or for a lock that the main thread can hold, and it must not use the
     * document or its view. On the main thread, a slow call makes the frame late. On another thread,
     * the text below the image shows later.
     *
     * @param maxWidth The width of the lines that the image is on, inside the list or the quote
     *   that holds it.
     * @param lineHeight The height of the letters around the image, from the top of the highest one
     *   to the bottom of the lowest one. An image between words that is no higher leaves its line as
     *   high as the others.
     */
    public fun size(image: MarkdownImage, maxWidth: Int, lineHeight: Int): Size? = null

    /**
     * Starts to load a picture for an image that comes close to the window.
     *
     * The call runs on the main thread and must not wait for the picture, which goes to the
     * [target] later. A picture that the app has in memory can go there within the call. The next
     * frame then shows it, without an empty box before, unless the box first has to take its shape.
     *
     * The view closes the result on the main thread once the image is far from the window, the view
     * leaves its window or another document takes the place of this one. It does so in a task of its
     * own and never within a call to the [target], because Glide does not allow that. It loads the
     * image again when that comes back. A target gets nothing after that, so a late answer does no
     * harm.
     *
     * Glide takes its pictures back, so its target empties the box when it does. With
     * `centerInside`, it does not enlarge a picture with fewer pixels than its place (Glide 5.0.10,
     * 2026-12-29).
     *
     * ```kotlin
     * val glideTarget = object : CustomTarget<Drawable>(target.maxWidth, target.maxHeight) {
     *     override fun onResourceReady(picture: Drawable, transition: Transition<in Drawable>?) {
     *         target.drawable = picture
     *     }
     *
     *     override fun onLoadStarted(placeholder: Drawable?) {
     *         target.placeholder = placeholder
     *     }
     *
     *     override fun onLoadFailed(errorDrawable: Drawable?) = target.showAlternativeText()
     *
     *     override fun onLoadCleared(placeholder: Drawable?) {
     *         target.drawable = null
     *     }
     * }
     * glide.load(image.source).centerInside().into(glideTarget)
     * return AutoCloseable { glide.clear(glideTarget) }
     * ```
     *
     * @return What ends the work and frees the picture, or `null` when there is nothing to end.
     */
    public fun load(image: MarkdownImage, target: MarkdownImageTarget): AutoCloseable?
}
