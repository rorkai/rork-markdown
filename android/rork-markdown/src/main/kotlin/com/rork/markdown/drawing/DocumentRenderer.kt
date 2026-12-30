package com.rork.markdown.drawing

import android.annotation.TargetApi
import android.graphics.Canvas
import android.graphics.Rect
import android.graphics.RenderNode
import android.os.Build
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
@TargetApi(Build.VERSION_CODES.S)
internal class DocumentRenderer(fonts: FontState, colors: DocumentColors) {
    private val player = DrawingPlayer(fonts, colors)
    private var nodes = HashMap<DocumentPlaces.Fragment.Id, Map<Layer, RenderNode>>()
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
     *   starts at the top left corner of the text. A stretched card stretches its part of that.
     * @return Whether the next frame has to draw what this one left out.
     */
    fun draw(
        document: CoreDocument,
        offsets: CardOffsets,
        stretch: CardStretch?,
        width: Int,
        canvas: Canvas,
        drawHighlight: (Canvas) -> Unit,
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
            draw(places, drawn, offsets, stretch, canvas, drawHighlight) { fragment, layer, target ->
                val layers = nodes.getOrPut(fragment.id) { record(fragment, document, width) }
                layers[layer]?.let(target::drawRenderNode)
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
        drawHighlight: (Canvas) -> Unit,
    ) {
        val places = document.places(heights.top, heights.bottom)
        val fragments = places.fragments
        draw(places, fragments, offsets, null, canvas, drawHighlight) { fragment, layer, target ->
            player.draw(document.drawing(fragment)[layer], target)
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
        canvas: Canvas,
        drawHighlight: (Canvas) -> Unit,
        drawFragment: (DocumentPlaces.Fragment, Layer, Canvas) -> Unit,
    ): Boolean {
        val groups = fragments.groupBy { it.card }
        val stretched = groups.keys.find { it != null && stretch?.holds(it) == true }

        fun drawGroup(card: DocumentPlaces.Card?, layer: Layer, target: Canvas) {
            val untouched = target.save()
            if (card != null) target.translate(-offsets[card].toFloat(), 0f)
            for (fragment in groups.getValue(card)) {
                val top = fragment.top.toFloat()
                target.translate(0f, top)
                drawFragment(fragment, layer, target)
                target.translate(0f, -top)
            }
            target.restoreToCount(untouched)
        }

        fun drawLayer(layer: Layer) {
            player.draw(places.background[layer], canvas)
            for (card in groups.keys) {
                if (card != null && card == stretched) continue
                val outside = canvas.save()
                if (card != null) canvas.clipPath(card.outline)
                drawGroup(card, layer, canvas)
                canvas.restoreToCount(outside)
            }
        }

        drawLayer(Layer.BACKGROUND)
        val outside = canvas.save()
        if (stretched != null) canvas.clipOutRect(stretched.frame)
        drawHighlight(canvas)
        canvas.restoreToCount(outside)
        drawLayer(Layer.CONTENT)
        if (stretched == null || stretch == null) return false
        canvas.save()
        canvas.clipPath(stretched.outline)
        val isMoving =
            drawStretched(stretched, stretch, canvas) { target ->
                drawGroup(stretched, Layer.BACKGROUND, target)
                drawHighlight(target)
                drawGroup(stretched, Layer.CONTENT, target)
            }
        canvas.restoreToCount(outside)
        return isMoving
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
     * Returns the nodes of some fragments that still have their glyphs.
     *
     * Android empties the nodes of a window that no longer shows.
     */
    private fun keepNodes(
        fragments: List<DocumentPlaces.Fragment>,
    ): HashMap<DocumentPlaces.Fragment.Id, Map<Layer, RenderNode>> {
        val kept = HashMap<DocumentPlaces.Fragment.Id, Map<Layer, RenderNode>>()
        for (fragment in fragments) {
            val layers = nodes[fragment.id] ?: continue
            if (layers.values.all(RenderNode::hasDisplayList)) kept[fragment.id] = layers
        }
        return kept
    }

    /** Records the layers of a fragment, apart from a background that draws nothing. */
    private fun record(
        fragment: DocumentPlaces.Fragment,
        document: CoreDocument,
        width: Int,
    ): Map<Layer, RenderNode> {
        val drawing = document.drawing(fragment)
        val layers = Layer.entries.filter { it == Layer.CONTENT || drawing[it].hasRemaining() }
        return layers.associateWith { layer ->
            val node = RenderNode("MarkdownFragment")
            node.clipToBounds = false
            node.setPosition(0, 0, width, fragment.height)
            val recording = node.beginRecording()
            try {
                player.draw(drawing[layer], recording)
            } finally {
                node.endRecording()
            }
            node
        }
    }
}
