package com.rork.markdown

import java.util.Objects

/**
 * Colors the code in the blocks of a [MarkdownView] by its syntax.
 *
 * The library has no highlighter of its own. This one colors the keywords and the comments of Kotlin
 * and leaves every other language as it is.
 *
 * ```kotlin
 * class KotlinHighlighter(
 *     private val keywordColor: Int,
 *     private val commentColor: Int,
 * ) : MarkdownCodeHighlighter {
 *     private val keyword = Regex("""\b(class|else|for|fun|if|in|return|val|var|when)\b""")
 *     private val comment = Regex("""//.*""")
 *
 *     override fun highlight(code: MarkdownCode): List<MarkdownCodeHighlight> {
 *         if (code.language !in setOf("kotlin", "kt")) return emptyList()
 *         return parts(keyword, code, keywordColor) + parts(comment, code, commentColor)
 *     }
 *
 *     private fun parts(regex: Regex, code: MarkdownCode, color: Int) = buildList {
 *         val matcher = regex.toPattern().matcher(code.text)
 *         while (matcher.find()) {
 *             add(MarkdownCodeHighlight(matcher.start() until matcher.end(), color))
 *         }
 *     }
 * }
 *
 * markdownView.codeHighlighter = KotlinHighlighter(
 *     keywordColor = context.getColor(R.color.code_keyword),
 *     commentColor = context.getColor(R.color.code_comment),
 * )
 * ```
 *
 * The comments come last, so a keyword inside a comment has the color of the comment. One `Matcher`
 * finds all the matches, because `Regex.findAll` creates one for each match, and on Android each of
 * them copies the whole text. That is slow for long code.
 *
 * A view compares its highlighter with the next one by `equals` and colors its code again only when
 * they differ. Create a highlighter once and give it to all the rows of a list, because a lambda
 * that is made anew for each row is another highlighter each time. Equal highlighters must return
 * the same colors for the same code. For a dark theme, give the view a highlighter with other
 * colors.
 */
public fun interface MarkdownCodeHighlighter {
    /**
     * Returns the parts of some code that get a color of their own.
     *
     * The rest of the code keeps the color of the [style][MarkdownStyle.CodeBlockStyle]. The parts can
     * come in any order. Where two of them overlap, the later one shows, and what reaches out of the
     * code is left out. A character that a part starts or ends inside, such as an emoji with a skin
     * tone, takes the color of its first half.
     *
     * The call runs on the thread `MarkdownHighlighter`, which the library starts for all
     * highlighters, and never on the main thread. A slow call holds up only the colors of other code,
     * and no layout. It must not use a view or a document. An exception ends the app, as it does in a
     * listener.
     *
     * While the text grows, the call comes each time a line of the code has ended, with all lines that
     * have ended so far. The line that still arrives shows without colors until then. Lines that end
     * during a call go into the next one together. After a call, the block waits as long as the call
     * took, so slow calls make colors late but take at most half of the time of the thread.
     *
     * Each call gets the code from its first line on. Prepare what it needs only once, such as a
     * `Regex`.
     */
    public fun highlight(code: MarkdownCode): List<MarkdownCodeHighlight>
}

/**
 * The code of a block, which a [MarkdownCodeHighlighter] or a [MarkdownCodeBlockRenderer] gets.
 *
 * An app can also create one, such as for a test. Two codes are equal when both of their properties
 * are.
 *
 * @property text The lines of the code with `\n` between them. What ends the last line is left out,
 *   so the text ends with `\n` only when that line is empty.
 * @property language The first word after the fence, such as `kotlin`, or `null` without one. A text
 *   from someone else can have any word there, in any case.
 */
public class MarkdownCode @JvmOverloads constructor(
    public val text: String,
    public val language: String? = null,
) {
    /** @suppress */
    override fun equals(other: Any?): Boolean =
        other is MarkdownCode && other.text == text && other.language == language

    /** @suppress */
    override fun hashCode(): Int = Objects.hash(text, language)

    /** @suppress */
    override fun toString(): String = "MarkdownCode(text=$text, language=$language)"
}

/**
 * A part of some code with a color.
 *
 * Two highlights are equal when both of their properties are.
 *
 * @property range The place of the part in [MarkdownCode.text] in UTF-16 code units, as
 *   [MatchResult.range] gives it.
 * @property color An ARGB color, such as `0xFF7F52FF.toInt()`.
 */
public class MarkdownCodeHighlight(public val range: IntRange, public val color: Int) {
    /** @suppress */
    override fun equals(other: Any?): Boolean =
        other is MarkdownCodeHighlight && other.range == range && other.color == color

    /** @suppress */
    override fun hashCode(): Int = Objects.hash(range, color)

    /** @suppress */
    override fun toString(): String =
        "MarkdownCodeHighlight(range=$range, color=#%08X)".format(color)
}
