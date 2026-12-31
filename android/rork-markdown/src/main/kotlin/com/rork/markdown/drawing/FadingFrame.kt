package com.rork.markdown.drawing

import android.graphics.Canvas
import android.graphics.Rect
import android.view.animation.PathInterpolator
import com.rork.markdown.drawing.Drawing.Layer
import com.rork.markdown.images.PlacedImage

/**
 * How much of the fading [parts] of a document shows in one frame.
 *
 * @param pieces What the frames before recorded of the same parts.
 * @param now The time of the frame in seconds.
 */
internal class FadingFrame(
    private val parts: FadingParts,
    private val pieces: FadingPieces,
    private val now: Double,
) {
    /** Returns the opacity of the card of a block or of its view of the app, from 0 to 1. */
    fun opacityOfCard(block: Long): Float = parts.cards[block]?.let { opacity(it.start) } ?: 1f

    /** Returns the opacity of an image, from 0 to 1. */
    fun opacityOf(image: PlacedImage.Id): Float = parts.images[image]?.let(::opacity) ?: 1f

    /**
     * Draws a layer of all cards, each at its opacity, on a canvas that starts at the top left of the
     * text.
     *
     * @param source What draws the layer. Another one draws something else.
     */
    fun drawCards(layer: Layer, source: Any, canvas: Canvas, draw: (Canvas) -> Unit) {
        if (parts.cards.isEmpty()) return draw(canvas)
        val areas = parts.cards.values.map {
            FadingParts.Area(Rect(-FAR, it.heights.top, FAR, it.heights.bottom), it.start)
        }
        canvas.draw(pieces.of(null, layer, source, FadingParts.SHOWS_ALREADY, areas, draw), 1f)
    }

    /**
     * Draws a layer of a fragment with each word at its opacity, on a canvas that starts at the top
     * left corner of the fragment.
     *
     * A row of a table or code fades in with its card. A wide formula has a time of its own.
     *
     * @param source What draws the layer. Another one draws something else.
     */
    fun draw(
        fragment: DocumentPlaces.Fragment,
        layer: Layer,
        source: Any,
        canvas: Canvas,
        draw: (Canvas) -> Unit,
    ) {
        val block = fragment.card?.id?.takeIf { it.formula < 0 }?.block
        val card = block?.let(::opacityOfCard) ?: 1f
        val drawing = parts.drawings[fragment.id]
        if (drawing == null && card == 1f) return draw(canvas)
        val rest = drawing?.rest ?: FadingParts.SHOWS_ALREADY
        val areas = drawing?.areas.orEmpty()
        canvas.draw(pieces.of(fragment.id, layer, source, rest, areas, draw), card)
    }

    private fun Canvas.draw(pieces: List<FadingPieces.Piece>, card: Float) {
        for (piece in pieces) {
            val opacity = card * opacity(piece.start)
            if (opacity == 0f) continue
            piece.node.alpha = opacity
            drawRenderNode(piece.node)
        }
    }

    private fun opacity(start: Double): Float {
        val progress = ((now - start) / DURATION).coerceIn(0.0, 1.0)
        return EASE_OUT.getInterpolation(progress.toFloat())
    }

    private companion object {
        /** The time in seconds that a word takes, which is `FADE_DURATION` in the core. */
        const val DURATION = 0.25

        /** A distance past everything that a text draws. */
        const val FAR = 1_000_000

        val EASE_OUT = PathInterpolator(0f, 0f, 0.58f, 1f)
    }
}
