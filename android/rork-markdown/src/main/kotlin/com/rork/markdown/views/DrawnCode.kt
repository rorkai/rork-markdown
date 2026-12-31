package com.rork.markdown.views

import com.rork.markdown.MarkdownCodeBlockRenderer
import com.rork.markdown.MarkdownStreamingCodeBlockRenderer

/**
 * Tells the core which code the app draws in the document that the main thread works on.
 *
 * The threads that lay out text never ask for that.
 */
internal object DrawnCode {
    private var renderers: List<MarkdownCodeBlockRenderer<*>> = emptyList()

    /** Runs some work of the core, which asks these renderers. */
    inline fun <T> use(renderers: List<MarkdownCodeBlockRenderer<*>>?, work: () -> T): T {
        if (renderers.isNullOrEmpty()) return work()
        val earlier = this.renderers
        this.renderers = renderers
        try {
            return work()
        } finally {
            this.renderers = earlier
        }
    }

    /**
     * Returns 1 when a view of the app shows code in a language while it arrives, 0 when it does so
     * once the block has ended, and no number for the built-in block.
     *
     * @param language The language as UTF-8, or no bytes without one.
     */
    fun find(language: ByteArray): IntArray {
        val name = language.decodeToString().ifEmpty { null }
        return when (renderers.find { it.drawsBlocks(name) }) {
            null -> BUILT_IN
            is MarkdownStreamingCodeBlockRenderer -> LIVE
            else -> ENDED
        }
    }

    private val LIVE = intArrayOf(1)
    private val ENDED = intArrayOf(0)
    private val BUILT_IN = IntArray(0)
}
