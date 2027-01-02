package com.rork.markdown.selection

import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.PointF
import android.graphics.Rect
import android.graphics.RectF
import android.os.Build
import android.view.HapticFeedbackConstants
import android.view.InputDevice
import android.view.KeyEvent
import android.view.Menu
import android.view.MenuItem
import android.view.MotionEvent
import android.view.View
import android.view.ViewConfiguration
import android.window.OnBackInvokedCallback
import android.window.OnBackInvokedDispatcher
import com.rork.markdown.MarkdownSelection
import com.rork.markdown.MarkdownSelectionAction
import com.rork.markdown.MarkdownView
import com.rork.markdown.R
import com.rork.markdown.core.CoreDocument
import com.rork.markdown.drawing.Heights
import com.rork.markdown.drawing.highlightColor
import com.rork.markdown.touch.LinkPress
import com.rork.markdown.touch.shareText
import java.util.Collections
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min

/**
 * The text that the reader selects in a view, with its handles and its toolbar.
 *
 * It behaves like the selection of a `TextView`. The core decides what is selected, and this class
 * passes it the touches and shows the result.
 */
internal class TextSelection(private val view: MarkdownView) : SelectionToolbar.Selection {
    /**
     * Whether the reader can select text.
     *
     * A composable sets it again with each update, which must not end a press on a link.
     */
    var isEnabled = true
        set(value) {
            if (value == field) return
            field = value
            if (!value) {
                forgetTouch()
                clear()
            }
        }

    val toolbar = SelectionToolbar(view, this)

    /**
     * The entries that the app adds to the menus.
     *
     * A composable passes new ones many times in a second while text arrives. A menu that is open
     * finds the action of an entry when the reader chooses it, so it changes only with the titles.
     */
    override var actions: List<MarkdownSelectionAction> = emptyList()
        set(value) {
            val hasNewTitles = field.map { it.title } != value.map { it.title }
            field = Collections.unmodifiableList(ArrayList(value))
            if (!hasNewTitles) return
            toolbar.followActions()
            clickItems?.follow(field, canShare)
        }

    /** The entries of the app in the menu of the latest right click on selected text. */
    private var clickItems: SelectionActionItems? = null
    private val touchSlop = ViewConfiguration.get(view.context).scaledTouchSlop
    private val doubleTapSlop = ViewConfiguration.get(view.context).scaledDoubleTapSlop
    private val longPress = Runnable(::startLongPress)
    private val edgeScroll = EdgeScroll(view) { moveEnd() }
    val magnifier = SelectionMagnifier(view)
    private val paint = Paint()
    private val visible = Rect()

    /** The handles at the start and at the end, which are made for the first selection. */
    private val handles: List<SelectionHandle> by
        lazy(LazyThreadSafetyMode.NONE) { listOf(false, true).map(::handle) }

    /** Whether anything is selected, as far as the view shows it. */
    var isShown = false
        private set
    private var areas: SelectionAreas? = null

    /** Whether the latest touch is still where it began, so that it can be a tap or a long press. */
    private var isPressed = false

    /** Whether a finger or a mouse selects text until it lifts. */
    var isSelecting = false
        private set

    /** Whether the app used a long press, so that the rest of the touch does nothing. */
    private var isUsed = false

    /** Whether the app already got the long press of this touch and left it to the view. */
    private var wasOffered = false

    /** Whether the view could take the focus before the selection needed it. */
    private var earlierFocusable = View.FOCUSABLE_AUTO
    private var wasFocusableInTouchMode = false

    /** Whether the view has the focus only for the selection, although the app lets it take none. */
    val isFocusBorrowed: Boolean
        get() = isShown && earlierFocusable == View.NOT_FOCUSABLE

    /** Gives the back gesture of Android 13 and later back to the app. */
    private var releaseBack: (() -> Unit)? = null

    /** The finger of the latest press, while others can touch the view too. */
    private var pointer = 0

    /** Whether the latest press came from a mouse, also when it selects nothing. */
    private var isMousePress = false

    /** Whether the selection came from a mouse, which needs no handles. */
    private var isFromMouse = false

