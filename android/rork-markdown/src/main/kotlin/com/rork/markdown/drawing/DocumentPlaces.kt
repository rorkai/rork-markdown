package com.rork.markdown.drawing

import android.graphics.Path
import android.graphics.RectF
import java.nio.ByteBuffer

/**
 * Where the fragments in some heights of a document lie, and what it draws behind them.
 *
 * Every place is in pixels from the top left corner of the text. `Document::places` in
 * `crates/rork-markdown-android/src/document.rs` describes the bytes.
 */
internal class DocumentPlaces(bytes: ByteArray) {
    /**
     * The card of a table, which hides what reaches out of its [frame].
     *
     * @property id Names the card for as long as the document has the table.
     * @property offsets How far the rows can move to the left, or to the right below zero. They
     *   start at zero, where the first column shows.
     */
    class Card(val id: Long, val frame: RectF, radius: Float, val offsets: IntRange) {
        val outline = Path().apply { addRoundRect(frame, radius, radius, Path.Direction.CW) }
    }

    /** A part of the text that draws on its own, on a [card] when it is a row of a table. */
    class Fragment(val serial: Long, val top: Int, val height: Int, val card: Card?) {
        val heights: Heights
            get() = Heights(top, top + height)
    }

    /** The cards of the tables from top to bottom. */
    val cards: List<Card>

    /** The fragments from top to bottom. */
    val fragments: List<Fragment>

    /** The cards of code and tables and the rules of quotes, as [DrawingPlayer] reads them. */
    val background: ByteBuffer
        get() = rest.duplicate()

    private val rest: ByteBuffer = ByteBuffer.wrap(bytes)

    init {
        cards = List(rest.getInt()) { Card(rest.getLong(), frame(), length(), offsets()) }
        fragments = List(rest.getInt()) {
            Fragment(rest.getLong(), rest.getInt(), rest.getInt(), cards.getOrNull(rest.getInt()))
        }
    }

    private fun frame(): RectF = RectF(length(), length(), length(), length())

    private fun length(): Float = rest.getInt().toFloat()

    private fun offsets(): IntRange = rest.getInt()..rest.getInt()
}

/** How far the reader scrolled the cards of a document sideways, in pixels. */
internal class CardOffsets {
    private val offsets = HashMap<Long, Int>()

    /** Returns the offset of a card, which its rows allow at their present width. */
    operator fun get(card: DocumentPlaces.Card): Int =
        (offsets[card.id] ?: 0).coerceIn(card.offsets)

    operator fun set(card: DocumentPlaces.Card, offset: Int) {
        offsets[card.id] = offset
    }

    /** Puts every card back to its start, for a text whose tables can have the ids of these. */
    fun clear() = offsets.clear()
}
