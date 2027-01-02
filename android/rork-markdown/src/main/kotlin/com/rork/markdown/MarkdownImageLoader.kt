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
 * Coil draws an SVG image as large as its place allows, so a badge would also show as wide as the
 * text (Coil 3.7.0, 2026-12-31). This decoder keeps it at its own size, which it tells the view
 * through the density of the bitmap. It needs the artifact `io.coil-kt.coil3:coil-svg`. An app
 * without SVG badges needs neither.
 *
 * ```kotlin
 * @OptIn(ExperimentalCoilApi::class)
 * class OwnSizeSvgDecoder : Decoder.Factory {
 *     private val svgs = SvgDecoder.Factory()
 *
 *     override fun create(
 *         result: SourceFetchResult,
 *         options: Options,
 *         imageLoader: ImageLoader,
 *     ): Decoder? {
 *         val decoder = svgs.create(result, options, imageLoader) ?: return null
 *         val density = options.context.resources.displayMetrics.density
 *         return Decoder {
 *             val svg = Svg.Parser.DEFAULT.parse(result.source.source().peek())
 *             val hasSize = svg.width > 0 && svg.height > 0
 *             val width = if (hasSize) svg.width else svg.viewBox?.width
 *             val height = if (hasSize) svg.height else svg.viewBox?.height
 *             if (width == null || height == null) return@Decoder decoder.decode()
 *             val (maxWidth, maxHeight) = options.size
 *             val size = coil3.size.Size(
 *                 min(maxWidth.pxOrElse { Int.MAX_VALUE }, (width * density).roundToInt()),
 *                 min(maxHeight.pxOrElse { Int.MAX_VALUE }, (height * density).roundToInt()),
 *             )
 *             svgs.create(result, options.copy(size = size), imageLoader)?.decode()?.also {
 *                 val bitmap = (it.image as BitmapImage).bitmap
 *                 bitmap.density = (bitmap.density * bitmap.width / width).roundToInt()
 *             }
 *         }
 *     }
 * }
 *
 * val coil = ImageLoader.Builder(context).components { add(OwnSizeSvgDecoder()) }.build()
 * ```
 *
 * The text decides which images it has, and an app may show text that it did not write. A request
 * tells the server that the text was opened, and the address can carry data to that server. The app
 * chooses which addresses it loads, so load only from servers that you trust.
 *
 * A document keeps the sizes of its images while the loaders of its views are equal. Give the rows
 * of a list the same loader, because the document lays out its images again for each new one.
 *
 * Images in the cells of tables load in the same way, and the columns make room for them. A table can
 * have many more columns than fit on the screen. An image in a hidden column loads once it is no
 * farther from the visible columns than half their width. If its size is not known, the column can
 * then get wider.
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
     * In a table cell, the box of an image that is alone starts as a square of 20 dp, or as high as
     * the letters if they are higher. A badge then shows in its own size up to 16 em wide and 40 dp
     * high, or as high as the letters if they are higher. A larger picture is at most as wide as an
     * equal part of the text for each column, but at least 8 em, and at most twice as high as that.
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
     *   that holds it. In a table cell, it is the largest width that an image can have there.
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
