package com.rork.markdown

/** A side of a box, such as one that has the [border][MarkdownStyle.HeadingStyle.borderSides]. */
public enum class MarkdownSide {
    /** The left side, or the right one in a view with a layout from right to left. */
    START,

    /** The upper side. */
    TOP,

    /** The right side, or the left one in a view with a layout from right to left. */
    END,

    /** The lower side. */
    BOTTOM,
}
