package com.rork.markdown.views

import android.graphics.Rect
import com.rork.markdown.drawing.CodeRows
import java.nio.ByteBuffer

/**
 * Where the view of a block of code lies, in pixels from the top left corner of the text.
 *
 * `ViewPlace::write` in `crates/rork-markdown-android/src/document/views.rs` describes the bytes.
 */
internal class CodeViewPlace(rest: ByteBuffer) {
    val id = CodeRows.Id(rest.getLong(), rest.getLong())

    /** The number of the view, which is another one once the block has to show other code. */
    val serial = rest.getLong()

    /** The edges of the view, or those of the built-in block until the core knows the height. */
    val frame = Rect(rest.getInt(), rest.getInt(), rest.getInt(), rest.getInt())

    /** Whether the core does not know how high the view is at this width. */
    val needsHeight = rest.getInt() != 0

    companion object {
        /** Reads some places, whose number comes first. */
        fun list(bytes: ByteArray): List<CodeViewPlace> {
            val rest = ByteBuffer.wrap(bytes)
            return List(rest.getInt()) { CodeViewPlace(rest) }
        }
    }
}
