package com.rork.markdown.drawing

import android.annotation.TargetApi
import android.content.Context
import android.graphics.RecordingCanvas
import android.os.Build
import android.widget.EdgeEffect
import com.rork.markdown.drawing.DocumentPlaces.Card

/**
 * Stretches the content of a card that a finger or a fling moves past one of its ends, as the
 * scrolling views of Android do.
 *
 * Distances are in pixels and positive toward the right end of the content.
 */
@TargetApi(Build.VERSION_CODES.S)
internal class CardStretch(context: Context) {
    private val left = EdgeEffect(context)
    private val right = EdgeEffect(context)
    private var card: Card? = null

    /** Whether a finger holds the stretch, which then changes only when the finger moves. */
    private var isHeld = false

    /** Whether the content neither is stretched nor was so a moment ago. */
    val isFinished: Boolean
        get() = left.isFinished && right.isFinished

    /** Returns whether the content of a card is stretched or was so a moment ago. */
    fun holds(card: Card): Boolean = card.id == this.card?.id && !isFinished

    /** Holds the stretch of a card where it is, and returns whether the card has one. */
    fun hold(card: Card): Boolean {
        if (!holds(card)) return false
        val stretched = listOf(left, right).filter { it.distance != 0f }
        for (edge in stretched) edge.onPullDistance(0f, MIDDLE)
        isHeld = stretched.isNotEmpty()
        return isHeld
    }

    /** Undoes a stretch at the end behind a distance, and returns what remains of the distance. */
    fun undo(card: Card, distance: Float): Float {
        if (!holds(card)) return distance
        val width = card.frame.width()
        return if (distance > 0) {
            distance + left.onPullDistance(-distance / width, MIDDLE) * width
        } else {
            distance - right.onPullDistance(distance / width, MIDDLE) * width
        }
    }

    /** Stretches the content of a card by a distance past its end. */
    fun pull(card: Card, distance: Float) {
        follow(card)
        isHeld = true
        val part = distance / card.frame.width()
        if (part > 0) right.onPullDistance(part, MIDDLE) else left.onPullDistance(-part, MIDDLE)
    }

    /** Stretches the content of a card that reached its end with a velocity in pixels per second. */
    fun absorb(card: Card, isAtRight: Boolean, velocity: Int) {
        follow(card)
        isHeld = false
        (if (isAtRight) right else left).onAbsorb(velocity)
    }

    /** Lets the content go back to its size. */
    fun release() {
        isHeld = false
        left.onRelease()
        right.onRelease()
    }

    /**
     * Stretches the render node that a canvas records.
     *
     * @return Whether the next frame stretches it in another way, also when no finger moves.
     */
    fun draw(canvas: RecordingCanvas): Boolean {
        val (width, height) = canvas.width to canvas.height
        left.setSize(height, width)
        right.setSize(height, width)
        val untouched = canvas.save()
        canvas.rotate(-90f)
        canvas.translate(-height.toFloat(), 0f)
        val isLeftMoving = left.draw(canvas)
        canvas.restoreToCount(untouched)
        canvas.save()
        canvas.rotate(90f)
        canvas.translate(0f, -width.toFloat())
        val isRightMoving = right.draw(canvas)
        canvas.restoreToCount(untouched)
        return !isHeld && (isLeftMoving || isRightMoving)
    }

    /** Ends the stretch at once. */
    fun finish() {
        left.finish()
        right.finish()
        card = null
        isHeld = false
    }

    private fun follow(card: Card) {
        if (card.id != this.card?.id) finish()
        this.card = card
    }

    private companion object {
        /** Where a finger pulls an edge, which only matters for the glow of earlier versions. */
        const val MIDDLE = 0.5f
    }
}
