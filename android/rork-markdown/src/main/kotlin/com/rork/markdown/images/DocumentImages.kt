package com.rork.markdown.images

import android.graphics.Canvas
import com.rork.markdown.MarkdownImage
import com.rork.markdown.core.CoreDocument
import com.rork.markdown.drawing.Heights

/**
 * The images of a document near the window, which load and draw.
 *
 * Only images in the window and up to half a window above and below it have a picture, so the memory
 * for them does not grow with the text.
 *
 * @param onChanged Runs when the view has to draw a picture.
 * @param onFailed Runs once an image has to show its alternative text.
 */
internal class DocumentImages(
    private val onChanged: () -> Unit,
    private val onFailed: (MarkdownImage) -> Unit,
) {
    private var images: Map<PlacedImage.Id, LoadedImage> = emptyMap()

    /**
     * The images with a box in some heights of the latest layout, which reach past those that load
     * so that a scroll does not ask the core in every frame.
     */
    private var places: List<PlacedImage> = emptyList()
    private var knownHeights = Heights(0, 0)

    /** The revision of that layout and the window that the images follow. */
    private var revision = NO_REVISION
    private var window = Heights(0, 0)

    /** Whether the reader can see the view. */
    var isVisible = true
        set(value) {
            field = value
            for (image in images.values) image.setVisible(value)
        }

    /**
     * Loads the images that came near the window, first those in it, and lets go of the others.
     *
     * The app can close the document or give the view another one while this runs.
     */
    fun follow(core: CoreDocument, window: Heights) {
        val loader = core.imageLoader ?: return
        val hasSameLayout = core.revision == revision
        if (hasSameLayout && window == this.window) return
        this.window = window
        val near = window.extended(window.size / 2)
        if (!hasSameLayout || !knownHeights.holds(near, core.height)) {
            revision = core.revision
            knownHeights = window.extended(window.size)
            places = core.images(knownHeights.top, knownHeights.bottom)
        }
        val earlier = images
        val added = ArrayList<Pair<PlacedImage, LoadedImage>>()
        images =
            places.filter { it.heights.overlaps(near) }.associate { place ->
                val known = earlier[place.id]?.takeIf { it.moveTo(place) }
                place.id to (known ?: loaded(place).also { added.add(place to it) })
            }
        val kept = images.values.toSet()
        for (image in earlier.values) if (image !in kept) image.close()
        for ((_, image) in added.sortedBy { (place, _) -> !place.heights.overlaps(window) }) {
            if (!image.isClosed) image.load(loader)
        }
    }

    /**
     * Draws the pictures, on a canvas that starts at the top left corner of the text.
     *
     * A bitmap of the view can need text that no frame laid out before. The pictures then move to
     * their boxes in that layout, and those of another size show with the next frame.
     */
    fun draw(core: CoreDocument, canvas: Canvas) {
        if (images.isEmpty()) return
        if (core.revision == revision) {
            for (image in images.values) image.draw(canvas)
            return
        }
        for (place in core.images(0, core.height)) {
            images[place.id]?.takeIf { it.moveTo(place) }?.draw(canvas)
        }
    }

    /** Lets the images load again that failed, although they still have their boxes. */
    fun forgetFailures() {
        images = images.filterValues { !it.hasFailed }
        revision = NO_REVISION
    }

    /** Lets go of all images, and finds them again for the next frame. */
    fun clear() {
        val earlier = images
        images = emptyMap()
        places = emptyList()
        revision = NO_REVISION
        for (image in earlier.values) image.close()
    }

    private fun loaded(place: PlacedImage): LoadedImage =
        LoadedImage(place.image, place.frame, isVisible, onChanged, onFailed)

    private companion object {
        const val NO_REVISION = -1L
    }
}
