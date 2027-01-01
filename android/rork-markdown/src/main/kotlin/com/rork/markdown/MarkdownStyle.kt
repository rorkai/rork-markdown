package com.rork.markdown

import android.graphics.Typeface
import android.graphics.fonts.FontFamily
import com.rork.markdown.text.StyleValues
import com.rork.markdown.text.SharedFonts
import com.rork.markdown.text.Typefaces

/**
 * The typefaces, sizes, weights, colors and spacing of the text in a [MarkdownView].
 *
 * A style holds only what an app sets. Everything else keeps the look that a view has without a
 * style, with the colors of its Android theme.
 *
 * ```kotlin
 * markdownView.style = MarkdownStyle {
 *     text.typeface = resources.getFont(R.font.acme)
 *     text.size = 17f
 *     heading(1).size = 28f
 *     link.color = context.getColor(R.color.link)
 *     codeBlock.cornerRadius = 8f
 * }
 * ```
 *
 * A style never changes and belongs to no screen, so all views of an app can share one. Two styles
 * with the same values are equal, and a view does nothing when it gets a style that equals the one
 * it has. The rows of a list can therefore set it each time.
 *
 * A text size is in scale-independent pixels (sp) and grows with the text size that the reader chose
 * in the settings. A distance is in density-independent pixels (dp). The space between texts, such as
 * [Builder.blockSpacing], grows with the text of the reader too, so the number is for a reader
 * without that setting. The widths of lines, the corners and the space around code stay the same at
 * every size. Every weight gets bolder when the reader asks for bold text.
 *
 * A color is a number as `android.graphics.Color` makes it. An app with other colors at night reads
 * them again when Android starts its activity anew, or sets another style. When both styles set the
 * same colors to other values, the view draws the text again without a new layout.
 *
 * Android 14 and later let the reader ask for more contrast. Where a style sets no color, borders,
 * rules and fills then get stronger, and what has `android:textColorSecondary`, such as quotes and
 * bullets, comes closer to the color of the text.
 *
 * A reader can also ask for outlines around letters, which the settings call "Outline text" on
 * Android 16 and "High contrast text" before. From Android 16 on, the view then shows its text as a
 * `TextView` does. Each line has a box behind it, and every color of text gets darker or lighter,
 * also one of the style. On Android 10 and 11, Android itself adds the outlines. Android 12 to 15
 * have no public way for an app to read the setting, so the text there stays as it is.
 *
 * No number ends the app. A distance that is negative or not a number counts as 0. A text size or a
 * line height that is 0, negative or not a number counts as not set. The largest number is
 * 1,000,000, also for an infinite one, and a weight lies between 1 and 1000.
 *
 * Texts share a font of the app only when they have the same typeface, so an app loads one once and
 * not for each view. It also keeps its style, because the style keeps the fonts in memory between two
 * texts. The library lets go of them after the last style, document and view with the typeface, once
 * the app makes another document or view. From Android 12 on, Android itself keeps the fonts of a
 * typeface that [createTypeface] did not make until the process ends.
 *
 * The library keeps the fonts of the system in every text size until then, or until it has about a
 * thousand of them. Another size of a text with headings, code, formulas and five scripts added
 * about 50 KB on emulators with Android 14 and 16 (2026-12-29). It also lays out the text again, so
 * a style is not made to change the size in every frame, as while two fingers zoom.
 *
 * In Kotlin, the function [MarkdownStyle] makes a style. In Java, [Builder] does.
 */
public class MarkdownStyle private constructor(internal val parts: Builder) {
    /**
     * The fonts of the texts in this style, which stay in memory for as long as the style.
     *
     * Any thread may set them, and each of them sets the same ones.
     */
    @Volatile internal var fonts: SharedFonts? = null

    /** @suppress */
    override fun equals(other: Any?): Boolean =
        this === other || (other is MarkdownStyle && other.parts.values == parts.values)

    /** @suppress */
    override fun hashCode(): Int = parts.values.hashCode()

    /** @suppress */
    override fun toString(): String = "MarkdownStyle(${parts.values.filterNot { it.value.isEmpty }})"

    /**
     * Makes a [MarkdownStyle] out of what an app sets.
     *
     * Each part of a text has an object here, whose properties are `null` until the app sets them.
     * Such a property keeps the look that a view has without a style.
     *
     * ```java
     * MarkdownStyle.Builder builder = new MarkdownStyle.Builder();
     * builder.getText().setSize(17f);
     * markdownView.setStyle(builder.build());
     * ```
     */
    public class Builder public constructor() {
        /** Everything that is set, by the names of the parts. */
        internal val values = LinkedHashMap<String, StyleValues>()
        private val document = part("document")

