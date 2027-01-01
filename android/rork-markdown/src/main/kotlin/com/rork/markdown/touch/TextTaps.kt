package com.rork.markdown.touch

import android.graphics.BlendMode
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.PointF
import android.graphics.Rect
import android.net.Uri
import android.view.InputDevice
import android.view.MotionEvent
import android.view.SoundEffectConstants
import android.view.ViewConfiguration
import com.rork.markdown.MarkdownTask
import com.rork.markdown.MarkdownView
import com.rork.markdown.drawing.DocumentPlaces
import com.rork.markdown.drawing.Heights
import com.rork.markdown.drawing.highlightColor
import com.rork.markdown.drawing.pressedColor
import com.rork.markdown.images.PlacedImage
import kotlin.math.floor
import kotlin.math.hypot

/**
 * Finds the link, the image, the box of a task or the button above code that a finger touches, and
 * does what a tap on it does.
 *
 * A tap goes to the link or the image that the finger landed on, also when text that arrives moved
 * it before the finger lifted. A link counts only while the text has one to the same address, and
 * the box of a task only while the text up to it stays the same.
 */
internal class TextTaps(private val view: MarkdownView) {
    var linkListener: MarkdownView.OnLinkClickListener? = null
    var linkOpener: ((Uri) -> Unit)? = null
    var taskListener: MarkdownView.OnTaskClickListener? = null
    var imageListener: MarkdownView.OnImageClickListener? = null

    private val touchSlop = ViewConfiguration.get(view.context).scaledTouchSlop
    private val highlight = Paint()

    /** The buttons that copy code. */
    val codeButtons = CodeButtons(view)

    /** What goes over an image that is pressed or has the focus. */
    val pressedImage = Paint().apply { blendMode = BlendMode.SRC_ATOP }

    /** Where on the screen the finger landed, because the view itself can move under it. */
    private var startX = 0f
    private var startY = 0f

    /** The link under the finger, or `null` when it is on none or moved away. */
    private var link: TouchedLink? = null

    /** The press on the link, or `null` when the finger is on none or moved away. */
    var pressedLink: LinkPress? = null
        private set

    /** The revision of the layout in which the link has its frames. */
    private var linkRevision = 0L

    /** The image under the finger, or `null` when it is on none or on one in a link. */
    private var image: PlacedImage? = null

    /** Whether the finger is on the box of a task, which the document remembers. */
    private var isOnTask = false

    /** Whether the touch can be a click on the view, unlike one that left what it was on. */
    var canBeClick = true
        private set

    /**
     * Whether the finger is on a link, an image, a box or a button, so that lifting it is a tap
     * there.
     */
    val isPressed: Boolean
        get() = link != null || image != null || isOnTask || codeButtons.pressed != null

