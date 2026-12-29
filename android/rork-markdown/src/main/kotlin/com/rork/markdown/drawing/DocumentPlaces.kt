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
     * The card of a table or a wide formula, which hides what reaches out of its [frame].
     *
     * @property offsets How far the content can move to the left, or to the right below zero. It
     *   starts at zero, where the first column or the start of the formula shows.
     */
    class Card(val id: Id, val frame: RectF, val radius: Float, val offsets: IntRange) {
        val outline = Path().apply { addRoundRect(frame, radius, radius, Path.Direction.CW) }

        /**
         * Names a card for as long as the document has it.
         *
         * @property formula The UTF-16 offset of the formula in the source text, or -1 for a table.
         * @property part The UTF-16 offset of the part on the card in the text of the formula, or 0
         *   for a table.
         */
        data class Id(val block: Long, val formula: Int, val part: Int)
    }

    /**
     * A part of the text that draws on its own, on a [card] when it is a row of a table or a wide
     * formula.
     */
    class Fragment(val id: Id, val top: Int, val height: Int, val card: Card?) {
        val heights: Heights
            get() = Heights(top, top + height)

        /**
         * Names a part.
         *
         * @property serial The number of a paragraph, a row or another element in the core.
         * @property line The line that holds the wide formula, or -1 for the text of the element.
         */
        data class Id(val serial: Long, val line: Int)
    }

    /** The cards, first those of the tables and then those of the formulas. */
    val cards: List<Card>

    /** The fragments from top to bottom. */
    val fragments: List<Fragment>

    /** The cards of code and tables and the rules of quotes, as [DrawingPlayer] reads them. */
    val background: ByteBuffer
        get() = rest.duplicate()

    private val rest: ByteBuffer = ByteBuffer.wrap(bytes)

    init {
        cards = List(rest.getInt()) {
            val id = Card.Id(rest.getLong(), rest.getInt(), rest.getInt())
            Card(id, frame(), length(), offsets())
        }
        fragments = List(rest.getInt()) {
            val id = Fragment.Id(rest.getLong(), rest.getInt())
            Fragment(id, rest.getInt(), rest.getInt(), cards.getOrNull(rest.getInt()))
        }
    }

    private fun frame(): RectF = RectF(length(), length(), length(), length())

    private fun length(): Float = rest.getInt().toFloat()

    private fun offsets(): IntRange = rest.getInt()..rest.getInt()
}

/** How far the reader scrolled the cards of a document sideways, in pixels. */
internal class CardOffsets {
    private val offsets = HashMap<DocumentPlaces.Card.Id, Int>()

    /** Returns the offset of a card, which its content allows at its present width. */
    operator fun get(card: DocumentPlaces.Card): Int =
        (offsets[card.id] ?: 0).coerceIn(card.offsets)

    operator fun set(card: DocumentPlaces.Card, offset: Int) {
        offsets[card.id] = offset
    }

    /** Puts every card back to its start, for a text whose cards can have the ids of these. */
    fun clear() = offsets.clear()
}
