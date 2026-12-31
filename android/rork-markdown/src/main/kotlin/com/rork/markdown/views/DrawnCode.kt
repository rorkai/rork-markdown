package com.rork.markdown.views

import com.rork.markdown.MarkdownCodeBlockRenderer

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
     * Returns a number when the app draws code in a language, and otherwise none.
     *
     * @param language The language as UTF-8, or no bytes without one.
     */
    fun find(language: ByteArray): IntArray {
        val name = language.decodeToString().ifEmpty { null }
        return if (renderers.any { it.drawsBlocks(name) }) DRAWN else BUILT_IN
    }

    private val DRAWN = IntArray(1)
    private val BUILT_IN = IntArray(0)
}
