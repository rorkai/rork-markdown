package com.rork.markdown.patches

/**
 * The lengths and fixed values of patch format 1.0, which `docs/PatchFormat.md` defines.
 *
 * Every length counts bytes.
 */
internal object PatchFormat {
    /** The magic number at the start of every patch, which is the bytes `RMDP`. */
    val magic: List<Byte> = "RMDP".map { it.code.toByte() }

    /** The only major version that this reader knows. */
    const val MAJOR_VERSION: Int = 1

    /** The length of a version 1.0 header, which is also the shortest header a reader accepts. */
    const val HEADER_LENGTH: Int = 48

    const val SECTION_ENTRY_LENGTH: Int = 16

    const val RECORD_LENGTH: Int = 36

    const val DIAGNOSTIC_LENGTH: Int = 16

    /** The length of a Replace before its ancestor entries. */
    const val REPLACE_LENGTH: Int = 32

    const val ANCESTOR_ENTRY_LENGTH: Int = 12

    const val MAXIMUM_ANCESTOR_COUNT: Int = 64

    const val FULL_REPLACEMENT_FLAG: Int = 1

    const val REPLACED_INPUT_FLAG: Int = 2
}

/** The 2-byte code at the start of each operation, which decides the operation's layout. */
internal enum class PatchOpcode(val code: Int) {
    INSERT(1),
    REPLACE(2),
    UPDATE(3),
    REMOVE(4),
    PLAIN_TEXT_FROM_HERE(5),
    ;

    /**
     * Returns the length in bytes of an operation with this opcode, which for a Replace includes
     * its ancestor entries.
     */
    fun length(ancestorCount: Int): Int =
        when (this) {
            INSERT -> 32
            REPLACE ->
                PatchFormat.REPLACE_LENGTH + PatchFormat.ANCESTOR_ENTRY_LENGTH * ancestorCount
            UPDATE -> 40
            REMOVE -> 16
            PLAIN_TEXT_FROM_HERE -> 8
        }

    companion object {
        /** Returns the opcode with the given code, or `null` for a code that version 1.0 lacks. */
        fun of(code: Int): PatchOpcode? = entries.firstOrNull { it.code == code }
    }
}

/**
 * The kind of a record, which says what the record is and how to read its flags and values.
 *
 * A kind that version 1.0 does not define stays in the model unchanged, because a later Update can
 * give the record a known kind.
 */
@JvmInline
internal value class RecordKind(val rawValue: Int) {
    /**
     * The name that the specification and the fixture transcripts use for the kind, or `null` for a
     * kind that version 1.0 does not define.
     */
    val name: String?
        get() =
            when (this) {
                PARAGRAPH -> "paragraph"
                HEADING -> "heading"
                QUOTE -> "quote"
                LIST -> "list"
                ITEM -> "item"
                CODE -> "code"
                MATH -> "math"
                TABLE -> "table"
                ROW -> "row"
                CELL -> "cell"
                THEMATIC_BREAK -> "thematic-break"
                HTML -> "html"
                TEXT -> "text"
                REPLACED -> "replaced"
                EMPHASIS -> "emphasis"
                STRONG -> "strong"
                STRIKETHROUGH -> "strikethrough"
                CODE_SPAN -> "code-span"
                LINK -> "link"
                IMAGE -> "image"
                INLINE_MATH -> "inline-math"
                INLINE_HTML -> "inline-html"
                else -> null
            }

    /** Whether a record of this kind is a segment, which holds text and has no children. */
    val isSegment: Boolean
        get() = this == TEXT || this == REPLACED

    /**
     * The number of string pool references that the record's values hold.
     *
     * Each reference is a pair of values, an offset and a length in bytes, starting at value 0.
     */
    val referenceCount: Int
        get() =
            when (this) {
                CODE, REPLACED -> 1
                LINK, IMAGE -> 2
                else -> 0
            }

    companion object {
        val PARAGRAPH: RecordKind = RecordKind(1)
        val HEADING: RecordKind = RecordKind(2)
        val QUOTE: RecordKind = RecordKind(3)
        val LIST: RecordKind = RecordKind(4)
        val ITEM: RecordKind = RecordKind(5)
        val CODE: RecordKind = RecordKind(6)
        val MATH: RecordKind = RecordKind(7)
        val TABLE: RecordKind = RecordKind(8)
        val ROW: RecordKind = RecordKind(9)
        val CELL: RecordKind = RecordKind(10)
        val THEMATIC_BREAK: RecordKind = RecordKind(11)
        val HTML: RecordKind = RecordKind(12)
        val TEXT: RecordKind = RecordKind(32)
        val REPLACED: RecordKind = RecordKind(33)
        val EMPHASIS: RecordKind = RecordKind(34)
        val STRONG: RecordKind = RecordKind(35)
        val STRIKETHROUGH: RecordKind = RecordKind(36)
        val CODE_SPAN: RecordKind = RecordKind(37)
        val LINK: RecordKind = RecordKind(38)
        val IMAGE: RecordKind = RecordKind(39)
        val INLINE_MATH: RecordKind = RecordKind(40)
        val INLINE_HTML: RecordKind = RecordKind(41)
    }
}
