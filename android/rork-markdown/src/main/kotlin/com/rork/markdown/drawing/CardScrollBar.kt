package com.rork.markdown.drawing

import android.graphics.Canvas
import android.graphics.drawable.Drawable
import android.view.View
import android.view.animation.AnimationUtils
import com.rork.markdown.drawing.DocumentPlaces.Card
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * The scroll bar of the card that moved last.
 *
 * It lies at the bottom of a table or of code, but below a formula, whose glyphs reach down to the
 * edge of its card. It looks as the theme of the app wants it, and it fades out a moment after the last move, as
 * the scroll bars of Android do.
 */
internal class CardScrollBar(private val view: View) {
    private val thumb: Drawable? = run {
        val names = intArrayOf(android.R.attr.scrollbarThumbHorizontal)
        val style = view.context.obtainStyledAttributes(names)
        style.getDrawable(0)?.mutate().also { style.recycle() }
    }
    private var cardId: Card.Id? = null
    private var movedAt = 0L
    private val startFade = Runnable { view.invalidate() }

    /** Shows the bar on a card that moves. */
    fun show(card: Card) {
        cardId = card.id
        movedAt = AnimationUtils.currentAnimationTimeMillis()
        view.postInvalidateOnAnimation()
    }

    /**
     * Draws the bar while it shows, and asks for the frames in which it fades out.
     *
     * @param textHeight The height of the text, below which nothing shows.
     * @param cards Returns the cards on the screen, which only a bar that shows asks for.
     */
    fun draw(offsets: CardOffsets, textHeight: Int, canvas: Canvas, cards: () -> List<Card>) {
        val thumb = thumb ?: return
        val id = cardId ?: return
        val rest = movedAt + view.scrollBarDefaultDelayBeforeFade -
            AnimationUtils.currentAnimationTimeMillis()
        val opacity = 1 + min(rest, 0).toFloat() / max(view.scrollBarFadeDuration, 1)
        if (opacity <= 0) {
            cardId = null
            return
        }
        view.removeCallbacks(startFade)
        if (rest > 0) view.postDelayed(startFade, rest) else view.postInvalidateOnAnimation()
        val card = cards().find { it.id == id } ?: return

        val range = offsets.range(card)
        val (first, last) = range.first to range.last
        val track = card.frame.width() - 2 * card.radius
        val size = view.scrollBarSize
        val length = max(track * card.frame.width() / (card.frame.width() + last - first), 2f * size)
        val part = (offsets[card] - first).toFloat() / max(last - first, 1)
        val left = card.frame.left + card.radius + part * (track - length)
        val space = if (card.id.formula >= 0) size else 0
        val bottom = min(card.frame.bottom.roundToInt() + space, textHeight)
        thumb.setBounds(left.roundToInt(), bottom - size, (left + length).roundToInt(), bottom)
        thumb.alpha = (opacity * 255).roundToInt()
        thumb.draw(canvas)
    }
}
