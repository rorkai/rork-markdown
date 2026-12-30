package com.rork.markdown.drawing

import android.graphics.RectF
import java.nio.ByteBuffer

/**
 * The rows above the code in some heights of a document, with the symbols of their buttons.
 *
 * Every place is in pixels from the top left corner of the text. `Shown::code_rows` in
 * `crates/rork-markdown-android/src/document/code.rs` describes the bytes.
 */
internal class CodeRows(bytes: ByteArray) {
    /**
     * Names a block of code.
     *
     * @property version A number that no earlier block with the same id had.
     */
    data class Id(val block: Long, val version: Long)

    /**
     * The row of a block.
     *
     * @property card The card of the block, whose top is that of the row.
     * @property button The part of the row where a touch means the button.
     * @property symbol The square around the symbol of the button.
     */
    class Row(val id: Id, val card: RectF, val button: RectF, val symbol: RectF)

    /** The radius of the corners of the cards. */
    val radius: Float

    val rows: List<Row>

    /** The symbol of a button, from its top left corner. */
    val copy: Drawing

    /** The check mark that takes the place of the symbol after a copy. */
    val copied: Drawing

    init {
        val rest = ByteBuffer.wrap(bytes)
        fun length() = rest.getInt().toFloat()
        fun frame() = RectF(length(), length(), length(), length())
        radius = length()
        rows = List(rest.getInt()) {
            val id = Id(rest.getLong(), rest.getLong())
            Row(id, card = frame(), button = frame(), symbol = frame())
        }
        val end = rest.getInt()
        copy = Drawing(rest.slice().apply { limit(end) })
        copied = Drawing(rest.apply { position(position() + end) })
    }
}
