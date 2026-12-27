package com.rork.markdown.text

import java.nio.ByteBuffer
import java.nio.ByteOrder

/** Reads the lines and the glyphs that a test compares from what [FontState.layout] returns. */
internal class DisplayListReader(bytes: ByteArray) {
    class Line(val start: Int, val baseline: Float, val height: Float, val right: Float)

    /** A glyph with its place in the paragraph, where [y] is the way down from the baseline. */
    class Glyph(val font: Int, val id: Int, val x: Float, val y: Float)

    val lines = mutableListOf<Line>()
    val glyphs = mutableListOf<Glyph>()

    init {
        val buffer = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
        while (buffer.hasRemaining()) {
            val length = buffer.getInt(buffer.position() + 12)
            readLineGroup(buffer.slice().order(ByteOrder.LITTLE_ENDIAN))
            buffer.position(buffer.position() + length)
        }
    }

    private fun readLineGroup(group: ByteBuffer) {
        val firstLine = group.getInt(8)
        val firstRun = firstLine + 64 * group.getInt(16)
        val firstGlyph = firstRun + 32 * group.getInt(20)
        val firstOffset = firstGlyph + 8 * group.getInt(24)
        for (line in firstLine until firstRun step 64) {
            lines +=
                Line(
                    start = group.getInt(line + 28),
                    baseline = group.getFloat(line + 8),
                    height = group.getFloat(line + 4),
                    right = group.getFloat(line + 24),
                )
        }
        for (run in firstRun until firstGlyph step 32) {
            val hasOffsets = group.get(run + 5).toInt() and 1 != 0
            repeat(group.getInt(run + 24)) {
                val glyph = firstGlyph + 8 * (group.getInt(run + 20) + it)
                glyphs +=
                    Glyph(
                        font = group.getShort(run).toUShort().toInt(),
                        id = group.getShort(glyph).toUShort().toInt(),
                        x = group.getFloat(run + 8) + group.getFloat(glyph + 4),
                        y = if (hasOffsets) group.getFloat(firstOffset + 4 * (group.getInt(run + 28) + it)) else 0f,
                    )
            }
        }
    }
}
