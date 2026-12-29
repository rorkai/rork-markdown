package com.rork.markdown.images

import android.graphics.Rect
import com.rork.markdown.MarkdownImage
import com.rork.markdown.drawing.Heights

/**
 * An image with a box in the text.
 *
 * @property frame The box in pixels from the top left corner of the text.
 */
internal class PlacedImage(val id: Id, val frame: Rect, val image: MarkdownImage) {
    val heights: Heights
        get() = Heights(frame.top, frame.bottom)

    /**
     * Names an image while the text grows.
     *
     * @property offset The UTF-16 offset of the image in the source text.
     */
    data class Id(val block: Long, val offset: Int)
}
