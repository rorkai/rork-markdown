package com.rork.markdown.touch

import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RectF
import android.view.KeyEvent
import android.view.View
import com.rork.markdown.MarkdownView
import com.rork.markdown.core.CoreDocument
import com.rork.markdown.drawing.CodeRows
import com.rork.markdown.drawing.Heights
import com.rork.markdown.drawing.highlightColor
import com.rork.markdown.drawing.pressedColor
import com.rork.markdown.frames.bringIntoSight
import com.rork.markdown.frames.scrollPage
import com.rork.markdown.images.PlacedImage
import java.nio.ByteBuffer

/** Where a key moves the focus, which the core names by its place in this list. */
internal enum class FocusStep {
    FIRST,
    LAST,
    NEXT,
    PREVIOUS,
    UP,
    DOWN,
    LEFT,
    RIGHT,
}

/**
 * What has the focus of a keyboard, which is a stop or the box of the task that the stop starts.
 *
 * `Target` in `crates/rork-markdown-android/src/document/keyboard.rs` describes the [code].
 */
@JvmInline
internal value class FocusTarget(val code: Int) {
    /** The number of the stop. */
    val stop: Int
        get() = code shr 1

    /** Whether the focus is on the box and not on a link beside it in the same stop. */
    val isBox: Boolean
        get() = code and 1 == 1
}

/**
 * What marks the part of the text with the focus, in pixels from the top left corner of the text.
 *
 * `Document::focus_mark` in `crates/rork-markdown-android/src/document/keyboard.rs` describes the
 * bytes.
 */
internal class FocusMark(bytes: ByteArray) {
    /** Whether the mark surrounds the box of a task and does not lie behind text. */
    val isBox: Boolean

    /** The left and the right edge of the whole part, as they are before its table scrolls. */
    val columns: IntRange

    /** What the reader sees of the part unless it is above or below the screen, line after line. */
    val frames: List<RectF>

    /** The id of the code that the button copies, or `null` for anything else than a button. */
    val button: CodeRows.Id?

    init {
        val rest = ByteBuffer.wrap(bytes)
        val kind = rest.getInt()
        fun length() = rest.getInt().toFloat()
        isBox = kind == BOX
        columns = rest.getInt()..rest.getInt()
        frames = List(rest.getInt()) { RectF(length(), length(), length(), length()) }
        button = if (kind == BUTTON) CodeRows.Id(rest.getLong(), rest.getLong()) else null
    }

    private companion object {
        const val BOX = 1
        const val BUTTON = 2
    }
}

/**
 * Moves the focus of a keyboard through what reacts to a tap, such as links, and marks the part that
 * has it.
 *
 * Android knows which view has the focus, and this class which part of its text. The core finds the
 * part that a key goes to. A touch never gives the focus to a part, because a text field would lose
 * it.
 */
internal class KeyboardFocus(private val view: MarkdownView, private val taps: TextTaps) {
    /** The part with the focus, or `null` when the whole view or nothing has it. */
    var focused: FocusTarget? = null

    /** The part on which a key that taps is down. */
    private var pressed: FocusTarget? = null

    /**
     * Whether the page still scrolls to the part, which takes a layout of Compose some frames.
     *
     * It ends once the reader saw the part. If they scroll away from it later, an arrow key goes on
     * from what they see.
     */
    private var isComing = false

    /** Whether the part has to come into sight again, for example because its text had no layout. */
    private var isShowWaiting = false

    /** What the reader saw at the latest key that scrolled the page, and where the key pointed. */
    private var page: Pair<FocusStep, Rect>? = null
    private val show = Runnable(::showFocused)
    private val passOn = Runnable(::passOnFocus)

    private var mark: FocusMark? = null
    private val highlight = Paint()

    private val core: CoreDocument?
        get() = view.document?.core?.takeIf { view.drawsText }

    /**
     * Returns whether the view can take a focus that comes from a direction, which needs a part that
     * reacts there.
     *
     * A view that the app made clickable takes it as a whole, and so does one with a selection.
     */
    fun canTakeFocus(direction: Int): Boolean =
        view.isFocusableInTouchMode || view.isClickable ||
            !view.isInTouchMode && (focused != null || next(stepInto(direction)) != null)

