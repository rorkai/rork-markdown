package com.rork.markdown

import java.text.BreakIterator

/**
 * A task in a Markdown text, such as `- [ ] Buy milk`.
 *
 * A [MarkdownView] gives it to the [MarkdownView.OnTaskClickListener]. An app can also create one
 * from its place in a text, such as for a test of its listener. This does not parse the text, so it
 * does not tell whether the marker starts an item of a list.
 *
 * Two tasks are equal when their texts are the same up to the end of the marker.
 *
 * @property markerRange The place of the marker in the text, which is `[ ]`, `[x]` or `[X]`, in
 *   UTF-16 code units. The range is also valid when the text has only grown at its end since. When
 *   the text can have changed before the marker, use [toggleIn], which checks that.
 * @param text The text that holds the marker.
 * @throws IllegalArgumentException The range holds something other than a marker.
 */
public class MarkdownTask(public val markerRange: IntRange, text: String) {
    /** Whether the box of the task has a check mark. */
    public val isChecked: Boolean

    private val textThroughMarker: String

    init {
        val isInText = markerRange.first in 0..markerRange.last && markerRange.last < text.length
        val marker = if (isInText) text.substring(markerRange) else ""
        require(marker in MARKERS && endsCharacters(text)) {
            "The range $markerRange holds no marker of a task."
        }
        isChecked = marker != OPEN_MARKER
        textThroughMarker = text.substring(0, markerRange.last + 1)
    }

    /**
     * Returns a text with this task checked if it was open, or open if it was checked.
     *
     * The text can have grown at its end since the reader tapped the box. If it differs before
     * that, the task can be another one, and the result is the same text. An app can compare the two
     * to see whether anything changed.
     */
    public fun toggleIn(text: String): String {
        if (!text.startsWith(textThroughMarker) || !endsCharacters(text)) return text
        val mark = markerRange.first + 1
        return text.replaceRange(mark, mark + 1, if (isChecked) " " else "x")
    }

    /** Returns whether the range splits no character, as before an accent on the last bracket. */
    private fun endsCharacters(text: String): Boolean {
        val characters = BreakIterator.getCharacterInstance()
        characters.setText(text)
        return characters.isBoundary(markerRange.first) &&
            characters.isBoundary(markerRange.last + 1)
    }

    /** @suppress */
    override fun equals(other: Any?): Boolean =
        other is MarkdownTask && other.textThroughMarker == textThroughMarker

    /** @suppress */
    override fun hashCode(): Int = textThroughMarker.hashCode()

    /** @suppress */
    override fun toString(): String =
        "MarkdownTask(markerRange=$markerRange, isChecked=$isChecked)"

    private companion object {
        const val OPEN_MARKER = "[ ]"
        val MARKERS = setOf(OPEN_MARKER, "[x]", "[X]")
    }
}
