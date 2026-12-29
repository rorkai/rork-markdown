package com.rork.markdown.images

import com.rork.markdown.MarkdownImage
import com.rork.markdown.MarkdownImageLoader

/** Tells the core the sizes of images from the loader of the document that a thread lays out. */
internal object ImageSizes {
    private val loaders = ThreadLocal<MarkdownImageLoader?>()

    /** The image that a thread asked about last, which the core does not send again. */
    private val asked = ThreadLocal<MarkdownImage?>()

    /**
     * Runs some work of the core on this thread, which gets the sizes from a loader.
     *
     * The loader can lay out another document in the meantime, whose images can have another one.
     */
    inline fun <T> use(loader: MarkdownImageLoader?, work: () -> T): T {
        if (loader == null) return work()
        val earlier = loaders.get()
        loaders.set(loader)
        try {
            return work()
        } finally {
            loaders.set(earlier)
        }
    }

    /**
     * Returns the width and the height of an image in pixels, or an empty array when the app does
     * not know them.
     *
     * @param image What [ImageReader] reads.
     */
    fun find(image: ByteArray, maxWidth: Int, lineHeight: Int): IntArray {
        val known = asked.get()
        val request = ImageReader(image, known?.linkDestination).image(known)
        asked.set(request)
        val loader = loaders.get() ?: return UNKNOWN
        val size = loader.size(request, maxWidth, lineHeight) ?: return UNKNOWN
        return intArrayOf(size.width, size.height)
    }

    /**
     * Lets go of the image that this thread asked about last, which can hold a whole picture.
     *
     * The core does the same when this thread frees a document, and the two have to stay equal.
     */
    fun forgetAsked() = asked.remove()

    private val UNKNOWN = IntArray(0)
}
