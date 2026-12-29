package com.rork.markdown.drawing

import java.nio.ByteBuffer

/**
 * What the core draws for a part of a document, as [DrawingPlayer] reads it.
 *
 * The type `Drawing` in `crates/rork-markdown-android/src/drawing.rs` describes the bytes from the
 * position of the buffer to its end.
 */
internal class Drawing(bytes: ByteBuffer) {
    /** The parts of a drawing, with the highlight of selected text between them. */
    enum class Layer {
        /**
         * The colors behind code and tables, which can hide everything below them, and the borders
         * of tables.
         */
        BACKGROUND,

        /** The glyphs and all that lies beside them. */
        CONTENT,
    }

    private val layers: Map<Layer, ByteBuffer>

    init {
        val length = bytes.getInt()
        val start = bytes.position()
        val background = bytes.duplicate().apply { limit(start + length) }
        val content = bytes.duplicate().apply { position(start + length) }
        layers = mapOf(Layer.BACKGROUND to background, Layer.CONTENT to content)
    }

    /** Returns the bytes of a layer from the position of a new buffer to its end. */
    operator fun get(layer: Layer): ByteBuffer = layers.getValue(layer).duplicate()
}
