package com.rork.markdown.touch

import android.animation.ValueAnimator
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.os.Build
import android.os.SystemClock
import android.view.HapticFeedbackConstants
import android.view.SoundEffectConstants
import android.view.accessibility.AccessibilityManager
import com.rork.markdown.MarkdownView
import com.rork.markdown.drawing.CodeRows
import com.rork.markdown.drawing.Drawing
import com.rork.markdown.drawing.DrawingPlayer
import com.rork.markdown.drawing.FadingFrame
import com.rork.markdown.drawing.Heights
import com.rork.markdown.drawing.pressedColor
import com.rork.markdown.selection.copyText
import kotlin.math.roundToInt

/** Tells the time, and runs work after some of it. A test can bring one that it moves by itself. */
internal interface Clock {
    /** The time in milliseconds since a start that never changes. */
    val now: Long

    /** Runs some work on the main thread after a number of milliseconds. */
    fun runAfter(milliseconds: Long, work: () -> Unit)
}

/**
 * The buttons in the rows above code, which copy it and then show a check mark for a while.
 *
 * The core knows where the buttons are and what a copy has. A button belongs to one block of the
 * text, so a check mark moves with its block and goes away with it.
 */
internal class CodeButtons(private val view: MarkdownView) {
    /** The time from which a check mark shows until it goes, on the clock since the start. */
    private class CheckMark(val start: Long, val end: Long) {
        /** Returns how much of it shows, where 0 is nothing and 1 all of it. */
        fun opacity(now: Long, fade: Long): Float =
            when {
                now < start + fade -> (now - start).toFloat() / fade
                now < end -> 1f
                now < end + fade -> 1 - (now - end).toFloat() / fade
                else -> 0f
            }

        fun isFading(now: Long, fade: Long): Boolean =
            now < start + fade || now in end until end + fade
    }

    private val checkMarks = HashMap<CodeRows.Id, CheckMark>()

    /** The clock that the check marks follow. */
    var clock: Clock = DeviceClock()

    /** What to do when a check mark starts to show or to go, or `null` for nothing. */
    var onChange: (() -> Unit)? = null
    private val pressedColor = Paint()

    /** The button under the finger, or `null` without one. */
    var pressed: CodeRows.Id? = null
        set(value) {
            if (value == field) return
            field = value
            view.invalidate()
        }

    /** How long one symbol takes to become the other, which is no time without animations. */
    private val fade: Long
        get() = if (ValueAnimator.areAnimatorsEnabled()) FADE else 0

    /** Returns the button that a finger at a point of the view means. */
    fun at(x: Float, y: Float): CodeRows.Id? {
        val core = view.document?.core?.takeIf { view.drawsText }
        return core?.codeButtonAt(view.textX(x), view.textY(y))
    }

    /**
     * Copies the code below a button, and shows a check mark on the button.
     *
     * A block without any code leaves the clipboard as it is.
     */
    fun copy(button: CodeRows.Id) {
        val code = view.document?.core?.code(button).orEmpty()
        view.playSoundEffect(SoundEffectConstants.CLICK)
        if (code.isEmpty() || !view.context.copyText(code, null)) return
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            view.performHapticFeedback(HapticFeedbackConstants.CONFIRM)
        }
        val now = clock.now
        val shown = checkMarks[button]?.opacity(now, fade) ?: 0f
        checkMarks.values.removeAll { now >= it.end + fade }
        val time = shownTime()
        checkMarks[button] = CheckMark(now - (shown * fade).toLong(), now + time)
        showChange()
        clock.runAfter(time, ::showChange)
    }

    private fun showChange() {
        view.invalidate()
        onChange?.invoke()
    }

    /** Returns whether a button shows a check mark, because it copied its code just now. */
    fun isCopied(button: CodeRows.Id): Boolean =
        checkMarks[button]?.let { clock.now < it.end } == true

    /** Forgets all buttons, for a text whose blocks can have the ids of the ones so far. */
    fun startOver() {
        pressed = null
        checkMarks.clear()
    }

    /**
     * Draws the symbols in some heights, on a canvas that starts at the top left of the text.
     *
     * @param fades How much of the new content shows, or `null` when all of it does.
     */
    fun draw(heights: Heights, player: DrawingPlayer, fades: FadingFrame?, canvas: Canvas) {
        val rows = rows(heights) ?: return
        val now = clock.now
        for (row in rows.rows) {
            val checkMark = checkMarks[row.id]
            val opacity = checkMark?.opacity(now, fade) ?: 0f
            val card = fades?.opacityOfCard(row.id.block) ?: 1f
            canvas.withSymbol(row, card * (1 - opacity)) {
                player.draw(rows.copy[Drawing.Layer.CONTENT], it)
            }
            canvas.withSymbol(row, card * opacity) {
                player.draw(rows.copied[Drawing.Layer.CONTENT], it)
            }
            if (checkMark?.isFading(now, fade) == true) view.postInvalidateOnAnimation()
        }
    }

    /**
     * Marks a button that is pressed or has the focus, on a canvas that starts at the top left of the
     * text.
     */
    fun drawPressed(button: CodeRows.Id, heights: Heights, canvas: Canvas) {
        val rows = rows(heights) ?: return
        val row = rows.rows.find { it.id == button } ?: return
        pressedColor.color = view.context.pressedColor()
        val card = Path()
        card.addRoundRect(row.card, rows.radius, rows.radius, Path.Direction.CW)
        val outside = canvas.save()
        canvas.clipPath(card)
        canvas.drawRect(row.button, pressedColor)
        canvas.restoreToCount(outside)
    }

    private fun rows(heights: Heights): CodeRows? =
        view.document?.core?.codeRows(heights.top, heights.bottom)

    /**
     * Draws a symbol of a button, on a canvas that starts at its top left corner.
     *
     * A card can be narrower than the symbol, which then ends at the edge of the card.
     */
    private inline fun Canvas.withSymbol(
        row: CodeRows.Row,
        opacity: Float,
        draw: (Canvas) -> Unit,
    ) {
        if (opacity <= 0) return
        val (left, top) = row.symbol.left to row.symbol.top
        val alpha = (255 * opacity).roundToInt()
        val outside = if (opacity < 1) saveLayerAlpha(row.symbol, alpha) else save()
        clipRect(row.card)
        translate(left, top)
        draw(this)
        restoreToCount(outside)
    }

    /** Returns how long a check mark shows, which is longer for a reader who asked for that. */
    private fun shownTime(): Long {
        val manager = view.context.getSystemService(AccessibilityManager::class.java)
        val time = manager?.getRecommendedTimeoutMillis(
            SHOWN_TIME,
            AccessibilityManager.FLAG_CONTENT_ICONS,
        )
        return (time ?: SHOWN_TIME).toLong()
    }

    private inner class DeviceClock : Clock {
        override val now: Long
            get() = SystemClock.uptimeMillis()

        override fun runAfter(milliseconds: Long, work: () -> Unit) {
            view.postDelayed(work, milliseconds)
        }
    }

    private companion object {
        /** How long a check mark shows in milliseconds. */
        const val SHOWN_TIME = 2_500

        /** How long one symbol takes to become the other in milliseconds. */
        const val FADE = 150L
    }
}
