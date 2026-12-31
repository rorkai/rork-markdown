package com.rork.markdown.views

import com.rork.markdown.InternalMarkdownApi
import com.rork.markdown.MarkdownCodeBlockRenderer
import com.rork.markdown.MarkdownStreamingCodeBlockRenderer

/**
 * Tells the core which code the app draws in the document that the main thread works on.
 *
 * The threads that lay out text never ask for that.
 */
@OptIn(InternalMarkdownApi::class)
internal object DrawnCode {
    private var renderers: List<MarkdownCodeBlockRenderer<*>> = emptyList()

    private var hasWindow = true

    /**
     * Runs some work of the core, which asks these renderers.
     *
     * @param hasWindow Whether the text is in a window. Without one, the built-in block shows the code
     *   of each [WindowRenderer].
     */
    inline fun <T> use(
        renderers: List<MarkdownCodeBlockRenderer<*>>?,
        hasWindow: Boolean,
        work: () -> T,
    ): T {
        if (renderers.isNullOrEmpty()) return work()
        val earlier = this.renderers
        val hadWindow = this.hasWindow
        this.renderers = renderers
        this.hasWindow = hasWindow
        try {
            return work()
        } finally {
            this.renderers = earlier
            this.hasWindow = hadWindow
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
        val renderer = renderers.find { it.drawsBlocks(name) }
        return when {
            renderer == null || renderer is WindowRenderer && !hasWindow -> BUILT_IN
            renderer is MarkdownStreamingCodeBlockRenderer -> LIVE
            else -> ENDED
        }
    }

    private val LIVE = intArrayOf(1)
    private val ENDED = intArrayOf(0)
    private val BUILT_IN = IntArray(0)
}
