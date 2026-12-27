package com.rork.markdown.core

import com.rork.markdown.patches.PatchFormat
import java.lang.ref.Reference

/**
 * The parser of the core for one document, which turns its text into patches.
 *
 * `docs/PatchFormat.md` describes a patch. A parser may move between threads, but only one call
 * may run at a time. [append], [finish] and [snapshot] throw an [IllegalStateException] after
 * [close]. They also throw one after a call that failed in the core or had no memory for its patch,
 * because the parser may have read text whose patch is lost.
 */
internal class CoreParser : AutoCloseable {
    private val parser = CoreObject(this, CoreLibrary.parserCreate(), CoreLibrary::parserFree)

    /**
     * Reads the next bytes of the text and returns a patch, or `null` when nothing visible changed.
     *
     * The bytes are UTF-8, and may end inside a character.
     *
     * @throws IndexOutOfBoundsException The array has no `length` bytes from `offset` on.
     */
    fun append(
        bytes: ByteArray,
        offset: Int = 0,
        length: Int = bytes.size - offset,
    ): ByteArray? {
        if (offset < 0 || length < 0 || offset > bytes.size - length) {
            throw IndexOutOfBoundsException(
                "The array of ${bytes.size} bytes has no $length bytes from $offset on.",
            )
        }
        return call { CoreLibrary.parserAppend(it, bytes, offset, length) }
    }

    /**
     * Ends the text and returns a patch for what that settles, or `null` when nothing visible
     * changed. The parser ignores bytes that come later.
     */
    fun finish(): ByteArray? = call(CoreLibrary::parserFinish)

    /**
     * Returns a patch that replaces the whole model, or `null` when the parser already returned one
     * since the last patch.
     */
    fun snapshot(): ByteArray? = call(CoreLibrary::parserSnapshot)

    /** Frees the parser. Closing it again does nothing. */
    override fun close() {
        parser.close()
    }

    private inline fun <T> call(work: (Long) -> T): T =
        try {
            work(parser.requireAddress())
        } finally {
            Reference.reachabilityFence(this)
        }
}
