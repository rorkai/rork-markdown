package com.example.markdown.demo

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.text.TextDirectionHeuristics
import android.text.TextPaint
import android.view.View
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.widget.Button
import android.widget.LinearLayout
import com.rork.markdown.MarkdownCode
import com.rork.markdown.MarkdownCodeBlockRenderer
import kotlin.math.ceil

/** Draws the blocks in the language `chart` as bars, with a line such as `Nara: 12` for each bar. */
internal class ChartRenderer : MarkdownCodeBlockRenderer<ChartView> {
    /** The long charts that the reader opened, which stay open when they come back to the screen. */
    private val opened = HashSet<MarkdownCode>()

    override fun drawsBlocks(language: String?): Boolean = language == "chart"

    override fun onCreateView(context: Context): ChartView = ChartView(context)

    override fun onBindView(view: ChartView, code: MarkdownCode) {
        view.layoutDirection =
            if (code.isRightToLeft) View.LAYOUT_DIRECTION_RTL else View.LAYOUT_DIRECTION_LOCALE
        view.show(readBars(code.text), isOpen = code in opened) { opened += code }
    }
}

/** Whether the first letter of some code is one of a script from right to left. */
internal val MarkdownCode.isRightToLeft: Boolean
    get() = TextDirectionHeuristics.FIRSTSTRONG_LTR.isRtl(text, 0, text.length)

/** Reads the bars of a chart, of which each line has one. */
internal fun readBars(text: String): List<ChartBar> =
    text.lines().mapNotNull { line ->
        val value = line.substringAfterLast(':').trim().toFloatOrNull() ?: return@mapNotNull null
        ChartBar(line.substringBeforeLast(':').trim(), value)
    }

/** How many bars a chart shows at first. */
internal const val FIRST_BARS = 4

/** A bar of a chart. */
internal class ChartBar(val name: String, val value: Float) {
    override fun toString(): String = "$name ${value.toString().removeSuffix(".0")}"
}

/** Shows some bars, and a button for the rest of them. */
internal class ChartView(context: Context) : LinearLayout(context) {
    private val bars = BarsView(context)
    private val button = Button(context)

    init {
        orientation = VERTICAL
        setBackgroundResource(R.drawable.chart)
        addView(bars, LayoutParams(LayoutParams.MATCH_PARENT, WRAP_CONTENT))
        val margin = (12 * resources.displayMetrics.density).toInt()
        val params = LayoutParams(WRAP_CONTENT, WRAP_CONTENT)
        params.setMargins(margin, 0, margin, margin)
        addView(button, params)
    }

    /** Shows a chart, where [onOpen] runs once the reader wants to see all of its bars. */
    fun show(all: List<ChartBar>, isOpen: Boolean, onOpen: () -> Unit) {
        val rest = if (isOpen) 0 else maxOf(all.size - FIRST_BARS, 0)
        bars.bars = all.dropLast(rest)
        button.visibility = if (rest > 0) VISIBLE else GONE
        button.text = resources.getQuantityString(R.plurals.more_bars, rest, rest)
        button.setOnClickListener {
            onOpen()
            show(all, isOpen = true, onOpen)
        }
    }
}

/** Draws some bars below each other, each with its name above it. */
private class BarsView(context: Context) : View(context) {
    private val text =
        TextPaint(Paint.ANTI_ALIAS_FLAG).apply {
            textSize = 14 * resources.displayMetrics.density * resources.configuration.fontScale
            color = context.getColor(R.color.ink)
        }
    private val fill = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = context.getColor(R.color.accent) }
    private val padding = 16 * resources.displayMetrics.density
    private val barHeight = 10 * resources.displayMetrics.density
    private val rowHeight = text.fontSpacing + 2 * barHeight

    var bars: List<ChartBar> = emptyList()
        set(value) {
            field = value
            contentDescription = value.joinToString()
            requestLayout()
            invalidate()
        }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val height = ceil(2 * padding + bars.size * rowHeight - barHeight).toInt()
        setMeasuredDimension(MeasureSpec.getSize(widthMeasureSpec), height)
    }

    override fun onDraw(canvas: Canvas) {
        val room = width - 2 * padding
        val longest = bars.maxOfOrNull(ChartBar::value) ?: return
        val isRightToLeft = layoutDirection == LAYOUT_DIRECTION_RTL
        text.textAlign = if (isRightToLeft) Paint.Align.RIGHT else Paint.Align.LEFT
        val start = if (isRightToLeft) width - padding else padding
        for ((index, bar) in bars.withIndex()) {
            val top = padding + index * rowHeight
            canvas.drawText(bar.toString(), start, top - text.fontMetrics.ascent, text)
            val length = room * bar.value / longest
            val left = if (isRightToLeft) start - length else start
            val bottom = top + text.fontSpacing + barHeight
            canvas.drawRoundRect(
                left, bottom - barHeight, left + length, bottom, barHeight / 2, barHeight / 2, fill,
            )
        }
    }
}
