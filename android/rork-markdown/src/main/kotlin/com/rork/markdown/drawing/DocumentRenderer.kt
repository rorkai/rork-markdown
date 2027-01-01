package com.rork.markdown.drawing

import android.graphics.Canvas
import android.graphics.Rect
import android.graphics.RenderNode
import com.rork.markdown.core.CoreDocument
import com.rork.markdown.drawing.Drawing.Layer
import com.rork.markdown.text.FontState

/**
 * Draws the part of a document near the window with render nodes for each of its fragments.
 *
 * A node keeps the glyphs of its fragment, so a frame records only the fragments that are new. A
 * color behind the glyphs has a node of its own, because selected text shows in front of it. While
 * a text grows, those are the ones at its end. The nodes reach one window further up and down than
 * the window itself, and a scroll records nothing until it comes within half a window of their end.
 */
internal class DocumentRenderer(fonts: FontState, private val colors: DocumentColors) {
    /** What draws the layers of a fragment, on a canvas that starts at its top left corner. */
    private interface Layers {
        /** Whether the background can draw something. */
        val hasBackground: Boolean

        fun draw(layer: Layer, canvas: Canvas)
    }

    /**
     * The recorded layers of a fragment, without a node for a background that draws nothing.
     *
     * @property isWhole Whether they have everything, also the formulas.
     */
    private class Nodes(
        private val background: RenderNode?,
        private val content: RenderNode,
        val isWhole: Boolean,
    ) : Layers {
        override val hasBackground: Boolean
            get() = background != null

        /** Whether the nodes have all of the fragment, and still do. */
        val isComplete: Boolean
            get() = isWhole && content.hasDisplayList() && background?.hasDisplayList() != false

        override fun draw(layer: Layer, canvas: Canvas) {
            val node = if (layer == Layer.BACKGROUND) background else content
            if (node != null) canvas.drawRenderNode(node)
        }
    }

    val player = DrawingPlayer(fonts, colors)
    private var nodes = HashMap<DocumentPlaces.Fragment.Id, Nodes>()
    private var window = Heights(0, 0)

    /** The heights whose fragments have nodes once the view drew. */
    var recorded = Heights(0, 0)
        private set

    /** The window of the latest drawing if it stretched a card, which it drew only for that window. */
    private var stretchedWindow: Heights? = null

    /**
     * The number of fragments with nodes, which hold most of the memory that the view needs for its
     * drawing.
     */
    val nodeCount: Int
        get() = nodes.size

    /** Whether the latest drawing left out formulas, whose font was not open yet. */
    val lacksFormulas: Boolean
        get() = nodes.values.any { !it.isWhole }

    /**
     * Follows the window to other heights of a text.
     *
     * The window covers more of a text that is drawn smaller. Once the text has its size again, most
     * of the nodes from then are too many.
     *
     * @return Whether the view has to draw again, because fragments near the window have no nodes
     *   or because the text is so far away that it needs none.
     */
    fun follow(window: Heights, textHeight: Int): Boolean {
        this.window = window
        val text = Heights(0, textHeight)
        val next = window.extended(window.size)
        val isRecorded =
            if (next.overlaps(text)) {
                recorded.size / 2 <= next.size &&
                    recorded.holds(window.extended(window.size / 2), textHeight)
            } else {
                !recorded.overlaps(text)
            }
        if (!isRecorded) recorded = next
        return !isRecorded || (stretchedWindow ?: window) != window
    }

