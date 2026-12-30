package com.rork.markdown

/** How a [MarkdownView] shows the content that its text gains while the reader watches. */
public enum class MarkdownContentTransition {
    /** New content appears at once. */
    NONE,

    /**
     * New content fades in, as in a chat that shows an answer while it arrives.
     *
     * Text fades in word by word. A block of code, a table, a new row of a table and an image fade in
     * as a whole.
     *
     * Only what arrives while the view is on the screen fades in. What the text has when the view
     * first shows it appears at once, and so does all of it when the view comes back to the screen.
     *
     * Nothing fades in while "Remove animations" is on in the settings of Android, or in a window
     * without hardware acceleration.
     */
    FADE_IN,
}