        /**
         * The text of the document.
         *
         * Lists, quotes and tables take from it what they do not set, except for the color of
         * quotes. Headings take its typeface and its color, and code takes only its color.
         *
         * The size is 16 sp without a style, the weight 400 and the line height 1.5 times the size.
         */
        public val text: TextStyle = TextStyle(part("text"))

        private val headings = List(6) { HeadingStyle(part("heading${it + 1}")) }

        /**
         * The blocks of code.
         *
         * Their text has 14 sp and a line height of 1.43 times that without a style.
         */
        public val codeBlock: CodeBlockStyle = CodeBlockStyle(part("codeBlock"))

        /** The code between words. */
        public val codeSpan: CodeSpanStyle = CodeSpanStyle(part("codeSpan"))

        /** The links. */
        public val link: LinkStyle = LinkStyle(part("link"))

        /** The quotes, also those in lists and in other quotes. */
        public val quote: QuoteStyle = QuoteStyle(part("quote"))

        /**
         * The lists at every level, with and without numbers.
         *
         * What an app sets for the lists of one level counts more than this.
         */
        public val list: ListStyle = ListStyle(part("list"))

        /** The lists of each level without numbers, and then those with them. */
        internal val lists =
            listOf("bulletedList", "orderedList").flatMap { name ->
                List(LIST_LEVELS) { ListStyle(part("$name${it + 1}")) }
            }

        /** The tables. */
        public val table: TableStyle = TableStyle(part("table"))

        /** The formulas that stand alone, as between `$$` and `$$`. */
        public val mathBlock: MathBlockStyle = MathBlockStyle(part("mathBlock"))

        /** The formulas between words. */
        public val inlineMath: InlineMathStyle = InlineMathStyle(part("inlineMath"))

        /** The lines that `---` draws. */
        public val thematicBreak: ThematicBreakStyle = ThematicBreakStyle(part("thematicBreak"))

        /**
         * The space between two blocks in dp, such as a paragraph and the list after it.
         *
         * It is 12 without a style. The `blockSpacing` of a part takes its place below the blocks of
         * that part. Paragraphs in a list or a quote have its `paragraphSpacing` between them, while
         * code and tables there keep this space.
         */
        public var blockSpacing: Float? by document.distance()

        /** Starts with everything that a style sets. */
        public constructor(style: MarkdownStyle) : this() {
            for ((name, part) in style.parts.values) values.getValue(name).set(part)
        }

        /**
         * Returns the headings of a level.
         *
         * Without a style, headings have these sizes and weights.
         *
         * - Level 1 has 24 sp and the weight 700.
         * - Level 2 has 20 sp and the weight 700.
         * - Level 3 has 18 sp and the weight 600.
         * - Level 4 has 16 sp and the weight 600.
         * - Levels 5 and 6 have 14 sp and the weight 600.
         *
         * @param level The level from 1 for `#` to 6 for `######`.
         * @throws IllegalArgumentException There is no such level.
         */
        public fun heading(level: Int): HeadingStyle {
            require(level in 1..headings.size) { "Headings have levels from 1 to 6, not $level." }
            return headings[level - 1]
        }

        /**
         * Returns the lists of a level, with or without numbers.
         *
         * What the app does not set here comes from [list], which is for all of them. The items of a
         * list with numbers can hold a list without them, and the level counts both.
         *
         * ```kotlin
         * list.markerColor = Color.GRAY
         * list(level = 1, isOrdered = false).bulletSize = 6f
         * ```
         *
         * @param level The level from 1 for a list in no other list to 10. Lists in ten or more others
         *   have the look of level 10.
         * @param isOrdered Whether the lists have numbers.
         * @throws IllegalArgumentException There is no such level.
         */
        public fun list(level: Int, isOrdered: Boolean): ListStyle {
            require(level in 1..LIST_LEVELS) { "Lists have levels from 1 to 10, not $level." }
            return lists[level - 1 + if (isOrdered) LIST_LEVELS else 0]
        }

        /** Returns a style with what is set now. Later changes here do not reach it. */
        public fun build(): MarkdownStyle {
            val parts = Builder()
            for ((name, part) in values) parts.values.getValue(name).set(part)
            return MarkdownStyle(parts)
        }

        private fun part(name: String): StyleValues = StyleValues().also { values[name] = it }
    }