    /**
     * Draws the text near the window, which is laid out at a width in pixels.
     *
     * When nothing on the screen has a node yet, such as in the first frame, this records only what
     * the screen shows, so that the frame is not late.
     *
     * @param drawHighlight Draws what lies between the backgrounds and the glyphs, on a canvas that
     *   starts at the top left corner of the text, or `null` when there is nothing. A stretched card
     *   stretches its part of that.
     * @param drawImages Draws the pictures on a card, on a canvas that starts at the top left corner
     *   of the text and moves with the card.
     * @param fades How much of the new content shows, or `null` when all of it does.
     * @return Whether the next frame has to draw what this one left out.
     */
    fun draw(
        document: CoreDocument,
        offsets: CardOffsets,
        stretch: CardStretch?,
        fades: FadingFrame?,
        width: Int,
        canvas: Canvas,
        drawHighlight: ((Canvas) -> Unit)?,
        drawImages: (DocumentPlaces.Card, Canvas) -> Unit,
    ): Boolean {
        val places = document.places(recorded.top, recorded.bottom)
        val fragments = places.fragments
        nodes = keepNodes(fragments)
        val shown = HashSet<DocumentPlaces.Fragment.Id>()
        document.places(window.top, window.bottom).fragments.mapTo(shown) { it.id }
        val isNew = shown.isNotEmpty() && shown.none(nodes::containsKey)
        val drawn =
            if (isNew) {
                fragments.filter { it.id in shown || it.id in nodes }
            } else {
                fragments
            }
        stretchedWindow = null
        val isMoving =
            draw(
                places,
                drawn,
                offsets,
                stretch,
                fades,
                canvas,
                drawHighlight,
                drawImages,
            ) { fragment ->
                nodes.getOrPut(fragment.id) { record(fragment, document, width) }
            }
        return isMoving || drawn.size < fragments.size
    }

    /**
     * Draws the glyphs in some heights of the text themselves, for a canvas without hardware
     * acceleration, such as that of a bitmap, which cannot draw render nodes.
     *
     * The heights can be those of a whole long text, so this asks the core for each fragment twice
     * and keeps none.
     */
    fun drawGlyphs(
        document: CoreDocument,
        offsets: CardOffsets,
        heights: Heights,
        canvas: Canvas,
        drawHighlight: ((Canvas) -> Unit)?,
        drawImages: (DocumentPlaces.Card, Canvas) -> Unit,
    ) {
        val places = document.places(heights.top, heights.bottom)
        val fragments = places.fragments
        draw(
            places,
            fragments,
            offsets,
            null,
            null,
            canvas,
            drawHighlight,
            drawImages,
        ) { fragment ->
            object : Layers {
                override val hasBackground = true

                override fun draw(layer: Layer, canvas: Canvas) {
                    player.draw(document.drawing(fragment), layer, canvas)
                }
            }
        }
    }

    /**
     * Draws some of the fragments at their places, and all that lies behind them.
     *
     * Those on a card move with its offset, and nothing of them shows outside it.
     *
     * @return Whether the next frame stretches a card in another way.
     */
    private fun draw(
        places: DocumentPlaces,
        fragments: List<DocumentPlaces.Fragment>,
        offsets: CardOffsets,
        stretch: CardStretch?,
        fades: FadingFrame?,
        canvas: Canvas,
        drawHighlight: ((Canvas) -> Unit)?,
        drawImages: (DocumentPlaces.Card, Canvas) -> Unit,
        layersOf: (DocumentPlaces.Fragment) -> Layers,
    ): Boolean {
        val groups = fragments.groupBy({ it.card }) { it to layersOf(it) }
        val stretched = groups.keys.find { it != null && stretch?.holds(it) == true }

        fun drawGroup(card: DocumentPlaces.Card?, layer: Layer, target: Canvas) {
            val left = if (card == null) 0f else -offsets[card].toFloat()
            for ((fragment, layers) in groups.getValue(card)) {
                if (layer == Layer.BACKGROUND && !layers.hasBackground) continue
                val top = fragment.top.toFloat()
                target.translate(left, top)
                if (fades == null) {
                    layers.draw(layer, target)
                } else {
                    fades.draw(fragment, layer, layers, target) { layers.draw(layer, it) }
                }
                target.translate(-left, -top)
            }
            if (layer == Layer.CONTENT && card != null) {
                target.translate(left, 0f)
                drawImages(card, target)
                target.translate(-left, 0f)
            }
        }

        fun drawLayer(layer: Layer) {
            if (layer == Layer.CONTENT || hasBackground(places.background)) {
                if (fades == null) {
                    player.draw(places.background, layer, canvas)
                } else {
                    fades.drawCards(layer, player, canvas) {
                        player.draw(places.background, layer, it)
                    }
                }
            }
            for ((card, group) in groups) {
                val isEmpty = layer == Layer.BACKGROUND && group.none { it.second.hasBackground }
                when {
                    isEmpty -> continue
                    card == null -> drawGroup(null, layer, canvas)
                    card != stretched -> canvas.withClip(card) { drawGroup(card, layer, canvas) }
                }
            }
        }

        drawLayer(Layer.BACKGROUND)
        if (stretched == null || stretch == null) {
            drawContent(canvas, drawHighlight) { drawLayer(Layer.CONTENT) }
            return false
        }
        val drawOutside = drawHighlight?.let { draw ->
            { target: Canvas ->
                val outside = target.save()
                target.clipOutRect(stretched.frame)
                draw(target)
                target.restoreToCount(outside)
            }
        }
        drawContent(canvas, drawOutside) { drawLayer(Layer.CONTENT) }
        return canvas.withClip(stretched) {
            drawStretched(stretched, stretch, canvas) { target ->
                drawGroup(stretched, Layer.BACKGROUND, target)
                drawContent(target, drawHighlight) { drawGroup(stretched, Layer.CONTENT, target) }
            }
        }
    }