    /**
     * Gives the focus of the view to a part of it, or takes it from there.
     *
     * A `ListView` scrolls toward the end of a long row after it gave the row the focus, so the part
     * has to come into sight once more.
     *
     * The Meta key with Tab jumps out of a group of controls, and Android then gives the focus to the
     * first `ViewGroup` that is focusable. It does not ask with `requestFocus`, so a text without a
     * part to go to passes the focus on.
     */
    fun onFocusChanged(hasFocus: Boolean, direction: Int) {
        if (!hasFocus) {
            if (!view.isTemporarilyDetached) leave()
            return
        }
        val isWhole = view.isClickable || view.textSelection.isShown || view.isInTouchMode
        if (focused != null || isWhole) return
        isShowWaiting = move(stepInto(direction))
        if (focused == null) view.post(passOn)
    }

    /**
     * Gives the focus to the next view outside such a group, unless the text has something to go to
     * by now.
     */
    private fun passOnFocus() {
        if (!view.isFocused || canTakeFocus(View.FOCUS_FORWARD)) return
        val below = view.rootView.getFocusables(View.FOCUS_DOWN).dropWhile { it !== view }.drop(1)
        val next = below.firstOrNull { other ->
            generateSequence(other) { it.parent as? View }.none(View::isKeyboardNavigationCluster)
        }
        if (next?.requestFocus(View.FOCUS_DOWN) != true) view.clearFocus()
    }

    /** Forgets the part with the focus. */
    fun leave() {
        focused = null
        pressed = null
        isComing = false
        isShowWaiting = false
        page = null
        view.removeCallbacks(show)
        view.removeCallbacks(passOn)
        view.invalidate()
    }

