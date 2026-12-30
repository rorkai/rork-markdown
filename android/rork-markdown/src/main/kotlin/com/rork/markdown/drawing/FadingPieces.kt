package com.rork.markdown.drawing

import android.annotation.TargetApi
import android.graphics.Canvas
import android.graphics.Rect
import android.graphics.RenderNode
import android.os.Build
import com.rork.markdown.drawing.Drawing.Layer

/**
 * The words and the other pieces of a document that fade in, each with a node of its own.
 *
 * The nodes stay for all frames until the text changes, so a frame only gives each one another
 * opacity.
 */
@TargetApi(Build.VERSION_CODES.S)
internal class FadingPieces {
    /** A piece that starts to fade in at one time. */
    class Piece(val start: Double, val node: RenderNode)

    private class Recorded(val source: Any, val pieces: List<Piece>) {
        /** Whether the nodes still have what was recorded, which Android frees with its window. */
        val isComplete: Boolean
            get() = pieces.all { it.node.hasDisplayList() }
    }

    private val recorded = HashMap<Pair<DocumentPlaces.Fragment.Id?, Layer>, Recorded>()

    /**
     * Returns the pieces of a layer of a fragment, or of the cards for `null`.
     *
     * @param source What draws the layer, which draws it again only for another one.
     * @param rest The start of everything outside the [areas].
     */
    fun of(
        fragment: DocumentPlaces.Fragment.Id?,
        layer: Layer,
        source: Any,
        rest: Double,
        areas: List<FadingParts.Area>,
        draw: (Canvas) -> Unit,
    ): List<Piece> {
        val id = fragment to layer
        val known = recorded[id]?.takeIf { it.source === source && it.isComplete }
        if (known != null) return known.pieces
        val outside = Piece(rest, record(draw) { for (frame in joined(areas)) clipOutRect(frame) })
        val pieces = listOf(outside) + areas.map { area ->
            Piece(area.start, record(draw) { clipRect(area.frame) })
        }
        recorded[id] = Recorded(source, pieces)
        return pieces
    }

    /**
     * Records what a piece draws.
     *
     * The node passes its opacity on to all that it draws. A layer would need a texture of its own for
     * each word in every frame.
     */
    private inline fun record(draw: (Canvas) -> Unit, clip: Canvas.() -> Unit): RenderNode {
        val node = RenderNode("MarkdownFade")
        node.clipToBounds = false
        node.setPosition(0, 0, 1, 1)
        node.setHasOverlappingRendering(false)
        val recording = node.beginRecording()
        try {
            recording.clip()
            draw(recording)
        } finally {
            node.endRecording()
        }
        return node
    }

    /**
     * Returns frames that cover the same as those of the areas, where the neighbors on a line and
     * those of whole lines are one, because every frame that a canvas leaves out takes time.
     */
    private fun joined(areas: List<FadingParts.Area>): List<Rect> {
        val joined = ArrayList<Rect>()
        for (area in areas) {
            val (last, next) = joined.lastOrNull() to area.frame
            val isBeside = last?.top == next.top && last.bottom == next.bottom &&
                last.right >= next.left && next.right >= last.left
            val isBelow = last?.left == next.left && last.right == next.right &&
                last.bottom >= next.top && next.bottom >= last.top
            if (isBeside || isBelow) last?.union(next) else joined.add(Rect(next))
        }
        return joined
    }
}
