package com.rork.markdown.selection

import android.annotation.SuppressLint
import android.graphics.Canvas
import android.graphics.Rect
import android.graphics.drawable.Drawable
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.WindowManager
import android.widget.PopupWindow
import kotlin.math.max
import kotlin.math.roundToInt

/**
 * A handle at an end of a selection, which lies in a small window of its own like that of a
 * `TextView`.
 *
 * It can therefore reach out of the view, and a touch on it does not reach the views around the
 * text.
 *
 * @param canBeHeld Returns whether a finger can take the handle, which it cannot while another finger
 *   holds the other one.
 * @param onDrag Runs when a finger takes the handle, moves it or lifts, with the place on the
 *   screen that the handle then points at.
 */
@SuppressLint("ViewConstructor")
internal class SelectionHandle(
    private val textView: View,
    private val canBeHeld: () -> Boolean,
    private val onDrag: (action: Int, x: Float, y: Float) -> Unit,
) : View(textView.context) {
    private val popup =
        PopupWindow(this).apply {
            isSplitTouchEnabled = true
            isClippingEnabled = false
            windowLayoutType = WindowManager.LayoutParams.TYPE_APPLICATION_SUB_PANEL
            width = WindowManager.LayoutParams.WRAP_CONTENT
            height = WindowManager.LayoutParams.WRAP_CONTENT
            setBackgroundDrawable(null)
            animationStyle = 0
            enterTransition = null
            exitTransition = null
        }
    private val drawables =
        listOf(android.R.attr.textSelectHandleLeft, android.R.attr.textSelectHandleRight)
            .map(::drawable)
    private val shortestSide = (SHORTEST_SIDE * resources.displayMetrics.density).roundToInt()
    private val location = IntArray(2)

    /** What the handle covers in the window. */
    private val frame = Rect()

    /** Whether the handle hangs to the left of the selection. */
    private var isAtLeft = true

    /** How far the finger is from the place that the handle points at. */
    private var touchX = 0f
    private var touchY = 0f

    /** The finger that holds the handle, while others can touch it too. */
    private var pointer = 0

    /** Whether a finger holds the handle. */
    var isHeld = false
        private set

    private val drawable: Drawable?
        get() = drawables[if (isAtLeft) 0 else 1]

    /** How far the handle reaches below its line, which is less than the area that takes a finger. */
    val drawnHeight: Int
        get() = drawables.maxOf { it?.intrinsicHeight ?: 0 }

    /** How far the place that the handle points at is from the left edge of the handle. */
    private val hotspot: Int
        get() {
            val drawn = drawable?.intrinsicWidth ?: 0
            return if (isAtLeft) measuredWidth - drawn / 4 else drawn / 4
        }

    /** Shows the handle at a place in the text view, which is the lower end of a caret. */
    fun show(x: Int, y: Int, isAtLeft: Boolean) {
        if (this.isAtLeft != isAtLeft) {
            this.isAtLeft = isAtLeft
            invalidate()
        }
        measure(MeasureSpec.UNSPECIFIED, MeasureSpec.UNSPECIFIED)
        val place = textView.placeInWindow(x.toFloat(), y.toFloat())
        val left = place.x.roundToInt() - hotspot
        val top = place.y.roundToInt()
        frame.set(left, top, left + measuredWidth, top + measuredHeight)
        if (popup.isShowing) {
            popup.update(left, top, -1, -1)
        } else {
            popup.showAtLocation(textView, Gravity.NO_GRAVITY, left, top)
        }
    }

    fun hide() {
        isHeld = false
        if (popup.isShowing) popup.dismiss()
    }

    /** Stops to draw the handle where it covers the magnifier, while a finger can still move it. */
    fun makeRoomFor(magnifier: Rect?) {
        val isCovering = magnifier != null && Rect.intersects(frame, magnifier)
        visibility = if (isCovering) INVISIBLE else VISIBLE
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val drawable = drawable
        setMeasuredDimension(
            max(drawable?.intrinsicWidth ?: 0, shortestSide),
            max(drawable?.intrinsicHeight ?: 0, shortestSide),
        )
    }

    override fun onDraw(canvas: Canvas) {
        val drawable = drawable ?: return
        val left = if (isAtLeft) width - drawable.intrinsicWidth else 0
        drawable.setBounds(
            left,
            0,
            left + drawable.intrinsicWidth,
            drawable.intrinsicHeight,
        )
        drawable.draw(canvas)
    }

    /**
     * Moves the end of the selection with the finger.
     *
     * The finger is below the line that the handle points at, so the place that counts is in the
     * middle of that line's last few pixels.
     */
    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(event: MotionEvent): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                if (!canBeHeld()) return false
                isHeld = true
                pointer = event.getPointerId(0)
                getLocationOnScreen(location)
                touchX = event.rawX - location[0] - hotspot
                touchY = event.rawY - location[1] + LIFT * resources.displayMetrics.density
            }
            MotionEvent.ACTION_POINTER_UP ->
                if (event.getPointerId(event.actionIndex) == pointer) letGo()
            MotionEvent.ACTION_CANCEL -> letGo()
        }
        if (!isHeld) return true
        if (event.actionMasked == MotionEvent.ACTION_UP) isHeld = false
        val index = event.findPointerIndex(pointer)
        if (index < 0) return true
        onDrag(event.actionMasked, event.getRawX(index) - touchX, event.getRawY(index) - touchY)
        return true
    }

    /** Ends the drag without another place, because a canceled touch can come without its finger. */
    private fun letGo() {
        if (!isHeld) return
        isHeld = false
        onDrag(MotionEvent.ACTION_UP, 0f, 0f)
    }

    private fun drawable(attribute: Int): Drawable? {
        val values = context.obtainStyledAttributes(intArrayOf(attribute))
        return values.getDrawable(0).also { values.recycle() }
    }

    private companion object {
        /** The shortest side of the area that takes a finger in dp, as in a `TextView`. */
        const val SHORTEST_SIDE = 40

        /** How far above the end of its line a handle points in dp, so that it finds that line. */
        const val LIFT = 4
    }
}
