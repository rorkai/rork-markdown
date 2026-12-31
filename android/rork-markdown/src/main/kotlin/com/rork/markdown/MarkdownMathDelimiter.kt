package com.rork.markdown

import java.util.Collections
import java.util.EnumSet

/**
 * A pair of TeX delimiters that a [MarkdownDocument] can read as math.
 *
 * A document gets a set of them, which holds all of them unless the app passes another one. The
 * empty set turns math off, so the document reads the way CommonMark and GitHub Flavored Markdown
 * read it.
 *
 * ```kotlin
 * val delimiters = MarkdownMathDelimiter.ALL - MarkdownMathDelimiter.DOLLAR
 * val document = MarkdownDocument(note.text, delimiters)
 * ```
 */
public enum class MarkdownMathDelimiter {
    /**
     * A single `$` on each side of an inline formula, as in `$x^2$`.
     *
     * It opens a formula only where it does not look like a price or a shell variable, so
     * `$5 and $10` stays text. While the text grows, the part after such a `$` that can still be
     * either one stays hidden for at most 400 milliseconds.
     */
    DOLLAR,

    /** `$$` at the start of a line, which opens a display formula that `$$` closes. */
    DOUBLE_DOLLAR,

    /** `\(` and `\)` around an inline formula. */
    PARENTHESES,

    /** `\[` at the start of a line, which opens a display formula that `\]` closes. */
    BRACKETS,

    /**
     * A fenced code block whose language is `math`, which holds a display formula.
     *
     * Without it, such a block shows as code.
     */
    FENCE;

    /** Holds the set of every delimiter. */
    public companion object {
        /** Every delimiter. */
        @JvmField
        public val ALL: Set<MarkdownMathDelimiter> =
            Collections.unmodifiableSet(EnumSet.allOf(MarkdownMathDelimiter::class.java))
    }
}
