package com.rork.markdown.drawing

import android.annotation.TargetApi
import android.graphics.Canvas
import android.graphics.RenderNode
import android.os.Build
import com.rork.markdown.core.CoreDocument
import com.rork.markdown.text.FontState
import java.nio.ByteBuffer

/**
 * Where the fragments in some heights of a document lie, and what it draws behind them.
 *
 * `Document::places` in `crates/rork-markdown-android/src/document.rs` describes the bytes.
 */
internal class DocumentPlaces(bytes: ByteArray) {
    /** A part of the text that draws on its own, with its place in pixels. */
    class Fragment(val serial: Long, val top: Int, val height: Int) {
        val heights: Heights
            get() = Heights(top, top + height)
    }

    /** The fragments from top to bottom. */
    val fragments: List<Fragment>

    /** The cards of code and the rules of quotes beside them, as [DrawingPlayer] reads them. */
    val background: ByteBuffer
        get() = rest.duplicate()

    private val rest: ByteBuffer = ByteBuffer.wrap(bytes)

    init {
        fragments = List(rest.getInt()) { Fragment(rest.getLong(), rest.getInt(), rest.getInt()) }
    }
}

/**
 * Draws the part of a document near the window with one render node for each of its fragments.
 *
 * A node keeps the glyphs of its fragment, so a frame records only the fragments that are new. While
 * a text grows, those are the ones at its end. The nodes reach one window further up and down than
 * the window itself, and a scroll records nothing until it comes within half a window of their end.
 */
@TargetApi(Build.VERSION_CODES.S)
internal class DocumentRenderer(fonts: FontState, colors: DocumentColors) {
    private val player = DrawingPlayer(fonts, colors)
    private var nodes = HashMap<Long, RenderNode>()
    private var window = Heights(0, 0)

    /** The heights whose fragments have nodes once the view drew. */
    private var recorded = Heights(0, 0)

    /** The number of nodes, which hold most of the memory that the view needs for its drawing. */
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
        return !isRecorded
    }

    /**
     * Draws the text near the window, which is laid out at a width in pixels.
     *
     * When nothing on the screen has a node yet, such as in the first frame, this records only what
     * the screen shows, so that the frame is not late.
     *
     * @return Whether the next frame has to draw what this one left out.
     */
    fun draw(document: CoreDocument, width: Int, canvas: Canvas): Boolean {
        val places = document.places(recorded.top, recorded.bottom)
        val fragments = places.fragments
        nodes = keepNodes(fragments)
        val shown = HashSet<Long>()
        document.places(window.top, window.bottom).fragments.mapTo(shown) { it.serial }
        val isNew = shown.isNotEmpty() && shown.none(nodes::containsKey)
        val drawn =
            if (isNew) {
                fragments.filter { it.serial in shown || it.serial in nodes }
            } else {
                fragments
            }
        player.draw(places.background, canvas)
        for (fragment in drawn) {
            val node = nodes.getOrPut(fragment.serial) { record(fragment, document, width) }
            canvas.drawAt(fragment) { drawRenderNode(node) }
        }
        return drawn.size < fragments.size
    }

    /**
     * Draws the glyphs in some heights of the text themselves, for a canvas without hardware
     * acceleration, such as that of a bitmap, which cannot draw render nodes.
     */
    fun drawGlyphs(document: CoreDocument, heights: Heights, canvas: Canvas) {
        val places = document.places(heights.top, heights.bottom)
        player.draw(places.background, canvas)
        for (fragment in places.fragments) {
            canvas.drawAt(fragment) { player.draw(document.drawing(fragment), this) }
        }
    }

    /**
     * Returns the nodes of some fragments that still have their glyphs.
     *
     * Android empties the nodes of a window that no longer shows.
     */
    private fun keepNodes(fragments: List<DocumentPlaces.Fragment>): HashMap<Long, RenderNode> {
        val kept = HashMap<Long, RenderNode>()
        for (fragment in fragments) {
            val node = nodes[fragment.serial] ?: continue
            if (node.hasDisplayList()) kept[fragment.serial] = node
        }
        return kept
    }

    private fun record(
        fragment: DocumentPlaces.Fragment,
        document: CoreDocument,
        width: Int,
    ): RenderNode {
        val node = RenderNode("MarkdownFragment")
        node.clipToBounds = false
        node.setPosition(0, 0, width, fragment.height)
        val recording = node.beginRecording()
        try {
            player.draw(document.drawing(fragment), recording)
        } finally {
            node.endRecording()
        }
        return node
    }

    private inline fun Canvas.drawAt(fragment: DocumentPlaces.Fragment, draw: Canvas.() -> Unit) {
        val save = save()
        translate(0f, fragment.top.toFloat())
        draw()
        restoreToCount(save)
    }
}
