package com.rork.markdown.touch

import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.net.Uri
import android.view.MotionEvent
import android.view.SoundEffectConstants
import android.view.ViewConfiguration
import com.rork.markdown.MarkdownTask
import com.rork.markdown.MarkdownView
import kotlin.math.hypot

/**
 * Finds the link or the box of a task that a finger touches, and tells the app about a tap on it.
 *
 * A tap opens the link that the finger landed on, also when text that arrives moved it before the
 * finger lifted. The box of a task counts only while the text up to it stays the same.
 */
internal class TextTaps(private val view: MarkdownView) {
    var linkListener: MarkdownView.OnLinkClickListener? = null
    var taskListener: MarkdownView.OnTaskClickListener? = null

    private val touchSlop = ViewConfiguration.get(view.context).scaledTouchSlop
    private val highlight = Paint()

    /** Where on the screen the finger landed, because the view itself can move under it. */
    private var startX = 0f
    private var startY = 0f

    /** The link under the finger, or `null` when it is on none or moved away. */
    private var link: TouchedLink? = null

    /** The revision of the layout in which the link has its frames. */
    private var linkRevision = 0L

    /** Whether the finger is on the box of a task, which the document remembers. */
    private var isOnTask = false

    /** Whether the touch can be a click on the view, unlike one that left a link or a box. */
    var canBeClick = true
        private set

    /** Whether the finger is on a link or a box, so that lifting it is a tap there. */
    val isPressed: Boolean
        get() = link != null || isOnTask

    /**
     * Follows a touch.
     *
     * @param canBeTap Whether the touch moves no card.
     * @return Whether the finger lifts from a link or a box, so that [tap] has something to do.
     */
    fun onTouchEvent(event: MotionEvent, canBeTap: Boolean): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                cancel()
                canBeClick = true
                startX = event.rawX
                startY = event.rawY
                val isMainButton = event.buttonState and OTHER_BUTTONS == 0
                if (isMainButton) press(event.x, event.y)
            }
            MotionEvent.ACTION_MOVE, MotionEvent.ACTION_UP -> if (hasMoved(event)) leave()
            MotionEvent.ACTION_POINTER_DOWN, MotionEvent.ACTION_CANCEL -> leave()
        }
        if (!canBeTap || !view.isEnabled) cancel()
        return isPressed && event.actionMasked == MotionEvent.ACTION_UP
    }

    /** Opens the link that the finger lifts from, or tells the app about the task. */
    fun tap() {
        val document = view.document ?: return
        val link = link
        val markerStart = if (isOnTask) document.core.releaseTask() else null
        isOnTask = false
        cancel()
        if (link != null) {
            view.playSoundEffect(SoundEffectConstants.CLICK)
            val uri = Uri.parse(link.destination)
            if (linkListener?.onLinkClick(view, uri) != true) view.context.openLink(uri)
        } else if (markerStart != null) {
            view.playSoundEffect(SoundEffectConstants.CLICK)
            val task = MarkdownTask(markerStart until markerStart + MARKER_LENGTH, document.text)
            taskListener?.onTaskClick(view, task)
        }
    }

    /** Forgets what the finger is on, so that lifting it does nothing. */
    fun cancel() {
        if (link != null) view.invalidate()
        link = null
        if (isOnTask) view.document?.core?.pressTask(null)
        isOnTask = false
    }

    /** Ends a touch on a link or a box, after which it is no click on the view either. */
    fun leave() {
        if (isPressed) canBeClick = false
        cancel()
    }

    /** Returns whether a click at a point of the view would do something. */
    fun reactsAt(x: Float, y: Float): Boolean =
        view.isEnabled && (linkAt(x, y) != null || taskAt(x, y) != null)

    /** Marks the pressed link, on a canvas that starts at the top left corner of the text. */
    fun draw(canvas: Canvas) {
        val link = link ?: return
        if (view.document?.core?.revision != linkRevision) return
        for (frame in link.frames) canvas.drawRect(frame, highlight)
    }

    /** Returns whether the finger went farther from where it landed than a tap can. */
    private fun hasMoved(event: MotionEvent): Boolean {
        val left = startX - (event.rawX - event.x)
        val top = startY - (event.rawY - event.y)
        val isFar = { x: Float, y: Float -> hypot(x - left, y - top) > touchSlop }
        return isFar(event.x, event.y) ||
            (0 until event.historySize).any {
                isFar(event.getHistoricalX(it), event.getHistoricalY(it))
            }
    }

    private fun press(x: Float, y: Float) {
        val core = view.document?.core ?: return
        link = linkAt(x, y)
        if (link != null) {
            linkRevision = core.revision
            highlight.color = highlightColor()
            view.invalidate()
            return
        }
        val markerStart = taskAt(x, y) ?: return
        core.pressTask(markerStart)
        isOnTask = true
    }

    /** Returns the link at a point of the view, unless its address is empty. */
    private fun linkAt(x: Float, y: Float): TouchedLink? {
        val core = view.document?.core?.takeIf { view.drawsText } ?: return null
        val card = view.cardAt(x, y)
        val offset = card?.let(view::offset) ?: 0
        val link = core.linkAt(view.textX(x), view.textY(y), card, offset)
        return link?.takeIf { it.destination.isNotEmpty() }
    }

    /** Returns the offset of the marker of the task whose box a finger at a point means. */
    private fun taskAt(x: Float, y: Float): Int? {
        val core = view.document?.core?.takeIf { view.drawsText } ?: return null
        if (taskListener == null) return null
        val shortestSide = SHORTEST_SIDE * view.resources.displayMetrics.density
        val reach =
            floatArrayOf(shortestSide, view.paddingLeft.toFloat(), view.paddingRight.toFloat())
        val card = view.cardAt(x, y)
        val offset = card?.let(view::offset) ?: 0
        return core.taskAt(view.textX(x), view.textY(y), reach, card, offset)
    }

    private fun highlightColor(): Int {
        val attributes = intArrayOf(android.R.attr.textColorHighlight)
        val values = view.context.obtainStyledAttributes(attributes)
        return values.getColor(0, Color.TRANSPARENT).also { values.recycle() }
    }

    private companion object {
        /** The mouse buttons that open a menu or do something else than a tap. */
        const val OTHER_BUTTONS = MotionEvent.BUTTON_SECONDARY or MotionEvent.BUTTON_TERTIARY

        /** The shortest side of the area of a box in dp, which Android asks of all controls. */
        const val SHORTEST_SIDE = 48

        /** The length of the marker of a task, such as `[ ]`. */
        const val MARKER_LENGTH = 3
    }
}
