package com.rork.markdown.accessibility

/**
 * A token of the spoken form of a formula, such as the start of a fraction.
 *
 * `Spoken` in `crates/rork-markdown-math/src/spoken.rs` describes the tokens.
 *
 * @property first The rows of a matrix, or the number of a row or a column, and 0 otherwise.
 * @property second The columns of a matrix, and 0 otherwise.
 * @property text A character, a number, a name or a text, and otherwise empty.
 */
internal class FormulaToken(
    val kind: Kind,
    val first: Int,
    val second: Int,
    val text: String,
) {
    /**
     * What a token stands for.
     *
     * The core names it by its place in this list, which `token` in
     * `crates/rork-markdown-android/src/document/accessibility.rs` repeats.
     */
    enum class Kind {
        SYMBOL,
        NUMBER,
        NAME,
        TEXT,
        START_MATRIX,
        ROW,
        COLUMN,
        NOT,
        START_FRACTION,
        OVER,
        END_FRACTION,
        START_BINOMIAL,
        CHOOSE,
        END_BINOMIAL,
        ROOT_INDEX,
        START_ROOT,
        END_ROOT,
        SUPERSCRIPT,
        SUBSCRIPT,
        BASELINE,
        UNDERSCRIPT,
        OVERSCRIPT,
        ENDSCRIPTS,
        MODIFYING_ABOVE,
        MODIFYING_BELOW,
        WITH,
        END_MATRIX,
        START_LAYOUT,
        END_LAYOUT,
    }
}