    /** The place of the latest press on the screen. */
    private var pressX = 0f
    private var pressY = 0f

    /** When the latest touch ended, from which the pause before the next tap counts. */
    private var releaseTime = 0L

    /** Whether the menu that opens belongs to a right click on the text. */
    private var isMenuOfClick = false

    /** The place on the screen that the finger last moved an end of the selection to. */
    private var dragX = 0f
    private var dragY = 0f

    /**
     * How many taps came to this place one after the other, with the press as the last of them.
     *
     * A finger starts anew after a double tap, as in a `TextView`, so that two double taps in a row
     * both select a word. A mouse goes on to a triple click.
     */
    private var tapCount = 0

    private val core: CoreDocument?
        get() = view.document?.core?.takeIf { view.drawsText }

    /** Whether the view shows text that the reader can select. */
    val canSelect: Boolean
        get() = isEnabled && view.isEnabled && core != null

    /** Whether nobody else gets the touch. */
    val hasTouch: Boolean
        get() = isSelecting || isUsed

    /** Whether the touch can still become a selection, for which the view has to get all of it. */
    val waitsForTouch: Boolean
        get() = isPressed

    /** Whether a mouse is pressed, which selects text when it moves and scrolls no card. */
    val waitsForMouse: Boolean
        get() = isPressed && isMousePress

    /** Whether any text is selected. */
    val hasText: Boolean
        get() = view.document?.core?.let { it.selectedPart != SelectedPart.NOTHING } ?: false

    override val holdsEverything: Boolean
        get() = core?.selectedPart == SelectedPart.EVERYTHING

    override val hasTextToCopy: Boolean
        get() = core?.hasTextToCopy == true

    override val canShare: Boolean
        get() = core?.let { it.hasTextToCopy && it.copyFits(LONGEST_SHARED_TEXT) } == true

    /** Returns the selected text in a format, or `null` without a selection. */
    fun text(format: CopyFormat): String? {
        return if (hasText) view.document?.core?.selectedText(format) else null
    }

