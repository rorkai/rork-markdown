package com.rork.markdown

/**
 * The functions of the Rust core.
 *
 * The first use loads the library that the AAR carries for the device's processor, and throws an
 * `UnsatisfiedLinkError` when there is none. The library registers its functions with this object
 * while it loads, so their names and types match those in `crates/rork-markdown-android`.
 *
 * A parser is the address of a Rust object. Only [CoreParser] calls these functions, because an
 * address that was freed crashes the process.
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
     * Only the libraries for Android have this function, not the one that the unit tests load.
     */
    external fun systemFont(
        family: ByteArray,
        weight: Int,
        isItalic: Boolean,
        languages: ByteArray,
        text: ByteArray,
    ): ByteArray
}
