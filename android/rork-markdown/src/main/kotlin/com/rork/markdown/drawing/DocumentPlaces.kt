package com.rork.markdown.drawing

import android.graphics.Path
import android.graphics.RectF
import com.rork.markdown.core.CoreLibrary
import java.nio.ByteBuffer
import kotlin.math.max
import kotlin.math.roundToInt

/**
 * Where the fragments in some heights of a document lie, and what it draws behind them.
 *
 * Every place is in pixels from the top left corner of the text. `Document::places` in
 * `crates/rork-markdown-android/src/document.rs` describes the bytes.
 */
internal class DocumentPlaces(bytes: ByteArray) {
    /**
     * The card of a table, of code or of a wide formula, which hides what reaches out of its
     * [frame]. The row above some code is not part of the frame, because it stays in its place.
     *
     * @property radius The radius of the lower corners.
     * @property offsets How far the content can move to the left, or to the right below zero. It
     *   starts at zero, where the first column or the start of the lines shows.
     * @property lacksLines Whether some lines of the content have no layout yet, which can be longer
     *   than the others.
     * @property columns The columns of a table that scrolls, which only the core reads, or nothing.
     */
    class Card(
        val id: Id,
        val frame: RectF,
        val radius: Float,
        topRadius: Float,
        val offsets: IntRange,
        val lacksLines: Boolean,
        val columns: ByteArray,
    ) {
        /**
         * The outline of the [frame], which only drawing needs. A view asks for the cards more than
         * once for each frame, and it would otherwise make a path each time.
         */
        val outline by lazy(LazyThreadSafetyMode.NONE) {
            val radii = FloatArray(8) { if (it < 4) topRadius else radius }
            Path().apply { addRoundRect(frame, radii, Path.Direction.CW) }
        }

        /**
         * Names a card for as long as the document has it.
         *
         * @property formula The UTF-16 offset of the formula in the source text, or -1 for a table
         *   and for code.
         * @property part The UTF-16 offset of the part on the card in the text of the formula, or 0
         *   without one.
         */
        data class Id(val block: Long, val formula: Int, val part: Int)
    }

    /**
     * A part of the text that draws on its own, on a [card] when it is a row of a table, code or a
     * wide formula.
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

    /** The cards, first those of tables and code and then those of the formulas. */
    val cards: List<Card>

    /** The fragments from top to bottom. */
    val fragments: List<Fragment>

    /** The cards of code and tables and the rules of quotes. */
    val background: Drawing

    private val rest: ByteBuffer = ByteBuffer.wrap(bytes)

    init {
        cards = List(rest.getInt()) {
            val id = Card.Id(rest.getLong(), rest.getInt(), rest.getInt())
            Card(
                id,
                frame(),
                length(),
                length(),
                offsets(),
                lacksLines = rest.getInt() != 0,
                columns = ByteArray(rest.getInt()).also(rest::get),
            )
        }
        fragments = List(rest.getInt()) {
            val id = Fragment.Id(rest.getLong(), rest.getInt())
            Fragment(id, rest.getInt(), rest.getInt(), cards.getOrNull(rest.getInt()))
        }
        background = Drawing(rest)
    }

    private fun frame(): RectF = RectF(length(), length(), length(), length())

    private fun length(): Float = rest.getInt().toFloat()

    private fun offsets(): IntRange = rest.getInt()..rest.getInt()
}

/** How far the reader scrolled the cards of a document sideways, in pixels. */
internal class CardOffsets {
    /** An offset, with the columns of the table and the width of its card at that offset. */
    private class Place(val offset: Int, val columns: ByteArray, val width: Int) {
        fun hasColumnsOf(card: DocumentPlaces.Card): Boolean =
            width == card.frame.width().roundToInt() && columns.contentEquals(card.columns)
    }

    private val places = HashMap<DocumentPlaces.Card.Id, Place>()

    /**
     * Returns the offset of a card, which its content allows at its present width.
     *
     * When the columns of a table changed their widths, the offset changes so that the text stays
     * where the reader sees it. So the card has to come from the latest places of the document,
     * because one from before would change the offset back.
     *
     * A card with all its lines stays at this offset from then on. A larger one from a narrower view
     * would otherwise come back once the card lacks some of its lines.
     */
    operator fun get(card: DocumentPlaces.Card): Int {
        val place = places[card.id] ?: return 0
        val offset = adjusted(place, card).coerceIn(range(card))
        val isSame = offset == place.offset && place.hasColumnsOf(card)
        if (!card.lacksLines && !isSame) set(card, offset)
        return offset
    }

    /**
     * Returns the offsets that a card can have.
     *
     * A card that lacks some of its lines keeps its place, because the line that the reader scrolled
     * can be one of them.
     */
    fun range(card: DocumentPlaces.Card): IntRange {
        val (first, last) = card.offsets.first to card.offsets.last
        return if (card.lacksLines) first..max(last, places[card.id]?.offset ?: 0) else card.offsets
    }

    operator fun set(card: DocumentPlaces.Card, offset: Int) {
        places[card.id] = Place(offset, card.columns, card.frame.width().roundToInt())
    }

    private fun adjusted(place: Place, card: DocumentPlaces.Card): Int {
        if (place.hasColumnsOf(card)) return place.offset
        val (offset, width) = place.offset to place.width
        return CoreLibrary.tableAdjustedOffset(offset, width, place.columns, card.columns)
    }

    /** Puts every card back to its start, for a text whose cards can have the ids of these. */
    fun clear() = places.clear()
}
