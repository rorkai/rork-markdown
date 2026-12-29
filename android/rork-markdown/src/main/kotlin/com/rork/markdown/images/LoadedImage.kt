package com.rork.markdown.images

import android.graphics.Canvas
import android.graphics.Rect
import android.graphics.RenderNode
import android.graphics.drawable.Animatable
import android.graphics.drawable.Drawable
import android.os.Handler
import android.os.Looper
import android.util.Log
import com.rork.markdown.MarkdownImage
import com.rork.markdown.MarkdownImageLoader
import com.rork.markdown.MarkdownImageTarget
import com.rork.markdown.core.checkMainThread
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * An image near the window with its picture, once the app loaded that.
 *
 * It draws the picture into a render node of its own, so that an animated picture draws only itself
 * again and a picture that the canvas refuses takes nothing else along.
 *
 * @param isVisible Whether the reader can see the view, without which an animation stops.
 * @param onChanged Runs when the picture looks different, so that the view has to draw it.
 * @param onFailed Runs once the image has to show its alternative text.
 */
internal class LoadedImage(
    val image: MarkdownImage,
    private var frame: Rect,
    private var isVisible: Boolean,
    private val onChanged: () -> Unit,
    private val onFailed: (MarkdownImage) -> Unit,
) : MarkdownImageTarget, AutoCloseable {
    override val maxWidth: Int = frame.width()
    override val maxHeight: Int = frame.height()

    /** Whether the image shows its alternative text as soon as the text has another layout. */
    var hasFailed = false
        private set

    /** Whether the target ignores what it gets. */
    var isClosed = false
        private set

    private var request: AutoCloseable? = null
    private val node = RenderNode("MarkdownImage")
    private var isRecorded = false
    private val handler = Handler(Looper.getMainLooper())

    /** What the picture asks for, which holds only a weak reference to it. */
    private val callback =
        object : Drawable.Callback {
            override fun invalidateDrawable(who: Drawable) = change()

            override fun scheduleDrawable(who: Drawable, what: Runnable, time: Long) {
                handler.postAtTime(what, who, time)
            }

            override fun unscheduleDrawable(who: Drawable, what: Runnable) {
                handler.removeCallbacks(what, who)
            }
        }

    override var drawable: Drawable? = null
        get() {
            checkMainThread()
            return field
        }
        set(value) {
            checkMainThread()
            if (isClosed) return
            val earlier = field
            field = null
            earlier?.let(::letGo)
            if (isClosed) return
            field = value
            if (value != null) {
                value.callback = callback
                fit(value)
                play(value)
            }
            change()
        }

    /** Asks the app for the picture. */
    fun load(loader: MarkdownImageLoader) {
        request = loader.load(image, this)
        if (isClosed) endRequest()
    }

    /**
     * Moves the image to a box of another layout, and returns whether its picture is large enough
     * for that and still the one that the app would load.
     */
    fun moveTo(place: PlacedImage): Boolean {
        val next = place.frame
        if (next.width() > maxWidth || next.height() > maxHeight) return false
        if (!place.image.hasSamePictureAs(image)) return false
        val hasNewSize = next.width() != frame.width() || next.height() != frame.height()
        frame = next
        if (hasNewSize) {
            drawable?.let(::fit)
            isRecorded = false
        }
        return true
    }

    /** Starts or stops an animation when the reader can see the view again or no longer. */
    fun setVisible(isVisible: Boolean) {
        this.isVisible = isVisible
        drawable?.let(::play)
    }

    /**
     * Draws the picture in the box, on a canvas that starts at the top left corner of the text.
     *
     * The canvas of a window throws a plain [RuntimeException] for a bitmap that takes too much
     * memory. The image then fails. It also fails for a bitmap that the app recycled, because
     * Android throws the same there and only the words of the exception differ. An exception of
     * another type is a mistake in the drawable of the app and goes on.
     */
    fun draw(canvas: Canvas) {
        val drawable = drawable ?: return
        val save = canvas.save()
        canvas.translate(frame.left.toFloat(), frame.top.toFloat())
        try {
            if (canvas.isHardwareAccelerated) {
                drawInWindow(canvas, drawable)
            } else {
                drawable.draw(canvas)
            }
        } finally {
            canvas.restoreToCount(save)
        }
    }

    override fun showAlternativeText() {
        checkMainThread()
        if (isClosed || hasFailed) return
        hasFailed = true
        onFailed(image)
        close()
    }

    /** Lets go of the picture and ends the work of the app for it. A second call does nothing. */
    override fun close() {
        if (isClosed) return
        drawable = null
        isClosed = true
        endRequest()
    }

    /**
     * Ends the work of the app in a task of its own.
     *
     * The app can be in a call that its image library makes, and Glide throws when a request ends
     * inside of one. The code of the app also never runs while the view changes its document or its
     * loader.
     */
    private fun endRequest() {
        val request = request ?: return
        this.request = null
        handler.post(request::close)
    }

    private fun change() {
        isRecorded = false
        if (drawable == null) node.discardDisplayList()
        onChanged()
    }

    private fun drawInWindow(canvas: Canvas, drawable: Drawable) {
        try {
            if (!isRecorded || !node.hasDisplayList()) record(drawable)
            canvas.drawRenderNode(node)
        } catch (exception: RuntimeException) {
            if (exception.javaClass != RuntimeException::class.java) throw exception
            refuse(drawable, exception)
        }
    }

    /** Records the picture, which can ask for its next change while it draws, as a fade does. */
    private fun record(drawable: Drawable) {
        node.setPosition(0, 0, frame.width(), frame.height())
        val canvas = node.beginRecording()
        isRecorded = true
        try {
            drawable.draw(canvas)
        } finally {
            node.endRecording()
        }
    }

    /**
     * Drops a picture that the canvas does not draw, and fails after the view has drawn the rest.
     *
     * The log gets only the start of the address, without its query. The address can hold a whole
     * picture, and the query can hold a key that lets anybody load it.
     */
    private fun refuse(drawable: Drawable, reason: RuntimeException) {
        val (width, height) = drawable.intrinsicWidth to drawable.intrinsicHeight
        val address = image.source.substringBefore('?').take(LOGGED_LENGTH)
        Log.w(
            "RorkMarkdown",
            "The window cannot draw the image $address with $width x $height pixels. " +
                "It needs at most $maxWidth x $maxHeight pixels.",
            reason,
        )
        this.drawable = null
        handler.post { if (this.drawable == null) showAlternativeText() }
    }

    /** Gives a picture the largest bounds of its shape in the middle of the box. */
    private fun fit(drawable: Drawable) {
        val (width, height) = drawable.intrinsicWidth to drawable.intrinsicHeight
        if (width <= 0 || height <= 0) {
            drawable.setBounds(0, 0, frame.width(), frame.height())
            return
        }
        val scale = min(frame.width().toDouble() / width, frame.height().toDouble() / height)
        val fittedWidth = (width * scale).roundToInt().coerceAtLeast(1)
        val fittedHeight = (height * scale).roundToInt().coerceAtLeast(1)
        val left = (frame.width() - fittedWidth) / 2
        val top = (frame.height() - fittedHeight) / 2
        drawable.setBounds(left, top, left + fittedWidth, top + fittedHeight)
    }

    /**
     * Returns whether the app would load the same picture for two images.
     *
     * The link around an image can arrive after the image and does not change the picture.
     */
    private fun MarkdownImage.hasSamePictureAs(other: MarkdownImage): Boolean =
        source == other.source &&
            alternativeText == other.alternativeText &&
            title == other.title &&
            isAlone == other.isAlone

    private fun play(drawable: Drawable) {
        drawable.setVisible(isVisible, false)
        if (drawable is Animatable) if (isVisible) drawable.start() else drawable.stop()
    }

    private fun letGo(drawable: Drawable) {
        if (drawable is Animatable) drawable.stop()
        drawable.callback = null
        handler.removeCallbacksAndMessages(drawable)
    }

    private companion object {
        /** How many characters of an address a message in the log shows at most. */
        const val LOGGED_LENGTH = 100
    }
}
