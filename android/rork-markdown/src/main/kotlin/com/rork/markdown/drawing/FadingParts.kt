package com.rork.markdown.drawing

import android.graphics.Rect
import com.rork.markdown.images.PlacedImage
import java.nio.ByteBuffer

/**
 * The parts of a document that fade in, with the times at which they start.
 *
 * Each time is in seconds, and that of what shows already lies before every other one.
 * `Document::fades` in `crates/rork-markdown-android/src/document/fades.rs` describes the bytes.
 */
internal class FadingParts(bytes: ByteArray) {
    /** A card and the rules of quotes beside it, which are all that these heights show behind text. */
    class Card(val heights: Heights, val start: Double)

    /**
     * What a fragment draws.
     *
     * @property rest The start of everything outside the [areas], which start later.
     */
    class Drawing(val rest: Double, val areas: List<Area>)

    /** A part of a fragment, whose [frame] can reach past it. */
    class Area(val frame: Rect, val start: Double)

    private val rest = ByteBuffer.wrap(bytes)

    /** The time at which everything has faded in. */
    val end: Double = rest.getDouble()

    /**
     * The cards of tables and code and the views of the app by the ids of their blocks. What lies on
     * one fades with it too.
     */
    val cards: Map<Long, Card> = map { rest.getLong() to Card(heights(), rest.getDouble()) }

    val drawings: Map<DocumentPlaces.Fragment.Id, Drawing> = map {
        val id = DocumentPlaces.Fragment.Id(rest.getLong(), rest.getInt())
        val outside = rest.getDouble()
        id to Drawing(outside, List(rest.getInt()) { Area(frame(), rest.getDouble()) })
    }

    /** The starts of the images. */
    val images: Map<PlacedImage.Id, Double> = map {
        PlacedImage.Id(rest.getLong(), rest.getInt()) to rest.getDouble()
    }

    private fun heights() = Heights(rest.getInt(), rest.getInt())

    private fun frame() = Rect(rest.getInt(), rest.getInt(), rest.getInt(), rest.getInt())

    /** Reads some things, whose number comes first. */
    private inline fun <K, V> map(read: () -> Pair<K, V>): Map<K, V> =
        buildMap { repeat(rest.getInt()) { read().let { (key, value) -> put(key, value) } } }

    companion object {
        /** The start of what does not fade in. */
        const val SHOWS_ALREADY = Double.NEGATIVE_INFINITY
    }
}
