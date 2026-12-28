package com.rork.markdown.drawing

import android.annotation.TargetApi
import android.graphics.Canvas
import android.graphics.RenderNode
import android.os.Build
import com.rork.markdown.core.CoreDocument
import com.rork.markdown.text.FontState
import java.nio.ByteBuffer

/**
 * Where the fragments of a document lie, and what it draws behind them.
 *
 * `Document::places` in `crates/rork-markdown-android/src/document.rs` describes the bytes.
 */
internal class DocumentPlaces(bytes: ByteArray) {
    /** A part of the text that draws on its own, with its place in pixels. */
    class Fragment(val serial: Long, val top: Int, val height: Int)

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
 * Draws a document with one render node for each of its fragments.
 *
 * A node keeps the glyphs of its fragment, so a frame records only the fragments that are new. While
 * a text grows, those are the ones at its end.
 */
@TargetApi(Build.VERSION_CODES.S)
internal class DocumentRenderer(fonts: FontState, colors: DocumentColors) {
    private val player = DrawingPlayer(fonts, colors)
    private var places: DocumentPlaces? = null

    /** The revision of the document that [places] belong to. */
    private var revision = 0L
    private var nodes = HashMap<Long, RenderNode>()

    /**
     * Draws a document that is laid out at a width in pixels.
     *
     * A canvas without hardware acceleration, such as that of a bitmap, cannot draw render nodes and
     * gets the glyphs themselves.
     */
    fun draw(document: CoreDocument, width: Int, canvas: Canvas) {
        val places =
            places?.takeIf { revision == document.revision } ?: document.places().also(::follow)
        revision = document.revision
        player.draw(places.background, canvas)
        for (fragment in places.fragments) {
            val save = canvas.save()
            canvas.translate(0f, fragment.top.toFloat())
            if (canvas.isHardwareAccelerated) {
                canvas.drawRenderNode(node(fragment, document, width))
            } else {
                player.draw(document.drawing(fragment), canvas)
            }
            canvas.restoreToCount(save)
        }
    }

    /** Keeps the nodes of the fragments that the document still has. */
    private fun follow(places: DocumentPlaces) {
        this.places = places
        val kept = HashMap<Long, RenderNode>()
        for (fragment in places.fragments) {
            nodes[fragment.serial]?.let { kept[fragment.serial] = it }
        }
        nodes = kept
    }

    private fun node(
        fragment: DocumentPlaces.Fragment,
        document: CoreDocument,
        width: Int,
    ): RenderNode {
        val node =
            nodes.getOrPut(fragment.serial) {
                RenderNode("MarkdownFragment").apply {
                    clipToBounds = false
                    setPosition(0, 0, width, fragment.height)
                }
            }
        if (!node.hasDisplayList()) {
            val recording = node.beginRecording()
            try {
                player.draw(document.drawing(fragment), recording)
            } finally {
                node.endRecording()
            }
        }
        return node
    }
}
