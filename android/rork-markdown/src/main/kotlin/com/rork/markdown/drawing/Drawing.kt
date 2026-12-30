package com.rork.markdown.drawing

import java.nio.ByteBuffer

/**
 * What the core draws for a part of a document, as [DrawingPlayer] reads it.
 *
 * The type `Drawing` in `crates/rork-markdown-android/src/drawing.rs` describes the bytes from the
 * position of the buffer to its end.
 */
internal class Drawing(private val bytes: ByteBuffer) {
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

    private val content = bytes.getInt().let { length -> bytes.position() + length }

    /** Whether the background draws something. */
    val hasBackground: Boolean
        get() = content > bytes.position()

    /** Returns the bytes of a layer from the position of a new buffer to its end. */
    operator fun get(layer: Layer): ByteBuffer {
        val part = bytes.duplicate()
        if (layer == Layer.BACKGROUND) part.limit(content) else part.position(content)
        return part
    }
}
