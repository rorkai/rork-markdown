package com.rork.markdown

import java.util.Objects

/**
 * An image in a Markdown text, such as `![A red bridge](bridge.jpg "At dawn")`.
 *
 * A [MarkdownView] gives it to its [MarkdownImageLoader]. An app can also create one, such as for a
 * test of its loader. Two images are equal when all of their properties are.
 *
 * @property source The address as the text has it, with its backslash escapes and character
 *   references resolved. It can be relative, and a text from someone else can hold any address.
 * @property alternativeText The text that describes the image, without the marks of its formatting.
 *   It is empty when the image has none.
 * @property title The title after the address, or `null` without one.
 * @property linkDestination The address of the link around the image, or `null` without one. A tap
 *   on the image opens this link.
 * @property isAlone Whether the image shares its line of the paragraph or of the table cell with no
 *   text. The line can hold other images. In a list, the marker of the item does not count as text.
 *   While the text grows, an image that starts a line is alone until text follows it.
 */
public class MarkdownImage @JvmOverloads constructor(
    public val source: String,
    public val alternativeText: String,
    public val title: String? = null,
    public val linkDestination: String? = null,
    public val isAlone: Boolean = true,
) {
    /** @suppress */
    override fun equals(other: Any?): Boolean =
        other is MarkdownImage &&
            other.source == source &&
            other.alternativeText == alternativeText &&
            other.title == title &&
            other.linkDestination == linkDestination &&
            other.isAlone == isAlone

    /** @suppress */
    override fun hashCode(): Int =
        Objects.hash(source, alternativeText, title, linkDestination, isAlone)

    /** @suppress */
    override fun toString(): String =
        "MarkdownImage(source=$source, alternativeText=$alternativeText, title=$title, " +
            "linkDestination=$linkDestination, isAlone=$isAlone)"
}
