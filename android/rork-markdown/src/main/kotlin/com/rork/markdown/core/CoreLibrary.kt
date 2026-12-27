package com.rork.markdown.core

import com.rork.markdown.MarkdownDocument
import com.rork.markdown.drawing.DocumentPlaces
import com.rork.markdown.drawing.DrawingPlayer
import com.rork.markdown.text.DocumentStyle
import com.rork.markdown.text.FontState
import com.rork.markdown.text.SystemFont

/**
 * The functions of the Rust core.
 *
 * The first use loads the library that the AAR carries for the device's processor, and throws an
 * `UnsatisfiedLinkError` when there is none. The library registers its functions with this object
 * while it loads, so their names and types match those in `crates/rork-markdown-android`.
 *
 * A parser, a font state and a document are addresses of Rust objects. Only [CoreParser],
 * [FontState] and [MarkdownDocument] call the functions that take them, because an address that was
 * freed crashes the process.
 */
internal object CoreLibrary {
    init {
        System.loadLibrary("rork_markdown")
    }

    external fun parserCreate(): Long

    external fun parserAppend(parser: Long, bytes: ByteArray, offset: Int, length: Int): ByteArray?

    external fun parserFinish(parser: Long): ByteArray?

    external fun parserSnapshot(parser: Long): ByteArray?

    external fun parserFree(parser: Long)

    /**
     * Asks the NDK for a font, as [SystemFont] does on Android 10 and 11.
     *
     * Only the libraries for Android have this function and those of a font state and a document. The
     * one that the unit tests load has none of them.
     */
    external fun systemFont(
        family: ByteArray,
        weight: Int,
        isItalic: Boolean,
        languages: ByteArray,
        text: ByteArray,
    ): ByteArray

    external fun fontStateCreate(languages: ByteArray): Long

    external fun fontStateAddFont(
        state: Long,
        family: ByteArray,
        weight: Int,
        isItalic: Boolean,
        size: Float,
    ): Int

    external fun fontStateFont(state: Long, index: Int): ByteArray

    external fun fontStateLayout(
        state: Long,
        text: ByteArray,
        runs: IntArray,
        width: Double,
        language: ByteArray?,
    ): ByteArray

    external fun fontStateFree(state: Long)

    external fun documentCreate(): Long

    /**
     * Reads more of a text as UTF-8.
     *
     * Returns where text starts that stays hidden, because it can still turn out to be a formula, in
     * UTF-16 code units from the start of the whole text, or -1 when no text waits.
     */
    external fun documentAppend(document: Long, text: ByteArray): Int

    external fun documentFinish(document: Long)

    external fun documentShowWaitingText(document: Long)

    /** Returns the height in pixels of a document in a [DocumentStyle] at a width in pixels. */
    external fun documentLayout(document: Long, fonts: Long, style: FloatArray, width: Int): Int

    /** Returns the places of the fragments and what lies behind them, as [DocumentPlaces] reads it. */
    external fun documentPlaces(document: Long): ByteArray

    /** Returns what a fragment draws, as [DrawingPlayer] reads it. */
    external fun documentDrawing(document: Long, serial: Long, top: Int): ByteArray

    external fun documentFree(document: Long)
}
