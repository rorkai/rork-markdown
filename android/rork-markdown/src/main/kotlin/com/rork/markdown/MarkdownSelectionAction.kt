package com.rork.markdown

import java.util.Objects

/**
 * An entry that an app adds to the menu of selected text, as [MarkdownView.selectionActions].
 *
 * @property title What the entry says, in the language of the reader.
 * @property onClick Runs on the main thread when the reader chooses the entry, with the text that
 *   was selected or that TalkBack is on.
 */
public class MarkdownSelectionAction(
    public val title: String,
    public val onClick: (MarkdownSelection) -> Unit,
)

/**
 * The text that a reader selected when they chose a [MarkdownSelectionAction], or the part of the
 * text that TalkBack was on.
 *
 * An app can also create one, such as for a test of its action. Two selections are equal when both
 * of their properties are.
 *
 * @property text The text as the reader sees it, as [MarkdownView.selectedText] gives it.
 * @property markdown The same text as Markdown, as [MarkdownView.selectedMarkdown] gives it.
 */
public class MarkdownSelection(public val text: String, public val markdown: String) {
    /** @suppress */
    override fun equals(other: Any?): Boolean =
        other is MarkdownSelection && other.text == text && other.markdown == markdown

    /** @suppress */
    override fun hashCode(): Int = Objects.hash(text, markdown)

    /** @suppress */
    override fun toString(): String = "MarkdownSelection(text=$text, markdown=$markdown)"
}
