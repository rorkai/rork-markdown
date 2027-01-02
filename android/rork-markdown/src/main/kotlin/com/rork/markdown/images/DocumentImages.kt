package com.rork.markdown.images

import android.graphics.Rect
import com.rork.markdown.core.CoreDocument
import com.rork.markdown.drawing.CardOffsets
import com.rork.markdown.drawing.DocumentPlaces.Card
import com.rork.markdown.drawing.Heights

/**
 * The images of a document near the window, which load and draw.
 *
 * Only images in the window and up to half a window above and below it have a picture, so the memory
 * for them does not grow with the text. A table can have any number of columns, so the same holds
 * for its card, with half its width on each side.
 *
 * @param events What the images tell the view.
 */
internal class DocumentImages(private val events: LoadedImage.Events) {
    private var images: Map<PlacedImage.Id, LoadedImage> = emptyMap()

    /**
     * The images with a box in some heights of the latest layout, which reach past those that load
     * so that a scroll does not ask the core in every frame.
     */
    var places: List<PlacedImage> = emptyList()
        private set

    /** The cards in these heights if an image lies on one. */
    private var cards: List<Card> = emptyList()

    private var knownHeights = Heights(0, 0)

    /** The revision of that layout, the window and the columns of the cards that the images follow. */
    private var revision = NO_REVISION
    private var window = Heights(0, 0)
    private var columns: Map<Card.Id, Columns> = emptyMap()

    /** What the reader sees of the content of a card, in pixels from the left edge of the text. */
    private data class Columns(val left: Int, val right: Int) {
        val width: Int
            get() = right - left

        fun extended(distance: Int): Columns = Columns(left - distance, right + distance)

        fun overlaps(place: PlacedImage): Boolean =
            place.frame.left < right && place.frame.right > left
    }

    /** Whether the reader can see the view. */
    var isVisible = true
        set(value) {
            field = value
            for (image in images.values) image.setVisible(value)
        }

    /**
     * Loads the images that came near what the reader sees, first those in it, and lets go of the
     * others.
     *
     * The app can close the document or give the view another one while this runs.
     *
     * @param offsets How far the reader scrolled the cards.
     */
    fun follow(core: CoreDocument, window: Heights, offsets: CardOffsets) {
        val loader = core.imageLoader ?: return
        val hasSameLayout = core.revision == revision
        if (hasSameLayout && window == this.window && columns == columns(offsets)) return
        this.window = window
        val near = window.extended(window.size / 2)
        if (!hasSameLayout || !knownHeights.holds(near, core.height)) {
            revision = core.revision
            knownHeights = window.extended(window.size)
            places = core.images(knownHeights.top, knownHeights.bottom)
            val hasCard = places.any { it.card != null }
            val (top, bottom) = knownHeights
            cards = if (hasCard) core.places(top, bottom).cards else emptyList()
        }
        columns = columns(offsets)
        val nearColumns = columns.mapValues { (_, shown) -> shown.extended(shown.width / 2) }
        val earlier = images
        val added = ArrayList<Pair<PlacedImage, LoadedImage>>()
        images =
            places.filter { it.overlaps(near, nearColumns) }.associate { place ->
                val known = earlier[place.id]?.takeIf { it.moveTo(place) }
                val image = known ?: LoadedImage(place, isVisible, events)
                if (known == null) added.add(place to image)
                place.id to image
            }
        val replaced =
            added.mapNotNull { (place, image) -> earlier[place.id]?.takeIf(image::follows) }
        val kept = (images.values + replaced).toSet()
        for (image in earlier.values) if (image !in kept) image.close()
        if (!hasSameLayout) for (image in images.values) image.followShape()
        for ((_, image) in added.sortedBy { (place, _) -> !place.overlaps(window, columns) }) {
            if (!image.isClosed) image.load(loader)
        }
    }

    private fun columns(offsets: CardOffsets): Map<Card.Id, Columns> =
        cards.associate { card ->
            val frame = Rect().also(card.frame::roundOut)
            val offset = offsets[card]
            card.id to Columns(frame.left + offset, frame.right + offset)
        }

    private fun PlacedImage.overlaps(heights: Heights, columns: Map<Card.Id, Columns>): Boolean =
        this.heights.overlaps(heights) &&
            (card == null || columns[card]?.overlaps(this) == true)

    /**
     * Returns the images to draw on each card, and below `null` those that lie on none.
     *
     * A bitmap of the view can need text that no frame laid out before. The pictures then move to
     * their boxes in that layout, and those of another size show with the next frame.
     */
    fun byCard(core: CoreDocument): Map<Card.Id?, List<LoadedImage>> {
        if (images.isEmpty()) return emptyMap()
        if (core.revision == revision) return images.values.groupBy { it.place.card }
        val moved =
            core.images(0, core.height).mapNotNull { place ->
                images[place.id]?.takeIf { it.moveTo(place) }
            }
        return moved.groupBy { it.place.card }
    }

    /**
     * Prepares the images for a new text, which can have some of them again.
     *
     * The core forgets the pictures that a text no longer has. If the next text has them again
     * before a frame, their pictures are still here. One that failed then has to load again.
     */
    fun startOver() {
        forgetFailures()
        for (image in images.values) image.startOver()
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
        cards = emptyList()
        revision = NO_REVISION
        for (image in earlier.values) image.close()
    }

    private companion object {
        const val NO_REVISION = -1L
    }
}
