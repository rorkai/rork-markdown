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
    var link = link
        private set

    /** Returns the images with a box, whose number comes first. */
    fun placedImages(): List<PlacedImage> =
        List(rest.getInt()) {
            val id = PlacedImage.Id(rest.getLong(), rest.getInt())
            val frame = Rect(rest.getInt(), rest.getInt(), rest.getInt(), rest.getInt())
            PlacedImage(id, frame, image())
        }

    fun image(): MarkdownImage {
        val isAlone = rest.get() != 0.toByte()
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
        const val SAME_LINK = -2
    }
}