    /**
     * Moves the focus with Tab and the arrow keys, and starts a tap with Enter, the center key and
     * Space.
     *
     * Without a part to go to, an arrow key scrolls the page as long as the text goes on. Any other
     * key is left to the views around this one, which can give the focus to another view.
     */
    fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        if (!view.isEnabled || view.textSelection.isFocusBorrowed) return false
        if (keyCode in TAP_KEYS) {
            if (focused == null || !event.hasNoModifiers()) return false
            if (event.repeatCount == 0) {
                pressed = focused
                event.startTracking()
            }
            return true
        }
        val step = step(keyCode, event) ?: return false
        if (move(step)) {
            view.textSelection.clear()
            return true
        }
        if (step != FocusStep.UP && step != FocusStep.DOWN) return false
        return scrollPage(step, isHeld = event.repeatCount > 0)
    }

    /**
     * Scrolls the page, unless the key before this one did not move it.
     *
     * A layout of Compose around the text can be one that does not scroll. The key then has to reach
     * what comes after the text. One that scrolls does so in a later frame, which a key that is held
     * down does not wait for. While the page still scrolls to the part with the focus, a key changes
     * nothing.
     */
    private fun scrollPage(step: FocusStep, isHeld: Boolean): Boolean {
        val visible = Rect()
        if (!view.getLocalVisibleRect(visible)) return false
        if (!isHeld && page == step to visible) return false
        page = step to visible
        return isComing || view.scrollPage(visible, isDown = step == FocusStep.DOWN)
    }

    /** Opens the menu of the link with the focus. */
    fun onKeyLongPress(keyCode: Int): Boolean {
        val target = focused?.takeIf { keyCode in TAP_KEYS && it == pressed } ?: return false
        return !target.isBox && view.textNodes.openLinkMenu(target.stop)
    }

    /**
     * Does what a tap on the part with the focus does.
     *
     * If the reader scrolled it out of sight, it only comes back, because they could not know what
     * they tap.
     */
    fun onKeyUp(keyCode: Int, event: KeyEvent): Boolean {
        val target = pressed?.takeIf { keyCode in TAP_KEYS } ?: return false
        pressed = null
        if (event.isCanceled || !event.isTracking || target != focused) return true
        if (isOnScreen()) view.textNodes.click(target.stop, target.isBox) else showFocused()
        return true
    }

    /** Notes whether a frame shows the part with the focus, which otherwise comes into sight now. */
    fun followFrame() {
        if (isComing) isComing = !isOnScreen()
        if (isShowWaiting) view.post(show)
    }

    /** Marks the part with the focus, on a canvas that starts at the top left corner of the text. */
    fun draw(heights: Heights, canvas: Canvas) {
        val mark = findMark().also { mark = it } ?: return
        if (mark.button != null) return taps.codeButtons.drawPressed(mark.button, heights, canvas)
        highlight.color = view.context.highlightColor()
        for (frame in mark.frames) {
            if (mark.isBox) frame.inset(-frame.width() / BOX_SPACE, -frame.height() / BOX_SPACE)
            canvas.drawRect(frame, highlight)
        }
    }

    /** Returns what marks an image that has the focus or lies in a link with it, or `null`. */
    fun markOf(place: PlacedImage): Paint? {
        val mark = mark?.takeIf { it.button == null } ?: return null
        val (x, y) = place.frame.exactCenterX() to place.frame.exactCenterY()
        if (mark.frames.none { it.contains(x, y) }) return null
        return taps.pressedImage.apply { color = view.context.pressedColor() }
    }

    private fun findMark(): FocusMark? {
        if (focused == null) return null
        view.textNodes.follow()
        val target = focused ?: return null
        return core?.focusMark(target, view.scrolledCards())
    }

    /**
     * Returns the left and the right edge of the part with the focus as they are before its table
     * scrolls, or `null` when a stop does not have the focus.
     */
    fun columnsOf(stop: Int): IntRange? =
        if (stop == focused?.stop) findMark()?.columns else null

    /** Returns where the mark is in the view, or `null` without one or while its table hides it. */
    fun frame(): Rect? {
        val frames = findMark()?.frames.orEmpty()
        val whole = RectF(frames.firstOrNull() ?: return null)
        for (frame in frames) whole.union(frame)
        whole.offset(view.viewX(0).toFloat(), view.viewY(0).toFloat())
        return Rect().also(whole::roundOut)
    }

    /** Returns whether the reader sees the mark, which a table can have scrolled away. */
    private fun isOnScreen(): Boolean {
        val frame = frame() ?: return false
        val visible = Rect()
        if (!view.getLocalVisibleRect(visible)) return false
        frame.offset(view.scrollX, view.scrollY)
        return Rect.intersects(visible, frame)
    }

    /**
     * Moves the focus to another part, and returns whether there is one.
     *
     * The page can have scrolled since the latest frame, and an arrow key starts from what the reader
     * sees now.
     */
    private fun move(step: FocusStep): Boolean {
        view.beforeLayoutChange()
        val next = next(step) ?: return false
        focused = next
        isComing = true
        page = null
        showFocused()
        view.textNodes.onKeyboardFocus(next.stop)
        view.invalidate()
        return true
    }

    /**
     * Returns the part that a step goes to, or `null` without one.
     *
     * A view without a layout has no height yet, so nothing counts as below its edge.
     */
    private fun next(step: FocusStep): FocusTarget? {
        val core = core ?: return null
        view.textNodes.follow()
        val (tasks, images) = (taps.taskListener != null) to (taps.imageListener != null)
        val height = view.textY(view.height.toFloat()).toInt()
        val bottom = if (view.isLaidOut) height else Int.MAX_VALUE
        val cards = view.scrolledCards()
        return core.nextFocus(focused, isComing, step, bottom, tasks, images, cards)
    }

    private fun showFocused() {
        val stop = focused?.stop ?: return
        isShowWaiting = !view.textNodes.scrollTable(stop)
        val frame = frame() ?: view.textNodes.frame(stop) ?: return
        frame.offset(view.scrollX, view.scrollY)
        view.bringIntoSight(frame)
    }

    private companion object {
        val TAP_KEYS =
            setOf(
                KeyEvent.KEYCODE_ENTER,
                KeyEvent.KEYCODE_NUMPAD_ENTER,
                KeyEvent.KEYCODE_DPAD_CENTER,
                KeyEvent.KEYCODE_SPACE,
            )

        /** The part of the side of a box that its mark reaches past it. */
        const val BOX_SPACE = 4

        fun step(keyCode: Int, event: KeyEvent): FocusStep? {
            val isBack = event.hasModifiers(KeyEvent.META_SHIFT_ON)
            if (keyCode == KeyEvent.KEYCODE_TAB && isBack) return FocusStep.PREVIOUS
            if (!event.hasNoModifiers()) return null
            return when (keyCode) {
                KeyEvent.KEYCODE_TAB -> FocusStep.NEXT
                KeyEvent.KEYCODE_DPAD_UP -> FocusStep.UP
                KeyEvent.KEYCODE_DPAD_DOWN -> FocusStep.DOWN
                KeyEvent.KEYCODE_DPAD_LEFT -> FocusStep.LEFT
                KeyEvent.KEYCODE_DPAD_RIGHT -> FocusStep.RIGHT
                else -> null
            }
        }

        /** Returns the step into a view whose focus comes from a direction. */
        fun stepInto(direction: Int): FocusStep =
            when (direction) {
                View.FOCUS_FORWARD -> FocusStep.FIRST
                View.FOCUS_BACKWARD -> FocusStep.LAST
                View.FOCUS_UP -> FocusStep.UP
                else -> FocusStep.DOWN
            }
    }
}