    /** The look of some text. */
    public open class TextStyle internal constructor(internal val values: StyleValues) {
        /**
         * The typeface, such as `Typeface.SERIF` or a font of the app from
         * `resources.getFont(R.font.acme)`.
         *
         * Without a style, code has the monospaced font of the system and all other text its
         * sans-serif font.
         *
         * How bold and how slanted the text is comes from [weight] and from the text itself, and not
         * from the typeface. As in a `TextView`, Android draws the letters bolder or slanted when
         * the typeface has no such face, and characters that it lacks come from the fonts of the
         * system. The font of the system also takes the place of one that the library cannot read.
         *
         * A font of the app needs a typeface from [createTypeface] on Android 10 and 11. Any other
         * one shows as the sans-serif font of the system there.
         *
         * An app that makes a font of bytes or of a file, as with `Font.Builder`, leaves them as they
         * are from then on. Android and the library both draw with them.
         */
        public var typeface: Typeface? by values.any()

        /** The size in sp. */
        public var size: Float? by values.size()

        /**
         * The weight of the font from 1 to 1000, where 400 is regular and 700 is bold.
         *
         * Strong text in it is bold, or as heavy as this if that is more.
         */
        public var weight: Int? by values.weight()

        /**
         * The distance between two baselines in sp.
         *
         * It is for the size of the text without the setting of the reader, and grows in proportion
         * to the text. A line is never lower than its font asks for.
         */
        public var lineHeight: Float? by values.size()

        /** The color. */
        public var color: Int? by values.any()
    }

    /**
     * The look of the headings of one level.
     *
     * A heading can have a box behind it, which is as wide as the view.
     *
     * ```kotlin
     * heading(2).apply {
     *     bottomPadding = 6f
     *     borderWidth = 1f
     *     borderSides = setOf(MarkdownSide.BOTTOM)
     * }
     * ```
     *
     * A heading in a quote has the color of the quote. In lists and quotes a heading has no box and
     * no space of its own, so only its text has the look that is set here.
     */
    public class HeadingStyle internal constructor(values: StyleValues) : TextStyle(values) {
        /** The color of the box, which nothing fills without a style. */
        public var backgroundColor: Int? by values.any()

        /** The radius of the corners of the box in dp, which is 0 without a style. */
        public var cornerRadius: Float? by values.distance()

        /** The color of the border, which is that of a block of code when no style sets either. */
        public var borderColor: Int? by values.any()

        /**
         * The width of the border in dp, which is 0 without a style.
         *
         * The border lies inside the edges of the box and adds no space, so the padding makes the
         * room for it.
         */
        public var borderWidth: Float? by values.distance()

        /**
         * The sides that have the border, which are all four without a style.
         *
         * A border on all sides goes around the round corners. On some of them each line is straight,
         * and the corners cut off its ends.
         */
        public var borderSides: Set<MarkdownSide>? by values.sides()

        /** The space beside the text in dp, inside the box. It is 0 without a style. */
        public var horizontalPadding: Float? by values.distance()

        /**
         * The space above the text in dp, which is 0 without a style.
         *
         * It lies inside the box, between its edge and the text. A heading without a box is so much
         * farther from the block above it.
         */
        public var topPadding: Float? by values.distance()

        /** The space below the text in dp, inside the box. It is 0 without a style. */
        public var bottomPadding: Float? by values.distance()

        /** The space below a heading in dp, instead of [Builder.blockSpacing]. */
        public var blockSpacing: Float? by values.distance()
    }

    /** The look of blocks of code. */
    public class CodeBlockStyle internal constructor(values: StyleValues) : TextStyle(values) {
        /** The color behind the code. */
        public var backgroundColor: Int? by values.any()

        /** The color of the border. */
        public var borderColor: Int? by values.any()

        /** The width of the border in dp, which is 1 without a style. There is none with 0. */
        public var borderWidth: Float? by values.distance()

        /** The radius of the corners in dp, which is 16 without a style. */
        public var cornerRadius: Float? by values.distance()

        /** The space to the left and the right of the code in dp, which is 16 without a style. */
        public var horizontalPadding: Float? by values.distance()

        /** The space above and below the code in dp, which is 12 without a style. */
        public var verticalPadding: Float? by values.distance()

        /**
         * Whether a row above the code names its language and has a button that copies the code.
         *
         * It has both without a style. A block whose fence names no language has only the button.
         */
        public var isHeaderVisible: Boolean? by values.any()

        /**
         * The typeface of the language's name, which is that of [Builder.text] without a style. Android
         * 10 and 11 know only some, as [TextStyle.typeface] describes.
         */
        public var headerTypeface: Typeface? by values.any()

        /**
         * The size of the language's name in sp, which is 13 without a style.
         *
         * The row is as high as a line of that size and 20 dp more, and the symbol of the button
         * grows with it.
         */
        public var headerSize: Float? by values.size()

