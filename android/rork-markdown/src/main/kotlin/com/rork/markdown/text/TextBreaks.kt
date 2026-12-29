package com.rork.markdown.text

import android.icu.text.BreakIterator
import android.icu.util.ULocale

/**
 * Finds where a line can start or a word ends in a text of a script without spaces between its
 * words, such as Thai, Lao, Khmer and Burmese.
 *
 * Android has the dictionaries that this takes, and `TextView` uses them too.
 */
internal enum class TextBreaks(create: (ULocale) -> BreakIterator) {
    /** Where a line can start. */
    LINES(BreakIterator::getLineInstance),

    /** Where a word ends, or the text between two words. */
    WORDS(BreakIterator::getWordInstance),
    ;

    private val iterators = ThreadLocal.withInitial { create(ULocale.ROOT) }

    /**
     * Returns the offsets of the breaks in UTF-16 code units, in increasing order.
     *
     * The end of the text is the last one, unless the text is empty. The function may run on any
     * thread, and keeps nothing of the text.
     */
    fun find(text: String): IntArray {
        val iterator = checkNotNull(iterators.get())
        iterator.setText(text)
        try {
            return breaks(iterator, text.length)
        } finally {
            iterator.setText("")
        }
    }

    private fun breaks(iterator: BreakIterator, length: Int): IntArray {
        iterator.first()
        val breaks = IntArray(length)
        var count = 0
        while (true) {
            val next = iterator.next()
            if (next == BreakIterator.DONE) break
            breaks[count] = next
            count += 1
        }
        return breaks.copyOf(count)
    }
}