    /** Draws the highlight below some glyphs, or over them when they have outlines. */
    private inline fun drawContent(
        canvas: Canvas,
        noinline drawHighlight: ((Canvas) -> Unit)?,
        drawGlyphs: () -> Unit,
    ) {
        if (!player.outlinesText) drawHighlight?.invoke(canvas)
        drawGlyphs()
        if (player.outlinesText && drawHighlight != null) {
            TextOutlines.drawHighlight(colors.isLight(ColorRole.TEXT), canvas, drawHighlight)
        }
    }

    /** Returns whether there is something below the glyphs of a drawing. */
    private fun hasBackground(drawing: Drawing): Boolean =
        drawing.hasBackground || player.outlinesText

    /** Draws only what lies inside a card. */
    private inline fun <T> Canvas.withClip(card: DocumentPlaces.Card, draw: () -> T): T {
        val outside = save()
        clipPath(card.outline)
        return draw().also { restoreToCount(outside) }
    }

    /**
     * Draws what the window shows of a stretched card.
     *
     * Android stretches a bitmap of the node, which would be too large for the whole of a long table.
     *
     * @return Whether the next frame stretches it in another way.
     */
    private fun drawStretched(
        card: DocumentPlaces.Card,
        stretch: CardStretch,
        canvas: Canvas,
        drawContent: (Canvas) -> Unit,
    ): Boolean {
        stretchedWindow = window
        val frame = Rect().also(card.frame::roundOut)
        if (!frame.intersect(frame.left, window.top, frame.right, window.bottom)) return false
        val node = RenderNode("MarkdownCard")
        node.setPosition(frame)
        val recording = node.beginRecording()
        val isMoving =
            try {
                val untouched = recording.save()
                recording.translate(-frame.left.toFloat(), -frame.top.toFloat())
                drawContent(recording)
                recording.restoreToCount(untouched)
                stretch.draw(recording)
            } finally {
                node.endRecording()
            }
        canvas.drawRenderNode(node)
        return isMoving
    }

    /**
     * Returns the nodes of some fragments that have all of their glyphs.
     *
     * Android empties the nodes of a window that no longer shows.
     */
    private fun keepNodes(
        fragments: List<DocumentPlaces.Fragment>,
    ): HashMap<DocumentPlaces.Fragment.Id, Nodes> {
        val kept = HashMap<DocumentPlaces.Fragment.Id, Nodes>()
        for (fragment in fragments) {
            val layers = nodes[fragment.id] ?: continue
            if (layers.isComplete) kept[fragment.id] = layers
        }
        return kept
    }

    private fun record(
        fragment: DocumentPlaces.Fragment,
        document: CoreDocument,
        width: Int,
    ): Nodes {
        val drawing = document.drawing(fragment)
        var isWhole = true
        fun record(layer: Layer): RenderNode {
            val node = RenderNode("MarkdownFragment")
            node.clipToBounds = false
            node.setPosition(0, 0, width, fragment.height)
            val recording = node.beginRecording()
            try {
                if (!player.draw(drawing, layer, recording)) isWhole = false
            } finally {
                node.endRecording()
            }
            return node
        }
        val background = if (hasBackground(drawing)) record(Layer.BACKGROUND) else null
        val content = record(Layer.CONTENT)
        return Nodes(background, content, isWhole)
    }
}
