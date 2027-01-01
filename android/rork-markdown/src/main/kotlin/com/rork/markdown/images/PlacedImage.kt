package com.rork.markdown.images

import android.graphics.Rect
import com.rork.markdown.MarkdownImage
import com.rork.markdown.drawing.DocumentPlaces.Card
import com.rork.markdown.drawing.Heights

/**
 * An image with a box in the text.
 *
 * @property frame The box in pixels from the top left corner of the text, as it lies before the
 *   reader scrolls its card.
 * @property largestWidth The largest width that the box can get in this place, whatever shape the
 *   picture has.
 * @property largestHeight The largest height that it can get.
 * @property card The card of the table that holds the image, which moves and hides it, or `null`.
 */
internal class PlacedImage(
    val id: Id,
    val frame: Rect,
    val largestWidth: Int,
    val largestHeight: Int,
    val shape: Shape,
    val card: Card.Id?,
    val image: MarkdownImage,
) {
    val heights: Heights
        get() = Heights(frame.top, frame.bottom)

    fun with(shape: Shape): PlacedImage =
        PlacedImage(id, frame, largestWidth, largestHeight, shape, card, image)

    /**
     * Names an image while the text grows.
     *
     * @property offset The UTF-16 offset of the image in the source text.
     */
    data class Id(val block: Long, val offset: Int)

    /** Where the shape of the box comes from, in the order of the numbers that the core sends. */
    enum class Shape {
        /** The app gave the size, so the box keeps it. */
        APP,

        /** The latest picture with the same address told it. */
        PICTURE,

        /** No picture told it yet, or the latest one tells another shape. */
        WAITS,
    }
}