    /**
     * Follows a touch, and returns whether it selects text, so that nobody else gets it.
     *
     * A double tap still clicks the view twice, as it does in a `TextView`.
     *
     * @param canBeTap Whether the touch moves no card.
     * @param isOnTarget Whether a tap would open a link or check a task, so that it is no part of a
     *   double tap.
     * @param link The link under the finger or the right click, or `null` without one. Its menu opens
     *   also when the reader cannot select text.
     */
    fun onTouchEvent(
        event: MotionEvent,
        canBeTap: Boolean,
        isOnTarget: Boolean,
        link: LinkPress?,
    ): Boolean {
        if (!canSelect && link == null && !isUsed) {
            leave()
            return false
        }
        if (!canBeTap && !hasTouch) leave()
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> press(event, isOnTarget, link)
            MotionEvent.ACTION_MOVE -> move(event)
            MotionEvent.ACTION_POINTER_DOWN -> if (!hasTouch) leave()
            MotionEvent.ACTION_POINTER_UP -> liftFinger(event)
            MotionEvent.ACTION_CANCEL, MotionEvent.ACTION_UP -> {
                if (event.actionMasked == MotionEvent.ACTION_UP) move(event)
                val (hadTouch, wasSelecting) = hasTouch to isSelecting
                val isTap = isPressed && event.actionMasked == MotionEvent.ACTION_UP
                releaseTime = event.eventTime
                if (isTap) forgetTouch() else leave()
                if (wasSelecting) showControls() else if (isTap) clear()
                if (wasSelecting && isTap && tapCount > 1 && view.isClickable) view.performClick()
                return hadTouch
            }
        }
        return hasTouch
    }

    /** Notes that the app got a long press, and whether it did something. */
    fun onLongClick(isUsed: Boolean) {
        wasOffered = true
        if (isUsed) forgetTouch()
    }

    /** Ends the selection when the back key or Escape comes up, and keeps it from the app. */
    fun onKeyPreIme(keyCode: Int, event: KeyEvent): Boolean {
        val isBack = keyCode == KeyEvent.KEYCODE_BACK || keyCode == KeyEvent.KEYCODE_ESCAPE
        if (!isBack || !isShown) return false
        val state = view.keyDispatcherState ?: return false
        if (event.action == KeyEvent.ACTION_DOWN && event.repeatCount == 0) {
            state.startTracking(event, view)
        } else if (event.action == KeyEvent.ACTION_UP) {
            state.handleUpEvent(event)
            if (event.isTracking && !event.isCanceled) clear()
        }
        return true
    }

    /** Copies the text with the key of a keyboard that is made for it. */
    fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        val isCopy = keyCode == KeyEvent.KEYCODE_COPY && event.hasNoModifiers()
        if (!isCopy || !hasText) return false
        copy()
        return true
    }

    /** Selects all of the text with Ctrl+A, and copies the selection with Ctrl+C. */
    fun onKeyShortcut(keyCode: Int, event: KeyEvent): Boolean {
        if (!event.hasModifiers(KeyEvent.META_CTRL_ON) || !canSelect || !hasText) return false
        when (keyCode) {
            KeyEvent.KEYCODE_A -> selectAll()
            KeyEvent.KEYCODE_C -> copy()
            else -> return false
        }
        return true
    }

    /**
     * Adds the commands for the text to the menu of a right click.
     *
     * A long press can open a menu of the app, which gets none of them.
     */
    fun onCreateContextMenu(menu: Menu) {
        if (!isMenuOfClick) return
        val hasTextToCopy = hasTextToCopy
        val canShare = canShare
        if (hasTextToCopy) menu.addCommand(android.R.id.copy, android.R.string.copy, 'c', ::copy)
        if (canShare) menu.addCommand(android.R.id.shareText, R.string.markdown_share, null, ::share)
        if (!hasTextToCopy || !holdsEverything) {
            menu.addCommand(android.R.id.selectAll, android.R.string.selectAll, 'a', ::selectAll)
        }
        if (!hasTextToCopy) return
        val items =
            SelectionActionItems(menu, view.context.actionsOfOtherApps()) {
                it.setOnMenuItemClickListener(::runActionOf)
            }
        clickItems = items
        items.follow(actions, canShare)
    }

    private fun runActionOf(item: MenuItem): Boolean {
        clickItems?.action(item, actions)?.let(::run)
        return true
    }

    private fun Menu.addCommand(id: Int, title: Int, key: Char?, command: () -> Unit) {
        val item = add(Menu.NONE, id, Menu.NONE, title)
        if (key != null) item.setAlphabeticShortcut(key)
        item.setOnMenuItemClickListener {
            if (canSelect) command()
            true
        }
    }

    /** Ends what the finger does without a change to the selection. */
    fun forgetTouch() {
        view.removeCallbacks(longPress)
        edgeScroll.stop()
        isPressed = false
        isSelecting = false
        isUsed = false
    }

    /** Ends a touch that is no tap, so that the next one starts to count anew. */
    fun leave() {
        forgetTouch()
        tapCount = 0
    }

    /** Ends the selection, also when a finger is still changing it. */
    fun clear() {
        forgetTouch()
        view.document?.core?.clearSelection()
        follow(null)
    }

    override fun selectAll() {
        val core = core ?: return
        if (!core.select(0f, 0f, SelectionUnit.DOCUMENT, view.scrolledCards())) return
        begin()
        showControls()
    }

    /** Selects the word or the link at a point of the view, for the menu of a link. */
    fun select(place: PointF, isMouse: Boolean) {
        val core = core?.takeIf { canSelect } ?: return
        val (x, y) = view.textX(place.x) to view.textY(place.y)
        if (!core.select(x, y, SelectionUnit.WORD, view.scrolledCards())) return
        isFromMouse = isMouse
        begin()
        showControls()
    }

    /**
     * Copies the text, or tells the reader that it is too long. The clipboard keeps what it has when
     * the selection has no text.
     *
     * The selection ends with its toolbar. Without one, it stays for the next command of a mouse or
     * a keyboard.
     */
    override fun copy() {
        val text = text(CopyFormat.PLAIN_TEXT)?.takeIf(String::isNotEmpty) ?: return
        val html = text(CopyFormat.HTML)?.takeIf(String::isNotEmpty)
        if (view.context.copyText(text, html) && toolbar.isOpen) clear()
    }

    override fun share() {
        if (!canSelect) return
        val text = text(CopyFormat.PLAIN_TEXT)?.takeIf(String::isNotEmpty) ?: return
        clear()
        view.context.shareText(text)
    }

    override fun run(action: MarkdownSelectionAction) {
        if (!canSelect) return
        val text = text(CopyFormat.PLAIN_TEXT)?.takeIf(String::isNotEmpty) ?: return
        val selection = MarkdownSelection(text, text(CopyFormat.MARKDOWN) ?: return)
        clear()
        action.onClick(selection)
    }

    override fun onToolbarClosed() = clear()

    override fun frame(frame: Rect) {
        val shown = areas?.frames.orEmpty()
        if (shown.isEmpty()) return frame.set(0, -1, 0, -1)
        val bounds = RectF()
        for (area in shown) bounds.union(area)
        bounds.roundOut(frame)
        frame.offset(view.viewX(0), view.viewY(0))
        if (!isFromMouse) frame.bottom += handles.maxOf(SelectionHandle::drawnHeight)
    }

    /**
     * Shows the selection as it is in the next frame.
     *
     * Text that arrives can end it, and the handles move with the text and with the views around
     * it. A mouse that comes back to where it was pressed selects nothing for a moment, which does
     * not end the selection until the mouse lets go.
     *
     * @param heights The part of the text that the frame draws, or `null` when the view shows no
     *   text.
     */
    fun follow(heights: Heights?) {
        val core = core
        val isSelected = core != null && core.selectedPart != SelectedPart.NOTHING
        areas =
            if (isSelected && heights != null) {
                core?.selectionAreas(heights.top, heights.bottom, view.scrolledCards(heights))
            } else {
                null
            }
        if (isSelected != isShown && (isSelected || !isSelecting)) {
            isShown = isSelected
            view.setHasTransientState(isSelected)
            view.invalidate()
            if (isSelected) takeFocus() else end()
        }
        if (!isShown) return toolbar.close()
        moveHandles()
        moveMagnifier()
        for (handle in handles) handle.makeRoomFor(magnifier.frame)
        toolbar.follow()
    }

    /** Whether [draw] can color something. */
    val hasHighlight: Boolean
        get() = areas != null

    /** Colors the selected text, on a canvas that starts at the top left corner of the text. */
    fun draw(canvas: Canvas) {
        for (frame in areas?.frames.orEmpty()) canvas.drawRect(frame, paint)
    }

    private fun end() {
        magnifier.hide()
        handles.forEach(SelectionHandle::hide)
        toolbar.close()
        followBack(false)
        if (view.keyboardFocus.focused == null) view.clearFocus()
        view.isFocusableInTouchMode = wasFocusableInTouchMode
        view.focusable = earlierFocusable
    }

    /**
     * Gives the view the focus, so that it gets the back key and the selection ends once another
     * view takes the focus.
     *
     * While the reader touches the screen, the view can take the focus only with a selection.
     * Otherwise a list could scroll to it when a text field loses the focus.
     */
    private fun takeFocus() {
        followBack(true)
        earlierFocusable = view.focusable
        wasFocusableInTouchMode = view.isFocusableInTouchMode
        view.isFocusableInTouchMode = true
        view.requestFocus()
    }

    /**
     * Ends the selection with the back gesture of Android 13 and later, or no longer.
     *
     * A list can take the view out before it leaves the window, and the view then no longer finds
     * where the callback is.
     */
    private fun followBack(isShown: Boolean) {
        releaseBack?.invoke()
        releaseBack = null
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU || !isShown) return
        val dispatcher = view.findOnBackInvokedDispatcher() ?: return
        val callback = OnBackInvokedCallback(::clear)
        dispatcher.registerOnBackInvokedCallback(
            OnBackInvokedDispatcher.PRIORITY_DEFAULT,
            callback,
        )
        releaseBack = { dispatcher.unregisterOnBackInvokedCallback(callback) }
    }

    private fun press(event: MotionEvent, isOnTarget: Boolean, link: LinkPress?) {
        forgetTouch()
        wasOffered = false
        val isMouse = event.isFromSource(InputDevice.SOURCE_MOUSE)
        if (isMouse && event.buttonState and MotionEvent.BUTTON_PRIMARY == 0) {
            if (event.buttonState and MotionEvent.BUTTON_SECONDARY != 0) openMenu(event, link)
            return
        }
        if (isMouse && !canSelect) return
        val isNear = hypot(event.rawX - pressX, event.rawY - pressY) <= doubleTapSlop
        val isSoon = event.eventTime - releaseTime <= ViewConfiguration.getDoubleTapTimeout()
        val goesOn = isNear && isSoon && (isMouse || tapCount < 2)
        tapCount = if (isOnTarget) 0 else if (goesOn) tapCount + 1 else 1
        pointer = event.getPointerId(0)
        pressX = event.rawX
        pressY = event.rawY
        isPressed = true
        isMousePress = isMouse
        if (isMouse) view.parent?.requestDisallowInterceptTouchEvent(true)
        when {
            isMouse && tapCount > 2 -> start(SelectionUnit.PARAGRAPH, isMouse)
            tapCount == 2 -> start(SelectionUnit.WORD, isMouse)
            !isMouse ->
                view.postDelayed(longPress, ViewConfiguration.getLongPressTimeout().toLong())
        }
    }

    /**
     * Opens the menu of a right click, which gets the commands for the text or for the link under it.
     *
     * A click beside the selection ends it, as in a `TextView`.
     */
    private fun openMenu(event: MotionEvent, link: LinkPress?) {
        val (x, y) = view.textX(event.x) to view.textY(event.y)
        val isOnSelection = areas?.frames.orEmpty().any { it.contains(x, y) }
        if (!isOnSelection) clear()
        isFromMouse = true
        if (link != null && !isOnSelection) {
            isUsed = view.linkMenu.open(link)
        } else {
            isMenuOfClick = true
            clickItems = null
            isUsed = view.showContextMenu(event.x, event.y)
            isMenuOfClick = false
        }
        if (!isUsed) return
        view.takeTouch()
        toolbar.close()
    }

    private fun move(event: MotionEvent) {
        val index = event.findPointerIndex(pointer)
        if (index < 0) return
        val (x, y) = event.getRawX(index) to event.getRawY(index)
        if (isPressed && hypot(x - pressX, y - pressY) > touchSlop) {
            view.removeCallbacks(longPress)
            isPressed = false
            tapCount = 0
            val isMouse = event.isFromSource(InputDevice.SOURCE_MOUSE)
            if (isMouse && !isSelecting) start(SelectionUnit.CHARACTER, isMouse)
        }
        if (isSelecting && !isPressed) drag(x, y)
    }

    /** Ends the selecting when its finger lifts first, after which the others do nothing. */
    private fun liftFinger(event: MotionEvent) {
        if (!isSelecting || event.getPointerId(event.actionIndex) != pointer) return
        forgetTouch()
        isUsed = true
        showControls()
    }

    private fun startLongPress() {
        if (!isPressed || hasTouch) return
        val isTaken = !wasOffered && view.isLongClickable && view.performLongClick()
        if (isTaken || isPressed && opensLinkMenu()) {
            view.takeTouch()
            isUsed = true
            return
        }
        if (!isPressed || !canSelect) return
        tapCount = 0
        start(SelectionUnit.WORD, isMouse = false)
        if (isSelecting) view.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
    }

    private fun opensLinkMenu(): Boolean {
        val link = view.textTaps.pressedLink ?: return false
        if (!view.linkMenu.open(link)) return false
        view.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
        return true
    }

    /**
     * Selects a unit of the text under the press, from which the rest of the touch goes on.
     *
     * A press on the button above some code or on a view of the app selects nothing.
     */
    private fun start(unit: SelectionUnit, isMouse: Boolean) {
        val core = core?.takeIf { canSelect } ?: return
        val (x, y) = textPoint(pressX, pressY)
        val place = view.placeFromScreen(pressX, pressY)
        if (core.codeButtonAt(x, y) != null || view.codeViews.isAt(place.x, place.y)) return
        val hasText = core.select(x, y, unit, view.scrolledCards())
        if (!hasText && unit != SelectionUnit.CHARACTER) return
        isFromMouse = isMouse
        isSelecting = true
        view.takeTouch()
        begin()
    }

    private fun begin() {
        paint.color = view.context.highlightColor()
        view.invalidate()
    }

    /** Returns the place in the text of a place on the screen. */
    private fun textPoint(screenX: Float, screenY: Float): Pair<Float, Float> {
        val place = view.placeFromScreen(screenX, screenY)
        return view.textX(place.x) to view.textY(place.y)
    }

    /** Moves an end of the selection to a place on the screen, and the text if that is at an edge. */
    private fun drag(screenX: Float, screenY: Float) {
        dragX = screenX
        dragY = screenY
        moveEnd()
        edgeScroll.follow(screenY)
    }

    private fun moveEnd() {
        val core = core ?: return edgeScroll.stop()
        val (x, y) = textPoint(dragX, dragY)
        core.dragSelection(x, y, view.scrolledCards())
        toolbar.hide()
        view.invalidate()
    }

    /** Shows the handles and the toolbar after the finger lifted. */
    private fun showControls() {
        edgeScroll.stop()
        if (core?.selectedPart == SelectedPart.NOTHING) return clear()
        if (!isFromMouse || Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
            toolbar.show()
        } else {
            toolbar.close()
        }
        view.invalidate()
    }

    private fun handle(isEnd: Boolean): SelectionHandle =
        SelectionHandle(view, { handles.none(SelectionHandle::isHeld) }) { action, x, y ->
            when (action) {
                MotionEvent.ACTION_DOWN -> {
                    core?.grabHandle(isEnd)
                    dragX = x
                    dragY = y
                    view.invalidate()
                }
                MotionEvent.ACTION_MOVE -> drag(x, y)
                MotionEvent.ACTION_UP -> showControls()
            }
        }

    /** Moves the handles to the ends of the selection, or hides those that do not show. */
    private fun moveHandles() {
        val areas = areas
        val isVisible = view.getLocalVisibleRect(visible)
        visible.offset(-view.scrollX, -view.scrollY)
        visible.inset(-1, -1)
        for ((handle, end) in handles zip listOf(areas?.start, areas?.end)) {
            val x = view.viewX(end?.x ?: 0)
            val y = view.viewY(end?.bottom ?: 0)
            val isShown = isVisible && end?.isShown == true && visible.contains(x, y)
            when {
                handle.isHeld -> if (isShown) handle.show(x, y, end.isAtLeft)
                isShown && !isSelecting && !isFromMouse -> handle.show(x, y, end.isAtLeft)
                else -> handle.hide()
            }
        }
    }

    /**
     * Moves the magnifier to the end of the selection under the finger, or hides it.
     *
     * After a long press, the finger moves the end in its own line. The other end can still be
     * closer to it, for example when the selection ends with a long word.
     */
    private fun moveMagnifier() {
        val (start, end) = handles
        val areas = areas
        val finger = view.placeFromScreen(dragX, dragY)
        val moved =
            when {
                areas == null -> null
                start.isHeld -> areas.start
                end.isHeld -> areas.end
                isFromMouse || !isSelecting || isPressed -> null
                else ->
                    listOf(areas.start, areas.end).minBy {
                        abs(view.viewY((it.top + it.bottom) / 2) - finger.y)
                    }
            }
        if (areas == null || moved?.isShown != true) return magnifier.hide()
        val x = moved.x.toFloat()
        val line = RectF(x, moved.top.toFloat(), x, moved.bottom.toFloat())
        for (frame in areas.frames) {
            if (line.centerY() !in frame.top..frame.bottom) continue
            line.left = min(line.left, frame.left)
            line.right = max(line.right, frame.right)
        }
        line.offset(view.viewX(0).toFloat(), view.viewY(0).toFloat())
        magnifier.follow(finger.x, line)
    }
}
