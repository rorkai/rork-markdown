package com.rork.markdown.text

import java.nio.ByteBuffer

/**
 * The table of a font file that gives each code point its glyph, which is `cmap` in the
 * [OpenType specification](https://learn.microsoft.com/typography/opentype/spec/cmap).
 *
 * Android has no function that tells whether one font has a glyph without asking the other fonts of
 * the system too.
 */
internal class CharacterMap(private val file: ByteBuffer, collectionIndex: Int) {
    private val table: Int

    init {
        val font = if (file.getInt(0) == COLLECTION) file.getInt(12 + 4 * collectionIndex) else 0
        val record = (0 until short(font + 4)).map { font + 12 + 16 * it }.first { file.getInt(it) == CMAP }
        table = file.getInt(record + 8)
    }

    /** Returns whether the font has a glyph for a code point. */
    fun has(codePoint: Int): Boolean =
        (0 until short(table + 2))
            .map { table + file.getInt(table + 4 + 8 * it + 4) }
            .any { map ->
                when (short(map)) {
                    4 -> hasInSegments(map, codePoint)
                    12 -> hasInGroups(map, codePoint)
                    else -> false
                }
            }

    private fun hasInGroups(map: Int, codePoint: Int): Boolean =
        (0 until file.getInt(map + 12))
            .map { map + 16 + 12 * it }
            .any {
                val start = file.getInt(it)
                codePoint in start..file.getInt(it + 4) && file.getInt(it + 8) + codePoint - start != 0
            }

    private fun hasInSegments(map: Int, codePoint: Int): Boolean {
        val size = short(map + 6)
        val end = (map + 14 until map + 14 + size step 2).firstOrNull { codePoint <= short(it) } ?: return false
        val start = end + size + 2
        val offset = start + 2 * size
        if (codePoint < short(start)) {
            return false
        }
        val glyph =
            when (val distance = short(offset)) {
                0 -> codePoint
                else -> short(offset + distance + 2 * (codePoint - short(start)))
            }
        return glyph != 0 && (glyph + short(start + size)) and 0xFFFF != 0
    }

    private fun short(offset: Int): Int = file.getShort(offset).toInt() and 0xFFFF

    private companion object {
        /** The tag `ttcf`, which starts a file that holds several fonts. */
        const val COLLECTION = 0x74746366

        /** The tag `cmap`. */
        const val CMAP = 0x636D6170
    }
}
