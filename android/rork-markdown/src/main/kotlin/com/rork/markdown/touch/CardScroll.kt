package com.rork.markdown.touch

import android.graphics.Canvas
import android.graphics.Matrix
import android.os.Build
import android.view.GestureDetector
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.widget.OverScroller
import com.rork.markdown.MarkdownView
import com.rork.markdown.drawing.CardOffsets
import com.rork.markdown.drawing.CardScrollBar
import com.rork.markdown.drawing.CardStretch
import com.rork.markdown.drawing.DocumentPlaces.Card
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.roundToInt
import kotlin.math.sign

/**
 * Scrolls the cards of a view sideways, with a finger, in the fling after it and with a wheel.
 *
 * The first direction of a finger decides what it scrolls. Until then, the views around the text
 * leave a touch on a wide card alone. A list would otherwise take every fast swipe that is not
 * exactly level. A drag past the end of a card stretches its content, unless a view around the text
 * takes that touch, such as a pager.
 */
internal class CardScroll(private val view: MarkdownView) :
    GestureDetector.SimpleOnGestureListener() {
    private val scroller = OverScroller(view.context)
    private val touchSlop = ViewConfiguration.get(view.context).scaledTouchSlop

    /** The distance after which a pager around the text would have taken a touch. */
    private val pagingSlop = ViewConfiguration.get(view.context).scaledPagingTouchSlop

    /** What finds the gestures, which a view that Android creates on another thread cannot have. */
    private val detector by
        lazy(LazyThreadSafetyMode.NONE) {
            GestureDetector(view.context, this).apply {
                setIsLongpressEnabled(false)
                setOnDoubleTapListener(null)
            }
        }

    /** What stretches the card at its ends. */
    val stretch: CardStretch by lazy(LazyThreadSafetyMode.NONE) { CardStretch(view.context) }

    private val scrollBar by lazy(LazyThreadSafetyMode.NONE) { CardScrollBar(view) }

    /** The id of the card that a finger touched last, or `null` when it touched no wide one. */
    private var cardId: Card.Id? = null

    /** Whether the finger that touched the card is still down. */
    private var isTouched = false
    private var isDragging = false

    /** Maps the screen to the view as it lay when the finger landed, because it can move under it. */
    private val fromScreen = Matrix()

    /** The part of a pixel that the finger moved the card by and that it cannot show. */
    private var rest = 0f

    /** How far the fling had scrolled the card in the latest frame. */
    private var flung = 0

    /** Whether a card ever moved, before which the view needs neither a stretch nor a scroll bar. */
    var hasMoved = false
        private set

    /** Whether the latest touch can be a tap, because it neither moved on a card nor stopped one. */
    var canBeTap = true
        private set

    /** Follows a touch, and returns whether it is on a card that is wide enough to scroll. */
    fun onTouchEvent(event: MotionEvent): Boolean {
        if (event.actionMasked == MotionEvent.ACTION_DOWN) startTouch(event)
        if (cardId == null) return false
        findGesture(event)
        if (event.actionMasked in LAST_ACTIONS) {
            isTouched = false
            release()
        }
        return true
    }

    /**
     * Scrolls the card under a wheel that turns sideways or while the Shift key is down, and returns
     * whether the card moved.
     */
    fun onWheel(event: MotionEvent): Boolean {
        if (event.actionMasked != MotionEvent.ACTION_SCROLL) return false
        if (!event.isFromSource(InputDevice.SOURCE_CLASS_POINTER)) return false
        val isShifted = event.metaState and KeyEvent.META_SHIFT_ON != 0
        val sideways = event.getAxisValue(MotionEvent.AXIS_HSCROLL)
        val steps =
            if (isShifted && sideways == 0f) {
                -event.getAxisValue(MotionEvent.AXIS_VSCROLL)
            } else {
                sideways
            }
        val card = view.cardAt(event.x, event.y) ?: return false
        if (steps == 0f || !canScroll(card, steps)) return false
        scroller.forceFinished(true)
        val factor = ViewConfiguration.get(view.context).scaledHorizontalScrollFactor
        val place = view.offset(card) + (steps * factor).roundToInt()
        moveTo(card, place.coerceIn(view.offsets(card)))
        return true
    }

    /** Draws the scroll bar over the text, which has a height in pixels. */
    fun drawBar(offsets: CardOffsets, textHeight: Int, canvas: Canvas) {
        if (hasMoved) scrollBar.draw(offsets, textHeight, canvas) { view.cards }
    }

    /** Moves a card that a fling still scrolls to its place in the next frame. */
    fun continueFling() {
        if (!scroller.computeScrollOffset()) return
        val card = card() ?: return stop()
        val place = view.offset(card) + scroller.currX - flung
        flung = scroller.currX
        val range = view.offsets(card)
        moveTo(card, place.coerceIn(range))
        if (place !in range) {
            val velocity = scroller.currVelocity.roundToInt()
            scroller.forceFinished(true)
            if (canStretch()) stretch.absorb(card, place > range.last, velocity)
        }
        view.postInvalidateOnAnimation()
    }

    /** Leaves the cards where they are, and the rest of the touch to the views around the text. */
    fun stop() {
        scroller.forceFinished(true)
        release()
        if (isTouched) offerTouch()
        cardId = null
        isTouched = false
        isDragging = false
    }

    /** Forgets the cards of a document that the view no longer shows. */
    fun reset() {
        stop()
        endStretch()
        hasMoved = false
    }

    /**
     * Ends the stretch of a card at once, for a canvas without hardware acceleration.
     *
     * Such a canvas cannot stretch, and Android lets a stretch go back only while it draws it.
     */
    fun endStretch() {
        if (hasMoved) stretch.finish()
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
            if (abs(event.x - start.x) > pagingSlop) keepTouch()
            drag(card, distanceX)
        } else if (
            abs(event.x - start.x) > abs(event.y - start.y) &&
                (canScroll(card, distanceX) || canStretch())
        ) {
            isDragging = true
            if (!canScroll(card, distanceX)) offerTouch()
            rest = 0f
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
        if (!canScroll(card, -velocityX)) return false
        flung = 0
        scroller.fling(0, 0, -velocityX.roundToInt(), 0, -FAR, FAR, 0, 0)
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
        val card = view.cardAt(event.x, event.y)?.takeIf { view.offsets(it).run { first < last } }
        canBeTap = scroller.isFinished || card?.id != cardId
        stop()
        cardId = card?.id
        isTouched = card != null
        if (card == null) return
        fromScreen.reset()
        view.transformMatrixToGlobal(fromScreen)
        fromScreen.invert(fromScreen)
        if (stretch.hold(card)) canBeTap = false
        keepTouch()
    }

    private fun card(): Card? = view.cards.find { it.id == cardId }

    /** Returns whether a card can scroll on in the direction of a distance. */
    private fun canScroll(card: Card, distance: Float): Boolean {
        val (offset, range) = view.offset(card) to view.offsets(card)
        return if (distance < 0) offset > range.first else offset < range.last
    }

    private fun keepTouch() {
        view.parent?.requestDisallowInterceptTouchEvent(true)
    }

    /** Lets the views around the text take the rest of the touch. */
    private fun offerTouch() {
        view.parent?.requestDisallowInterceptTouchEvent(false)
    }

    /** Moves a card with the finger, and stretches it by what goes past its end. */
    private fun drag(card: Card, distance: Float) {
        val range = view.offsets(card)
        val (first, last) = range.first.toFloat() to range.last.toFloat()
        val position = view.offset(card) + rest
        val target = position + stretch.undo(card, distance)
        val next = target.coerceIn(first, last)
        if (next != position) keepTouch()
        if (target != next && canStretch()) stretch.pull(card, target - next)
        val offset = next.roundToInt()
        rest = next - offset
        moveTo(card, offset)
    }

    private fun moveTo(card: Card, offset: Int) {
        hasMoved = true
        view.scroll(card, offset)
        scrollBar.show(card)
    }

    /** Lets a stretched card go back to its size. */
    private fun release() {
        if (!hasMoved || stretch.isFinished) return
        stretch.release()
        view.postInvalidateOnAnimation()
    }

    /** Whether a card stretches past its end, as the scrolling views do from Android 12 on. */
    private fun canStretch(): Boolean =
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.S &&
            view.overScrollMode != View.OVER_SCROLL_NEVER

    private companion object {
        val LAST_ACTIONS = setOf(MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL)

        /** A distance in pixels that no fling covers, because the card ends it at its own ends. */
        const val FAR = 1_000_000_000
    }
}
