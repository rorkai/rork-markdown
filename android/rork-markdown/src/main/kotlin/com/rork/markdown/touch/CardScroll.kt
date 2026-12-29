package com.rork.markdown.touch

import android.graphics.Matrix
import android.view.GestureDetector
import android.view.MotionEvent
import android.view.ViewConfiguration
import android.widget.OverScroller
import com.rork.markdown.MarkdownView
import com.rork.markdown.drawing.DocumentPlaces.Card
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.roundToInt
import kotlin.math.sign

/**
 * Scrolls the cards of a view sideways, with a finger and in the fling after it.
 *
 * The first direction of a finger decides what it scrolls. Until then, the views around the text
 * leave a touch on a wide card alone. A list would otherwise take every fast swipe that is not
 * exactly level.
 */
internal class CardScroll(private val view: MarkdownView) :
    GestureDetector.SimpleOnGestureListener() {
    private val scroller = OverScroller(view.context)
    private val touchSlop = ViewConfiguration.get(view.context).scaledTouchSlop

    /** What finds the gestures, which a view that Android creates on another thread cannot have. */
    private val detector by
        lazy(LazyThreadSafetyMode.NONE) {
            GestureDetector(view.context, this).apply {
                setIsLongpressEnabled(false)
                setOnDoubleTapListener(null)
            }
        }

    /** The id of the card that a finger touched last, or `null` when it touched no wide one. */
    private var cardId: Card.Id? = null

    /** Whether the finger that touched the card is still down. */
    private var isTouched = false
    private var isDragging = false

    /** Maps the screen to the view as it lay when the finger landed, because it can move under it. */
    private val fromScreen = Matrix()

    /** Where the dragged card is, with the part of a pixel that it cannot show. */
    private var position = 0f

    /** Whether the latest touch can be a tap, because it neither moved on a card nor stopped one. */
    var canBeTap = true
        private set

    /** Follows a touch, and returns whether it is on a card that is wide enough to scroll. */
    fun onTouchEvent(event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_DOWN) startTouch(event)
        if (cardId == null) return false
        findGesture(event)
        if (event.actionMasked in LAST_ACTIONS) isTouched = false
        return true
    }

    /** Moves a card that a fling still scrolls to its place in the next frame. */
    fun continueFling() {
        if (!scroller.computeScrollOffset()) return
        val card = card() ?: return stop()
        view.scroll(card, scroller.currX)
        view.postInvalidateOnAnimation()
    }

    /** Leaves the cards where they are, and the rest of the touch to the views around the text. */
    fun stop() {
        scroller.forceFinished(true)
        if (isTouched) view.parent?.requestDisallowInterceptTouchEvent(false)
        cardId = null
        isTouched = false
        isDragging = false
    }

    override fun onDown(event: MotionEvent): Boolean = true

    override fun onScroll(
        start: MotionEvent?,
        event: MotionEvent,
        distanceX: Float,
        distanceY: Float,
    ): Boolean {
        canBeTap = false
        val card = card()
        if (card == null || start == null) {
            stop()
        } else if (isDragging) {
            drag(card, distanceX)
        } else if (
            abs(event.x - start.x) > abs(event.y - start.y) && canScroll(card, distanceX)
        ) {
            isDragging = true
            position = view.offset(card).toFloat()
            drag(card, distanceX.sign * max(abs(distanceX) - touchSlop, 0f))
        } else {
            stop()
        }
        return isDragging
    }

    override fun onFling(
        start: MotionEvent?,
        event: MotionEvent,
        velocityX: Float,
        velocityY: Float,
    ): Boolean {
        val card = card()?.takeIf { isDragging } ?: return false
        val (first, last) = card.offsets.first to card.offsets.last
        scroller.fling(view.offset(card), 0, -velocityX.roundToInt(), 0, first, last, 0, 0)
        view.postInvalidateOnAnimation()
        return true
    }

    /**
     * Looks for a gesture in where the finger is on the screen.
     *
     * A finger that stays there while the page moves the view neither scrolls a card nor gives up its
     * tap.
     */
    private fun findGesture(event: MotionEvent) {
        val toStartPlace = Matrix().also(view::transformMatrixToGlobal)
        toStartPlace.postConcat(fromScreen)
        val gesture = MotionEvent.obtain(event)
        gesture.transform(toStartPlace)
        detector.onTouchEvent(gesture)
        gesture.recycle()
    }

    private fun startTouch(event: MotionEvent) {
        val card = view.cardAt(event.x, event.y)?.takeIf { it.offsets.first < it.offsets.last }
        canBeTap = scroller.isFinished || card?.id != cardId
        stop()
        cardId = card?.id
        isTouched = card != null
        fromScreen.reset()
        view.transformMatrixToGlobal(fromScreen)
        fromScreen.invert(fromScreen)
        if (isTouched) view.parent?.requestDisallowInterceptTouchEvent(true)
    }

    private fun card(): Card? = view.cards.find { it.id == cardId }

    /** Returns whether a card can scroll on in the direction of a distance. */
    private fun canScroll(card: Card, distance: Float): Boolean {
        val offset = view.offset(card)
        return if (distance < 0) offset > card.offsets.first else offset < card.offsets.last
    }

    private fun drag(card: Card, distance: Float) {
        val (first, last) = card.offsets.first.toFloat() to card.offsets.last.toFloat()
        position = (position + distance).coerceIn(first, last)
        view.scroll(card, position.roundToInt())
    }

    private companion object {
        val LAST_ACTIONS = setOf(MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL)
    }
}
