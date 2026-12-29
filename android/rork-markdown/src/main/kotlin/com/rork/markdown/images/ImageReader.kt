package com.rork.markdown.images

import android.graphics.Rect
import com.rork.markdown.MarkdownImage
import java.nio.ByteBuffer

/**
 * Reads images from the bytes that `crates/rork-markdown-android/src/images.rs` describes.
 *
 * @param link The destination of the link around the image that was read before these.
 */
internal class ImageReader(bytes: ByteArray, link: String? = null) {
    private val rest = ByteBuffer.wrap(bytes)

    /** The destination of the latest link, which the next images in it share. */
    private var link = link

    /**
     * Returns the images with a box, whose number comes first.
     *
     * @param known The images that the core sent last, which it does not send again.
     */
    fun placedImages(known: Map<PlacedImage.Id, MarkdownImage>): List<PlacedImage> =
        List(rest.getInt()) {
            val id = PlacedImage.Id(rest.getLong(), rest.getInt())
            val frame = Rect(rest.getInt(), rest.getInt(), rest.getInt(), rest.getInt())
            val (largestWidth, largestHeight) = rest.getInt() to rest.getInt()
            val shape = PlacedImage.Shape.entries[rest.get().toInt()]
            PlacedImage(id, frame, largestWidth, largestHeight, shape, image(known[id]))
        }

    /**
     * Returns an image.
     *
     * @param known The image that the core sent last in its place, or `null` without one.
     */
    fun image(known: MarkdownImage?): MarkdownImage {
        val start = rest.get()
        if (start == KNOWN) {
            return checkNotNull(known).also { link = it.linkDestination ?: link }
        }
        val isAlone = start != 0.toByte()
        val source = text().orEmpty()
        val title = text()
        return MarkdownImage(source, text().orEmpty(), title, linkDestination(), isAlone)
    }

    private fun linkDestination(): String? {
        if (rest.getInt(rest.position()) == SAME_LINK) {
            rest.getInt()
            return link
        }
        return text()?.also { link = it }
    }

    private fun text(): String? {
        val length = rest.getInt()
        if (length < 0) return null
        val end = rest.position() + length
        val text = Charsets.UTF_8.decode(rest.duplicate().limit(end) as ByteBuffer).toString()
        rest.position(end)
        return text
    }

    private companion object {
        const val KNOWN: Byte = 2
        const val SAME_LINK = -2
    }
}
