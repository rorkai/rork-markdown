package com.rork.markdown.images

import com.rork.markdown.MarkdownImageLoader

/** Tells the core the sizes of images from the loader of the document that a thread lays out. */
internal object ImageSizes {
    private val loaders = ThreadLocal<MarkdownImageLoader?>()

    /** Runs some work of the core on this thread, which gets the sizes from a loader. */
    inline fun <T> use(loader: MarkdownImageLoader?, work: () -> T): T {
        if (loader == null) return work()
        loaders.set(loader)
        try {
            return work()
        } finally {
            loaders.set(null)
        }
    }

    /**
     * Returns the width and the height of an image in pixels, or an empty array when the app does
     * not know them.
     *
     * @param image What [ImageReader] reads.
     */
    fun find(image: ByteArray, maxWidth: Int, lineHeight: Int): IntArray {
        val loader = loaders.get() ?: return UNKNOWN
        val size = loader.size(ImageReader(image).image(), maxWidth, lineHeight) ?: return UNKNOWN
        return intArrayOf(size.width, size.height)
    }

    private val UNKNOWN = IntArray(0)
}
