package com.rork.markdown.core

import com.rork.markdown.text.FontState
import com.rork.markdown.text.SystemFont

/**
 * The functions of the Rust core.
 *
 * The first use loads the library that the AAR carries for the device's processor, and throws an
 * `UnsatisfiedLinkError` when there is none. The library registers its functions with this object
 * while it loads, so their names and types match those in `crates/rork-markdown-android`.
 *
 * A parser and a font state are addresses of Rust objects. Only [CoreParser] and [FontState] call
 * the functions that take them, because an address that was freed crashes the process.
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
     * Only the libraries for Android have this function and those of a font state. The one that the
     * unit tests load has neither.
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
}
