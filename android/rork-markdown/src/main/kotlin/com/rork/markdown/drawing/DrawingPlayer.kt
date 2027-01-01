package com.rork.markdown.drawing

import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.os.Build
import com.rork.markdown.text.AndroidFont
import com.rork.markdown.text.FontState
import com.rork.markdown.text.GlyphFonts
import com.rork.markdown.text.MathFont
import com.rork.markdown.text.SizedFont
import java.nio.ByteBuffer
import kotlin.math.max

/**
 * Draws what a [Drawing] holds.
 *
 * @param drawsText Whether it draws each glyph as a text of one character of [GlyphFonts], because
 *   the canvas takes glyphs only from Android 12 on. Both ways give the same pixels.
 */
internal class DrawingPlayer(
    private val fonts: FontState,
    private val colors: DocumentColors,
    private val drawsText: Boolean = Build.VERSION.SDK_INT < Build.VERSION_CODES.S,
) {
    /** With linear metrics, Android leaves out the hints of a font for a text, but not for a glyph. */
    private val glyphPaint =
        Paint(Paint.ANTI_ALIAS_FLAG or Paint.SUBPIXEL_TEXT_FLAG).apply {
            isLinearText = !drawsText
            strokeJoin = Paint.Join.ROUND
        }
    private val shapePaint =
        Paint(Paint.ANTI_ALIAS_FLAG).apply {
            strokeCap = Paint.Cap.ROUND
            strokeJoin = Paint.Join.ROUND
        }
    private val uprightLinePaint = Paint()
    private val character = CharArray(2)
    private val outlines = if (colors.outlinesText) TextOutlines(this, colors) else null

    /** Whether glyphs have outlines, so that there is something in every layer below them. */
    val outlinesText: Boolean
        get() = outlines != null

    /** Some glyphs of one font and one color, which lie on one line from left to right. */
    class Glyphs(
        val color: Int,
        val font: SizedFont,
        val ids: IntArray,
        val places: FloatArray,
    ) {
        /** Whether they are in the font of formulas. */
        val isFormula: Boolean
            get() = font.font == null
    }

    /**
     * Draws a layer of a drawing.
     *
     * The outlines of glyphs and the boxes behind them belong to the background. The color behind
     * code in a text lies between the two, as in a `TextView`.
     *
     * @return Whether everything is drawn, as for the bytes of a layer.
     */
    fun draw(drawing: Drawing, layer: Drawing.Layer, canvas: Canvas): Boolean {
        val outlines = outlines
        if (outlines == null || layer == Drawing.Layer.CONTENT) return draw(drawing[layer], canvas)
        draw(drawing[layer], canvas) { it != ColorRole.CODE_SPAN_BACKGROUND }
        outlines.drawBoxes(drawing[Drawing.Layer.CONTENT], canvas)
        draw(drawing[layer], canvas) { it == ColorRole.CODE_SPAN_BACKGROUND }
        outlines.drawOutlines(drawing[Drawing.Layer.CONTENT], canvas)
        return true
    }

    /**
     * Draws a layer, whose bytes go from the position of the buffer to its end.
     *
     * A window does not wait for the font of formulas on Android 10 and 11, so that the text around
     * them shows at once. A picture waits, because nothing draws it again.
     *
     * @param draws Whether it draws what has a color, by the number of the color.
     * @return Whether everything is drawn. If not, [MathFont.openGlyphs] tells when the formulas can
     *   follow.
     */
    fun draw(drawing: ByteBuffer, canvas: Canvas, draws: (Int) -> Boolean = { true }): Boolean {
        var isWhole = true
        while (drawing.hasRemaining()) {
            val kind = drawing.getInt()
            if (kind != MOVE && !draws(drawing.getInt(drawing.position()))) {
                skip(kind, drawing)
                continue
            }
            when (kind) {
                GLYPHS -> if (!drawGlyphs(drawing, canvas)) isWhole = false
                RECTANGLE -> drawRectangle(drawing, canvas)
                LINE -> drawLine(drawing, canvas)
                UPRIGHT_LINES -> drawUprightLines(drawing, canvas)
                SIDES -> drawSides(drawing, canvas)
                MOVE -> canvas.translate(drawing.getFloat(), drawing.getFloat())
                else -> error("The core drew something of the unknown kind $kind.")
            }
        }
        return isWhole
    }

    /** Calls [action] with all glyphs of a layer. */
    fun forEachGlyphs(drawing: ByteBuffer, action: (Glyphs) -> Unit) {
        var right = 0f
        var down = 0f
        while (drawing.hasRemaining()) {
            when (val kind = drawing.getInt()) {
                GLYPHS -> action(readGlyphs(drawing, right, down))
                MOVE -> {
                    right += drawing.getFloat()
                    down += drawing.getFloat()
                }
                else -> skip(kind, drawing)
            }
        }
    }

    /** Goes past the numbers of something that has a color. */
    private fun skip(kind: Int, drawing: ByteBuffer) {
        val start = drawing.position()
        fun number(index: Int) = drawing.getInt(start + Int.SIZE_BYTES * index)
        val count =
            when (kind) {
                GLYPHS -> 3 + 3 * number(2)
                RECTANGLE -> 7
                LINE -> 3 + 2 * number(2)
                UPRIGHT_LINES -> 5 + number(1)
                SIDES -> 8
                else -> error("The core drew something of the unknown kind $kind.")
            }
        drawing.position(start + Int.SIZE_BYTES * count)
    }

    /** Reads some glyphs, whose places move to the right and down. */
    private fun readGlyphs(drawing: ByteBuffer, right: Float = 0f, down: Float = 0f): Glyphs {
        val color = drawing.getInt()
        val font = fonts.font(drawing.getInt())
        val count = drawing.getInt()
        val ids = IntArray(count) { drawing.getInt() }
        val places =
            FloatArray(2 * count) { drawing.getFloat() + if (it % 2 == 0) right else down }
        return Glyphs(color, font, ids, places)
    }

    /** Draws the glyphs of one font, and returns whether the font was there. */
    private fun drawGlyphs(drawing: ByteBuffer, canvas: Canvas): Boolean {
        val glyphs = readGlyphs(drawing)
        glyphPaint.color = colors[glyphs.color]
        return drawGlyphs(glyphs, canvas)
    }

    /** Draws only an outline of some glyphs, half of whose width lies outside them. */
    fun drawOutline(glyphs: Glyphs, color: Int, width: Float, canvas: Canvas) {
        glyphPaint.color = color
        glyphPaint.style = Paint.Style.STROKE
        glyphPaint.strokeWidth = width
        drawGlyphs(glyphs, canvas)
        glyphPaint.style = Paint.Style.FILL
    }

    private fun drawGlyphs(glyphs: Glyphs, canvas: Canvas): Boolean {
        val (ids, places) = glyphs.ids to glyphs.places
        val font = glyphs.font
        glyphPaint.textSize = font.size
        glyphPaint.hinting = if (font.font == null) Paint.HINTING_OFF else Paint.HINTING_ON
        glyphPaint.isFakeBoldText = font.font?.isMadeBolder == true
        glyphPaint.textSkewX = if (font.font?.isSlanted == true) AndroidFont.SLANT else 0f
        if (!drawsText && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            canvas.drawGlyphs(ids, 0, places, 0, ids.size, font.opened, glyphPaint)
            return true
        }
        if (font.font == null && canvas.isHardwareAccelerated && !MathFont.hasGlyphs) return false
        glyphPaint.typeface = font.glyphs ?: return true
        for (index in ids.indices) {
            Character.toChars(GlyphFonts.FIRST_CHARACTER + ids[index], character, 0)
            val x = places[2 * index]
            val y = places[2 * index + 1]
            canvas.drawTextRun(character, 0, 2, 0, 2, x, y, false, glyphPaint)
        }
        return true
    }

    private fun drawRectangle(drawing: ByteBuffer, canvas: Canvas) {
        shapePaint.color = colors[drawing.getInt()]
        val radius = drawing.getFloat()
        val lineWidth = drawing.getFloat()
        val frame = frameOf(drawing)
        shapePaint.style = Paint.Style.FILL
        if (lineWidth == 0f) return canvas.drawRoundRect(frame, radius, radius, shapePaint)
        val inside = RectF(frame).apply { inset(lineWidth, lineWidth) }
        val rest = max(radius - lineWidth, 0f)
        canvas.drawDoubleRoundRect(frame, radius, radius, inside, rest, rest, shapePaint)
    }

    private fun frameOf(drawing: ByteBuffer): RectF {
        val (left, top, right, bottom) = List(4) { drawing.getFloat() }
        return RectF(left, top, right, bottom)
    }

    private fun drawLine(drawing: ByteBuffer, canvas: Canvas) {
        shapePaint.color = colors[drawing.getInt()]
        shapePaint.style = Paint.Style.STROKE
        shapePaint.strokeWidth = drawing.getFloat()
        val path = Path()
        repeat(drawing.getInt()) { index ->
            val x = drawing.getFloat()
            val y = drawing.getFloat()
            if (index == 0) path.moveTo(x, y) else path.lineTo(x, y)
        }
        canvas.drawPath(path, shapePaint)
    }

    private fun drawUprightLines(drawing: ByteBuffer, canvas: Canvas) {
        uprightLinePaint.color = colors[drawing.getInt()]
        val count = drawing.getInt()
        uprightLinePaint.strokeWidth = drawing.getFloat()
        val top = drawing.getFloat()
        val bottom = drawing.getFloat()
        val ends = FloatArray(4 * count)
        for (line in ends.indices step 4) {
            val x = drawing.getFloat()
            ends[line] = x
            ends[line + 1] = top
            ends[line + 2] = x
            ends[line + 3] = bottom
        }
        canvas.drawLines(ends, uprightLinePaint)
    }

    /**
     * Draws the lines along some sides of a rectangle, whose round corners cut off their ends.
     *
     * All lines are one shape, so a color with some transparency gets no darker where two of them
     * meet.
     */
    private fun drawSides(drawing: ByteBuffer, canvas: Canvas) {
        shapePaint.color = colors[drawing.getInt()]
        shapePaint.style = Paint.Style.FILL
        val sides = drawing.getInt()
        val radius = drawing.getFloat()
        val width = drawing.getFloat()
        val frame = frameOf(drawing)
        val lines = Path()
        fun add(side: Int, cut: RectF.() -> Unit) {
            if (sides and side != 0) lines.addRect(RectF(frame).apply(cut), Path.Direction.CW)
        }
        add(LEFT) { right = left + width }
        add(TOP) { bottom = top + width }
        add(RIGHT) { left = right - width }
        add(BOTTOM) { top = bottom - width }
        val box = Path().apply { addRoundRect(frame, radius, radius, Path.Direction.CW) }
        lines.op(box, Path.Op.INTERSECT)
        canvas.drawPath(lines, shapePaint)
    }

    private companion object {
        const val GLYPHS = 0
        const val RECTANGLE = 1
        const val LINE = 2
        const val UPRIGHT_LINES = 3
        const val MOVE = 4
        const val SIDES = 5

        const val LEFT = 1
        const val TOP = 2
        const val RIGHT = 4
        const val BOTTOM = 8
    }
}