        /** The weight of the language's name from 1 to 1000, which is 500 without a style. */
        public var headerWeight: Int? by values.weight()

        /**
         * The color of the language's name and of the button, which is `android:textColorSecondary`
         * of the theme without a style.
         */
        public var headerColor: Int? by values.any()

        /** The color of the line below the row, which is that of the border without a style. */
        public var headerBorderColor: Int? by values.any()

        /**
         * The width of the line below the row in dp, which is that of the border without a style.
         * There is none with 0.
         */
        public var headerBorderWidth: Float? by values.distance()

        /** The space below a block in dp, instead of [Builder.blockSpacing]. */
        public var blockSpacing: Float? by values.distance()
    }

    /** The look of code between words. */
    public class CodeSpanStyle internal constructor(internal val values: StyleValues) {
        /**
         * The typeface, which is the monospaced one of the system without a style. Android 10 and 11
         * know only some, as [TextStyle.typeface] describes.
         */
        public var typeface: Typeface? by values.any()

        /** The size in sp, which is 14.5 without a style. */
        public var size: Float? by values.size()

        /** The weight of the font from 1 to 1000, which is 400 without a style. */
        public var weight: Int? by values.weight()

        /** The color, which is that of the text around the code without a style. */
        public var color: Int? by values.any()

        /** The color behind the code. */
        public var backgroundColor: Int? by values.any()
    }

    /** The look of links. */
    public class LinkStyle internal constructor(internal val values: StyleValues) {
        /** The color, which is `android:textColorLink` of the theme without a style. */
        public var color: Int? by values.any()

        /**
         * Whether links are underlined, which they are without a style.
         *
         * A reader who does not see the color finds a link only by its line.
         */
        public var isUnderlined: Boolean? by values.any()
    }

    /** The look of quotes. */
    public class QuoteStyle internal constructor(values: StyleValues) : TextStyle(values) {
        /** The distance from the edge of a quote to its text in dp, which is 16 without a style. */
        public var indentation: Float? by values.distance()

        /** The color of the line beside a quote. */
        public var borderColor: Int? by values.any()

        /** The width of the line beside a quote in dp, which is 3 without a style. */
        public var borderWidth: Float? by values.distance()

        /** The space between two paragraphs in a quote in dp, which is 8 without a style. */
        public var paragraphSpacing: Float? by values.distance()
    }

    /** The look of lists, whose items look like the text around them. */
    public class ListStyle internal constructor(internal val values: StyleValues) {
        /**
         * The least distance in dp from the text around a list to that of its items.
         *
         * Without a style, there is room for a number of two digits. The text of an item starts
         * farther in when its marker needs that. The indentation of all levels together stops at
         * two fifths of the width of the text, unless a marker needs more.
         */
        public var indentation: Float? by values.distance()

        /**
         * The space between a marker and the text of its item in dp, which is 8 without a style. It
         * is at least one pixel.
         */
        public var markerSpacing: Float? by values.distance()

        /** The color of the bullets, the numbers and the boxes of open tasks. */
        public var markerColor: Int? by values.any()

        /** The width of a bullet in dp, which is that of the bullet of the font without a style. */
        public var bulletSize: Float? by values.distance()

        /** The color of the boxes of done tasks. */
        public var tint: Int? by values.any()

        /**
         * The space in dp between two items with an empty line between them, and between two
         * paragraphs of an item. It is 8 without a style.
         */
        public var paragraphSpacing: Float? by values.distance()
    }

    /** The look of tables. */
    public class TableStyle internal constructor(values: StyleValues) : TextStyle(values) {
        /**
         * The typeface of the header row, which is that of the table without a style. Android 10 and
         * 11 know only some, as [TextStyle.typeface] describes.
         */
        public var headerTypeface: Typeface? by values.any()

        /** The weight of the header row from 1 to 1000. The row is bold without a style. */
        public var headerWeight: Int? by values.weight()

        /** The color of the text in the header row, which is that of the table without a style. */
        public var headerColor: Int? by values.any()

        /** The color behind the header row. */
        public var headerBackgroundColor: Int? by values.any()

        /** The color behind the whole table, which has none without a style. */
        public var backgroundColor: Int? by values.any()

        /** The color of the border and of the lines between the cells. */
        public var borderColor: Int? by values.any()

        /** The width of these lines in dp, which is 1 without a style. There are none with 0. */
        public var borderWidth: Float? by values.distance()

        /** The radius of the corners in dp, which is 12 without a style. */
        public var cornerRadius: Float? by values.distance()

