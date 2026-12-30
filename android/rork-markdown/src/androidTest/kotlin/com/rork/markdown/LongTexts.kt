package com.rork.markdown

/** Returns a text that gets longer than estimated, because its first letters are narrow. */
internal fun growingText(paragraphs: Int = 80, isNumbered: Boolean = false): String =
    "ill lit till ".repeat(80) +
        (1..paragraphs).joinToString("") { number ->
            "\n\n" + (if (isNumbered) "$number " else "") + "WWW MMM ".repeat(80)
        }

/** Returns a text that gets shorter than estimated, because its first letters are wide. */
internal fun shrinkingText(paragraphs: Int): String =
    "WWW MMM ".repeat(20) +
        (1..paragraphs).joinToString("") { "\n\n$it " + "ill lit till ".repeat(40) }

/** Returns numbers of five digits, between paragraphs whose estimated heights are wrong. */
internal fun numberedText(paragraphs: Int = 45): String =
    (1..paragraphs).joinToString("\n\n") { number ->
        when (number % 3) {
            0 -> "ill lit till ".repeat(40)
            1 -> "WWW MMM ".repeat(40)
            else -> numbers(number)
        }
    }

/** Returns two lines of numbers and then some lines with one word each. */
internal fun shortNumbers(lines: Int): String =
    "10201 10202 10203 10204 10205 10206\n\n" + wideWords(lines)

/** Returns words that are wider than estimated. */
internal fun wideWords(count: Int): String = "WWWWWWWWWWWW ".repeat(count)

/** Returns 40 numbers that no other paragraph has. */
internal fun numbers(paragraph: Int): String =
    (1..40).joinToString(" ") { "${10_000 + 100 * paragraph + it}" }

/**
 * Returns a text whose estimated heights are wrong, because its letters are narrow in some
 * paragraphs and wide in others.
 */
internal fun longText(paragraphs: Int = 60): String =
    (1..paragraphs).joinToString("\n\n") { number ->
        when (number % 6) {
            0 -> "## Heading $number"
            1 -> "$number " + "ill lit till ".repeat(20 + number % 30)
            2 -> "$number " + "WWW MMM ".repeat(20 + number % 25)
            3 -> "- $number\n- " + "WM ".repeat(30) + "\n  - il"
            4 -> "> $number " + "it is still ".repeat(30)
            else -> "```\nval number = $number\n```"
        }
    }

/** Returns the exact height of a text at a width, on the main thread. */
internal fun wholeHeight(text: String, width: Int = VIEW_WIDTH): Int {
    val view = brightView()
    view.document = MarkdownDocument(text)
    return view.layoutAt(width).height
}
