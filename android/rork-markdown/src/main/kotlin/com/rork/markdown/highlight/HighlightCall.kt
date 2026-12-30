package com.rork.markdown.highlight

import android.os.SystemClock
import com.rork.markdown.MarkdownCode
import com.rork.markdown.MarkdownCodeHighlighter
import com.rork.markdown.core.CoreLibrary
import com.rork.markdown.core.CoreObject
import java.lang.ref.Reference
import java.nio.ByteBuffer
import kotlin.math.max

/**
 * A call of the highlighter for the first lines of a block of code.
 *
 * It shares nothing with the document that changes, as a `LayoutJob` does not. One thread at a time
 * uses a call.
 */
internal class HighlightCall(address: Long, private val highlighter: MarkdownCodeHighlighter) :
    AutoCloseable {
    private val highlight = CoreObject(this, address, CoreLibrary::highlightFree)

    /** Whether the document has no use for the colors, which the main thread sets. */
    @Volatile var isStopped = false

    /** How long the highlighter and the reading of its colors took. */
    var milliseconds = 0L
        private set

    /** Calls the highlighter of the app, whose exceptions nobody catches. */
    fun run() {
        if (isStopped) return
        val start = SystemClock.uptimeMillis()
        val text = withAddress(CoreLibrary::highlightCode).decodeToString()
        val language = withAddress(CoreLibrary::highlightLanguage).decodeToString()
        val highlights = highlighter.highlight(MarkdownCode(text, language.ifEmpty { null }))
        val bytes = ByteBuffer.allocate(highlights.size * 3 * Int.SIZE_BYTES)
        for (highlight in highlights) {
            val range = highlight.range
            val end = if (range.last == Int.MAX_VALUE) range.last else range.last + 1
            bytes.putInt(max(range.first, 0)).putInt(max(end, 0)).putInt(highlight.color)
        }
        withAddress { CoreLibrary.highlightColor(it, bytes.array()) }
        milliseconds = SystemClock.uptimeMillis() - start
    }

    /** Calls the core with the address of the call. */
    fun <T> withAddress(work: (Long) -> T): T {
        try {
            return work(highlight.requireAddress())
        } finally {
            Reference.reachabilityFence(this)
        }
    }

    /** Frees the call. Closing it again does nothing. */
    override fun close() {
        highlight.close()
    }
}
