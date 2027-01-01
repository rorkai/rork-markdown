package com.rork.markdown.accessibility

import android.graphics.Rect
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.style.LocaleSpan
import com.rork.markdown.drawing.CodeRows
import java.nio.ByteBuffer

/**
 * What a stop of a screen reader is and says.
 *
 * `Document::stop` in `crates/rork-markdown-android/src/document/accessibility.rs` describes the
 * bytes.
 */
internal class TextStop(bytes: ByteArray) {
    /** What a stop is, which the core names by its place in this list. */
    enum class Kind {
        TEXT,
        FORMULA,
        LINK,
        IMAGE,
        CELL,
        CODE_LANGUAGE,
        COPY_BUTTON,
        CODE_VIEW,

        /** A cell of a table that holds nothing but an image. */
        IMAGE_CELL,
    }

    /** A part of what a stop says. */
    sealed interface Run {
        /** Text that reads as it is. */
        class Text(val text: String) : Run

        /** The bullet of an item. */
        object Bullet : Run

        /** A formula. */
        class Formula(val tokens: List<FormulaToken>) : Run
    }

    val kind: Kind
    val isHeading: Boolean

    /**
     * The place in its list of the item that the stop starts, or the row of a cell, from 0, or `null`
     * for any other stop.
     */
    val index: Int?

    /** The column of a cell from 0, or `null` for any other stop. */
    val column: Int?

    /** Whether the task that the stop starts is done, or `null` without a task. */
    val isChecked: Boolean?

    /** The UTF-16 offset of the marker of that task, or `null` when the text no longer has it. */
    val markerStart: Int?
    val startsQuote: Boolean
    val canCopy: Boolean

    /** Whether a screen reader passes over the stop, unless a keyboard brought the reader to it. */
    val isSilent: Boolean

    /** The language of the formulas in the stop. */
    val language: FormulaLanguage

    /** The address of the link that the stop is, or `null` for any other stop. */
    val destination: String?
    val runs: List<Run>

    /** The id of the code that this button copies, or `null` for a stop that is no button. */
    val button: CodeRows.Id?

    init {
        val rest = ByteBuffer.wrap(bytes)
        fun number() = rest.getInt().takeIf { it >= 0 }
        fun flag() = rest.getInt() != 0
        fun text(): String {
            val length = rest.getInt()
            val start = rest.position()
            rest.position(start + length)
            return bytes.decodeToString(start, start + length)
        }
        fun token() =
            FormulaToken(
                FormulaToken.Kind.entries[rest.getInt()],
                rest.getInt(),
                rest.getInt(),
                text(),
            )
        kind = Kind.entries[rest.getInt()]
        isHeading = number() != null
        index = number()
        column = number()
        isChecked = number()?.let { it != 0 }
        markerStart = number()
        startsQuote = flag()
        canCopy = flag()
        isSilent = flag()
        language = FormulaLanguage.entries[rest.getInt()]
        destination = text().ifEmpty { null }
        runs = List(rest.getInt()) {
            when (rest.getInt()) {
                TEXT -> Run.Text(text())
                BULLET -> Run.Bullet
                else -> Run.Formula(List(rest.getInt()) { token() })
            }
        }
        button =
            if (kind == Kind.COPY_BUTTON) CodeRows.Id(rest.getLong(), rest.getLong()) else null
    }

    /**
     * What a screen reader reads, with the language of each formula, or nothing for a button.
     *
     * The bullet is left out, because a screen reader tells the place of an item in its list itself.
     */
    val words: CharSequence
        get() {
            val words = SpannableStringBuilder()
            for (run in runs) {
                when (run) {
                    is Run.Text -> words.append(run.text)
                    is Run.Bullet -> {}
                    is Run.Formula -> {
                        val formula = FormulaWords(language).of(run.tokens)
                        val span = LocaleSpan(language.locale)
                        words.append(formula, span, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                    }
                }
            }
            return words
        }

    private companion object {
        const val TEXT = 0
        const val BULLET = 1
    }
}

/**
 * Where a stop lies, in pixels from the top left corner of the text.
 *
 * `Document::stop_place` in `crates/rork-markdown-android/src/document/accessibility.rs` describes
 * the bytes.
 *
 * @property frame The place of the stop. In a table, it is the one with the table at its start.
 * @property textTop Where the text starts that holds the stop, which for a link or an image can be
 *   above its own place.
 * @property textBottom Where the text ends that holds the stop, which for a link or an image can be
 *   below its own place.
 * @property isLaidOut Whether the text of the stop has a layout. The frame is that of its whole block
 *   without one.
 * @property table The id of the block of the table that has the stop, or `null` outside of tables.
 */
internal class StopPlace(bytes: ByteArray) {
    val frame: Rect
    val textTop: Int
    val textBottom: Int
    val isLaidOut: Boolean
    val table: Long?

    init {
        val rest = ByteBuffer.wrap(bytes)
        frame = Rect(rest.getInt(), rest.getInt(), rest.getInt(), rest.getInt())
        textTop = rest.getInt()
        textBottom = rest.getInt()
        isLaidOut = rest.getInt() != 0
        table = rest.getLong().takeIf { it >= 0 }
    }
}
