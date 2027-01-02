package com.rork.markdown

/**
 * How a [MarkdownView] moves the scrolling view around it when texts change.
 *
 * Give all Markdown views in a scrolling view the same value. An app that scrolls itself as a text
 * grows takes [SCROLL_POSITION]. The composable of this library takes the same values for the
 * scrolling layout of Jetpack Compose around it.
 *
 * ```kotlin
 * markdownView.scrollAdjustment = MarkdownScrollAdjustment.SCROLL_POSITION
 * ```
 */
public enum class MarkdownScrollAdjustment {
    /**
     * The view keeps the reader's line in place, and follows the end for a reader who is there.
     *
     * While a text grows, the content glides to its new end. It goes there at once if the reader
     * turned animations off, and when the scrolling view gets another size. Other content that the
     * app adds at the end, such as a row of buttons, moves the reader only if a text has grown or
     * ended since the reader last touched one. A new row with a finished text does not move them
     * either, unless a text in the list has grown since then.
     *
     * A scrolling view that starts at its top opens there, even if its text is still growing. A reader
     * follows the end once the scrolling view reaches it, or once a text grows while all of the content
     * fits on the screen. If other content than a new row of a list makes it all too tall before that,
     * only a text that came later takes the reader to the end once it grows.
     *
     * The reader stays where they are once they scroll up, while a finger rests on the text, and
     * while text is selected or a screen reader reads a line. They follow the end again after they
     * or the app scrolled there.
     *
     * The view does not notice a finger that rests on a view of the app, or on text that is not
     * selectable. The content stops when that finger moves.
     */
    AUTOMATIC,

    /** The view keeps the reader's line in place, and the app follows the end. */
    SCROLL_POSITION,

    /**
     * The view never moves the scrolling view.
     *
     * Text above the reader that gets another height then moves what they read. This is for an app
     * that sets the place itself after every change, because two owners would undo each other's
     * moves.
     */
    NEVER,
}