        /**
         * The space to the left and the right of the text in a cell in dp, which is 12 without a
         * style. It is at least as wide as the border.
         */
        public var horizontalPadding: Float? by values.distance()

        /**
         * The space above and below the text in a cell in dp, which is 8 without a style. It is at
         * least as wide as the border.
         */
        public var verticalPadding: Float? by values.distance()

        /** The space below a table in dp, instead of [Builder.blockSpacing]. */
        public var blockSpacing: Float? by values.distance()
    }

    /**
     * The look of formulas that stand alone.
     *
     * Such a formula can have a box behind it, which is as wide as the view. In lists and quotes it
     * has no box and no space of its own.
     */
    public class MathBlockStyle internal constructor(internal val values: StyleValues) {
        /** The size in sp of the text that a formula fits, which is the text around it at first. */
        public var size: Float? by values.size()

        /** The color, which is that of the text around the formula without a style. */
        public var color: Int? by values.any()

        /** The color of the box, which nothing fills without a style. */
        public var backgroundColor: Int? by values.any()

        /** The radius of the corners of the box in dp, which is 0 without a style. */
        public var cornerRadius: Float? by values.distance()

        /** The color of the border, which is that of a block of code when no style sets either. */
        public var borderColor: Int? by values.any()

        /** The width of the border in dp, which is 0 without a style. It lies inside the box. */
        public var borderWidth: Float? by values.distance()

        /** The sides that have the border, as for [headings][HeadingStyle.borderSides]. */
        public var borderSides: Set<MarkdownSide>? by values.sides()

        /** The space beside a formula in dp, inside the box. It is 0 without a style. */
        public var horizontalPadding: Float? by values.distance()

        /** The space above and below a formula in dp, inside the box. It is 4 without a style. */
        public var verticalPadding: Float? by values.distance()

        /** The space below the box in dp, instead of [Builder.blockSpacing]. */
        public var blockSpacing: Float? by values.distance()
    }

    /** The look of formulas between words, which have the size of these words. */
    public class InlineMathStyle internal constructor(internal val values: StyleValues) {
        /** The color, which is that of the text around the formula without a style. */
        public var color: Int? by values.any()
    }

    /** The look of the lines that `---` draws. */
    public class ThematicBreakStyle internal constructor(internal val values: StyleValues) {
        /** The color. */
        public var color: Int? by values.any()

        /** The space above and below a line in dp, which is 12 without a style. */
        public var verticalPadding: Float? by values.distance()

        /** The space in dp that comes after the [verticalPadding], instead of [Builder.blockSpacing]. */
        public var blockSpacing: Float? by values.distance()
    }

    /** Holds the style that a view has at first. */
    public companion object {
        /** The number of levels of lists that can have a look of their own. */
        internal const val LIST_LEVELS = 10

        /** The style that sets nothing, which every view has at first. */
        @JvmField
        public val DEFAULT: MarkdownStyle = Builder().build()

        /**
         * Creates a typeface from a font family.
         *
         * On Android 10 and 11, the library can show only `Typeface.SANS_SERIF`, `Typeface.SERIF`,
         * `Typeface.MONOSPACE` and the typefaces that this function creates. On later versions, any
         * typeface works.
         *
         * ```kotlin
         * val regular = Font.Builder(resources, R.font.acme_regular).build()
         * val bold = Font.Builder(resources, R.font.acme_bold).build()
         * val acme = MarkdownStyle.createTypeface(FontFamily.Builder(regular).addFont(bold).build())
         * markdownView.style = MarkdownStyle { text.typeface = acme }
         * ```
         *
         * The app names the file of each face. Android draws a face that the family lacks with
         * bolder or slanted letters of another one, and takes the characters that it lacks from the
         * fonts of the system. The result also works in a `TextView`. A typeface that
         * `Typeface.create` makes out of it shows as sans serif on Android 10 and 11, so set the
         * weight of a text with [TextStyle.weight].
         *
         * @param family The fonts, which can be variable ones at a place on their axes.
         */
        @JvmStatic
        public fun createTypeface(family: FontFamily): Typeface = Typefaces.create(family)
    }
}

/**
 * Makes a [MarkdownStyle] out of what a block of code sets.
 *
 * ```kotlin
 * val compact = MarkdownStyle {
 *     text.size = 14f
 *     text.lineHeight = 20f
 *     blockSpacing = 6f
 * }
 * ```
 */
@JvmSynthetic
public fun MarkdownStyle(build: MarkdownStyle.Builder.() -> Unit): MarkdownStyle =
    MarkdownStyle.Builder().apply(build).build()
