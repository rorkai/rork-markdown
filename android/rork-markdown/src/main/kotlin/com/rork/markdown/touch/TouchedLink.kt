package com.rork.markdown.touch

import android.graphics.Rect
import java.nio.ByteBuffer

/**
 * A link under a finger, with the parts of it that show.
 *
 * `Document::link_at` in `crates/rork-markdown-android/src/document/touch.rs` describes the bytes.
 */
internal class TouchedLink(bytes: ByteArray) {
    /** The parts line after line, in pixels from the top left corner of the text. */
    val frames: List<Rect>

    /** The address as the text has it. */
    val destination: String

    init {
        val rest = ByteBuffer.wrap(bytes)
        frames =
            List(rest.getInt()) { Rect(rest.getInt(), rest.getInt(), rest.getInt(), rest.getInt()) }
        destination = Charsets.UTF_8.decode(rest).toString()
    }
}
