package com.rork.markdown.selection

import android.graphics.RectF
import com.rork.markdown.drawing.DocumentPlaces
import java.nio.ByteBuffer

/**
 * What a selection grows by.
 *
 * The core names a unit by its place in this list, which `unit` in
 * `crates/rork-markdown-android/src/document/selection.rs` repeats.
 */
internal enum class SelectionUnit {
    CHARACTER,
    WORD,
    PARAGRAPH,
    DOCUMENT,
}

/** What a copy of the selected text is written in, which the core names by its place in this list. */
internal enum class CopyFormat {
    PLAIN_TEXT,
    MARKDOWN,
    HTML,
}

/** How much of a text the reader selected, which the core names by its place in this list. */
internal enum class SelectedPart {
    NOTHING,
    SOME,
    EVERYTHING,
}

/**
 * What a selection covers in some heights of a document, and where its two handles are.
 *
 * Every place is in pixels from the top left corner of the text. `Document::selection_areas` in
 * `crates/rork-markdown-android/src/document/selection.rs` describes the bytes.
 */
internal class SelectionAreas(bytes: ByteArray) {
    /**
     * Where the caret at an end of the selection is.
     *
     * @property isShown Whether the document shows it, which a card can prevent.
     * @property isAtLeft Whether the selected text is to the right of it.
     */
    class End(
        val isShown: Boolean,
        val x: Int,
        val top: Int,
        val bottom: Int,
        val isAtLeft: Boolean,
    )

    val frames: List<RectF>
    val start: End
    val end: End

    init {
        val rest = ByteBuffer.wrap(bytes)
        fun length() = rest.getInt().toFloat()
        fun flag() = rest.getInt() != 0
        fun end() = End(flag(), rest.getInt(), rest.getInt(), rest.getInt(), flag())
        frames = List(rest.getInt()) { RectF(length(), length(), length(), length()) }
        start = end()
        end = end()
    }
}

/**
 * Returns the cards that are not at their start as the core reads them.
 *
 * Each has its id in 16 bytes, as [DocumentPlaces] reads it, and then its offset in 4.
 */
internal fun scrolledCards(offsets: List<Pair<DocumentPlaces.Card.Id, Int>>): ByteArray {
    val scrolled = offsets.filter { (_, offset) -> offset != 0 }
    val bytes = ByteBuffer.allocate(scrolled.size * SCROLLED_CARD)
    for ((id, offset) in scrolled) {
        bytes.putLong(id.block).putInt(id.formula).putInt(id.part).putInt(offset)
    }
    return bytes.array()
}

private const val SCROLLED_CARD = 20