    /**
     * Follows a touch.
     *
     * @param canBeTap Whether the touch moves no card.
     * @return Whether the finger lifts from one of these, so that [tap] has something to do.
     */
    fun onTouchEvent(event: MotionEvent, canBeTap: Boolean): Boolean {
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN -> {
                cancel()
                canBeClick = true
                startX = event.rawX
                startY = event.rawY
                val isMainButton = event.buttonState and OTHER_BUTTONS == 0
                if (isMainButton) press(event)
            }
            MotionEvent.ACTION_MOVE, MotionEvent.ACTION_UP -> if (hasMoved(event)) leave()
            MotionEvent.ACTION_POINTER_DOWN, MotionEvent.ACTION_CANCEL -> leave()
        }
        if (!canBeTap || !view.isEnabled) cancel()
        return isPressed && event.actionMasked == MotionEvent.ACTION_UP
    }

    /**
     * Opens the link that the finger lifts from, copies the code below the button, or tells the app
     * about the image or the task.
     */
    fun tap() {
        val core = view.document?.core ?: return
        val (link, image) = link to image
        val button = codeButtons.pressed
        val markerStart = if (isOnTask) core.releaseTask() else null
        isOnTask = false
        cancel()
        if (link != null) {
            if (core.hasLink(link.destination)) openLink(link.destination)
        } else if (image != null) {
            openImage(image)
        } else if (button != null) {
            codeButtons.copy(button)
        } else if (markerStart != null) {
            checkTask(markerStart)
        }
    }

    /** Lets the app open the address of a link, or opens it if the app does not. */
    fun openLink(destination: String) {
        view.playSoundEffect(SoundEffectConstants.CLICK)
        val uri = Uri.parse(destination)
        if (linkListener?.onLinkClick(view, uri) == true) return
        val address = uri.webAddress() ?: return
        val open = linkOpener ?: view.context::openLink
        open(address)
    }

    /** Tells the app about a click on an image. */
    fun openImage(image: PlacedImage) {
        view.playSoundEffect(SoundEffectConstants.CLICK)
        imageListener?.onImageClick(view, image.image)
    }

    /** Tells the app about a click on the task whose marker starts at an offset of the text. */
    fun checkTask(markerStart: Int) {
        val document = view.document ?: return
        view.playSoundEffect(SoundEffectConstants.CLICK)
        val task = MarkdownTask(markerStart until markerStart + MARKER_LENGTH, document.text)
        taskListener?.onTaskClick(view, task)
    }

    /** Forgets what the finger is on, so that lifting it does nothing. */
    fun cancel() {
        if (link != null || image != null) view.invalidate()
        link = null
        pressedLink = null
        image = null
        codeButtons.pressed = null
        if (isOnTask) view.document?.core?.pressTask(null)
        isOnTask = false
    }

    /**
     * Ends a touch on a link, an image, a box or a button, after which it is no click on the view
     * either.
     */
    fun leave() {
        if (isPressed) canBeClick = false
        cancel()
    }

    /**
     * Forgets the buttons of a text that another one replaced.
     *
     * A finger on one of them then ends its touch, which is no click on the view either.
     */
    fun startOver() {
        if (codeButtons.pressed != null) leave()
        codeButtons.startOver()
    }

    /** Returns whether a click at a point of the view would do something. */
    fun reactsAt(x: Float, y: Float): Boolean =
        view.isEnabled &&
            (codeButtons.at(x, y) != null ||
                linkAt(x, y) != null ||
                imageAt(x, y) != null ||
                taskAt(x, y) != null)

    /** Whether [draw] can mark something. */
    val hasHighlight: Boolean
        get() = link != null || codeButtons.pressed != null

    /**
     * Marks the pressed link or button, on a canvas that starts at the top left corner of the text.
     */
    fun draw(heights: Heights, canvas: Canvas) {
        for (frame in shownLink()?.frames.orEmpty()) canvas.drawRect(frame, highlight)
        codeButtons.pressed?.let { codeButtons.drawPressed(it, heights, canvas) }
    }

    /**
     * Returns what marks an image as a pressed button, or `null` unless the finger is on it or on
     * the link around it.
     *
     * A picture hides the mark of a link below it, so this one goes over the picture. Another image
     * can take the place of the pressed one in a new text and gets no mark.
     */
    fun markOf(place: PlacedImage, card: DocumentPlaces.Card?): Paint? {
        val isPressed = place.id == image?.id && place.image.source == image?.image?.source
        if (isPressed) return pressedImage
        val link = shownLink() ?: return null
        val frame = view.shownFrame(place, card) ?: return null
        val (x, y) = frame.centerX() to frame.centerY()
        return pressedImage.takeIf { link.frames.any { it.contains(x, y) } }
    }

    /** Returns the pressed link, or `null` when it can lie elsewhere now. */
    private fun shownLink(): TouchedLink? =
        link?.takeIf { view.document?.core?.revision == linkRevision }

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

    private fun press(event: MotionEvent) {
        val core = view.document?.core ?: return
        val (x, y) = event.x to event.y
        codeButtons.pressed = codeButtons.at(x, y)
        if (codeButtons.pressed != null) return
        link = linkAt(x, y)
        pressedLink = heldLink(event) ?: link?.pressedBy(event)
        if (link == null) image = imageAt(x, y)
        if (link != null || image != null) {
            linkRevision = core.revision
            highlight.color = view.context.highlightColor()
            pressedImage.color = view.context.pressedColor()
            view.invalidate()
            return
        }
        val markerStart = taskAt(x, y) ?: return
        core.pressTask(markerStart)
        isOnTask = true
    }

    /** Returns the link that a right click is on, or `null` for any other touch. */
    fun rightClickedLink(event: MotionEvent): LinkPress? {
        val isRightClick = event.buttonState and MotionEvent.BUTTON_SECONDARY != 0
        val isClick = isRightClick && event.actionMasked == MotionEvent.ACTION_DOWN
        if (!isClick || !view.isEnabled) return null
        return linkAt(event.x, event.y)?.pressedBy(event)
    }

    /** Returns whether a link is still where the reader pressed it, as a text can change since. */
    fun isOn(press: LinkPress): Boolean {
        val place = press.place ?: return false
        return linkAt(place.x, place.y)?.destination == press.destination
    }

    /** Returns the link that a double tap of a screen reader holds, which only a finger can do. */
    private fun heldLink(event: MotionEvent): LinkPress? {
        if (event.getToolType(0) != MotionEvent.TOOL_TYPE_FINGER) return null
        return view.textNodes.focusedLink()?.let(::LinkPress)
    }

    private fun TouchedLink.pressedBy(event: MotionEvent): LinkPress {
        val isMouse = event.isFromSource(InputDevice.SOURCE_MOUSE)
        return LinkPress(destination, PointF(event.x, event.y), isMouse)
    }

    /** Returns the link at a point of the view. */
    private fun linkAt(x: Float, y: Float): TouchedLink? {
        val core = view.document?.core?.takeIf { view.drawsText } ?: return null
        val card = view.cardAt(x, y)
        val offset = card?.let(view::offset) ?: 0
        return core.linkAt(view.textX(x), view.textY(y), card, offset)
    }

    /** Returns the image whose box has a point of the view, if the app wants taps on images. */
    private fun imageAt(x: Float, y: Float): PlacedImage? {
        val (textX, textY) = floor(view.textX(x)).toInt() to floor(view.textY(y)).toInt()
        return findImage { it.contains(textX, textY) }
    }

    /**
     * Returns the image that has a frame of the view to itself, if the app wants taps on images.
     *
     * The frame is as high as the line of the image, which another image can make much higher.
     */
    fun imageIn(frame: Rect): PlacedImage? {
        val place = Rect(frame).apply { offset(-view.viewX(0), -view.viewY(0)) }
        return findImage { it.contains(place.centerX(), it.top) && Rect.intersects(it, place) }
    }

    /** Returns the image of a cell with a frame in the view, if the app wants taps on images. */
    fun imageInCell(frame: Rect): PlacedImage? {
        val place = Rect(frame).apply { offset(-view.viewX(0), -view.viewY(0)) }
        return findImage { Rect.intersects(it, place) }
    }

    /**
     * Finds an image by the part of its box that the reader sees.
     *
     * The box has whole pixels and a link does not, so a point at the edge of an image can miss the
     * link around it. That image does not count.
     */
    private fun findImage(matches: (Rect) -> Boolean): PlacedImage? {
        if (imageListener == null || !view.drawsText) return null
        val cards = view.cards.associateBy { it.id }
        val image =
            view.images.find { image ->
                val frame = view.shownFrame(image, image.card?.let(cards::get))
                frame != null && matches(frame)
            }
        return image?.takeIf { it.image.linkDestination == null }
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

    private companion object {
        /** The mouse buttons that open a menu or do something else than a tap. */
        const val OTHER_BUTTONS = MotionEvent.BUTTON_SECONDARY or MotionEvent.BUTTON_TERTIARY

        /** The shortest side of the area of a box in dp, which Android asks of all controls. */
        const val SHORTEST_SIDE = 48

        /** The length of the marker of a task, such as `[ ]`. */
        const val MARKER_LENGTH = 3
    }
}
