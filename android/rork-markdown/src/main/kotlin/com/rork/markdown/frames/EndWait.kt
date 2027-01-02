package com.rork.markdown.frames

import com.rork.markdown.MarkdownDocument
import java.lang.ref.WeakReference

/**
 * The wait of a reader who is at the end only because all content fits on the screen.
 *
 * They stay where they are until a document grows, and follow the end then. If other content makes it
 * all too tall first, only a document that came later takes them to the end.
 *
 * @param shown The documents that the latest frame showed.
 * @property frame The number of the frame in which the wait began.
 */
internal class EndWait(shown: Set<WeakReference<MarkdownDocument>>, private val frame: Int) {
    /** The documents that were there when the wait began. */
    private val documents = HashSet(shown)

    /** The number of rows in a list while all of them fit, or `null` for other content. */
    var rowCount: Int? = null

    /** Whether the wait goes on while the documents grow that were there when it began. */
    var endsOnlyWithLaterDocument = false

    /** The growth since the latest frame that did not end the wait, or `null` without any. */
    var heldGrowth: ScrollEvent? = null

    /** Notes a document in a frame, which was there from the start if that frame began the wait. */
    fun note(document: WeakReference<MarkdownDocument>, latestFrame: Int) {
        if (latestFrame == frame) documents += document
    }

    /** Returns whether a list with so many rows has a new one, which it has too if it does not tell them. */
    fun hasNewRow(latestCount: Int?): Boolean = latestCount == null || latestCount > (rowCount ?: 0)

    /** Returns whether the wait ends when a document grows. */
    fun endsWith(document: WeakReference<MarkdownDocument>): Boolean =
        !endsOnlyWithLaterDocument || document !in documents
}
