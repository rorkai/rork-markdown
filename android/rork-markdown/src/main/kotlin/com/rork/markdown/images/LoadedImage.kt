package com.rork.markdown.images

import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RenderNode
import android.graphics.drawable.Animatable
import android.graphics.drawable.Drawable
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.util.Size
import com.rork.markdown.MarkdownImage
import com.rork.markdown.MarkdownImageLoader
import com.rork.markdown.MarkdownImageTarget
import com.rork.markdown.core.checkMainThread
import com.rork.markdown.images.PlacedImage.Shape
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * An image near the window with its picture, once the app loaded that.
 *
 * It draws the picture into a render node of its own, so that an animated picture draws only itself
 * again and a picture that the canvas refuses takes nothing else along.
 *
 * @param isVisible Whether the reader can see the view, without which an animation stops.
 */
internal class LoadedImage(
    place: PlacedImage,
    private var isVisible: Boolean,
    private val events: Events,
) : MarkdownImageTarget, AutoCloseable {
    /** What an image tells its view. */
    interface Events {
        /** Runs when the image looks different, so that the view has to draw it. */
        fun onChanged()

        /**
         * Runs before a picture shows whose shape the box can take.
         *
         * @param room The largest size that the app loaded the picture for.
         * @return Whether the box gets the shape with another layout.
         */
        fun onPicture(id: PlacedImage.Id, size: Size, room: Size): Boolean

        /** Runs once the image has to show its alternative text. */
        fun onFailed(image: MarkdownImage)
    }

    /** Where the image is. */
    var place = place
        private set

    private val image = place.image
    override val maxWidth: Int = place.largestWidth
    override val maxHeight: Int = place.largestHeight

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
            override fun invalidateDrawable(who: Drawable) {
                if (who !== shown) return
                isRecorded = false
                events.onChanged()
            }

            override fun scheduleDrawable(who: Drawable, what: Runnable, time: Long) {
                handler.postAtTime(what, who, time)
            }

            override fun unscheduleDrawable(who: Drawable, what: Runnable) {
                handler.removeCallbacks(what, who)
            }
        }

    private val picture = Slot()
    private val substitute = Slot()

    /** The drawable of these two that shows, or `null` for an empty box. */
    private var shown: Drawable? = null

    /** Whether the core knows the size of the picture. */
    private var hasToldSize = false

    /** The image before this one in the same place, which shows until the app loaded the picture. */
    private var earlier: LoadedImage? = null

    override var drawable: Drawable?
        get() = picture.get()
        set(value) {
            checkMainThread()
            hasToldSize = false
            if (!isClosed && place.shape != Shape.APP && tellSize(value)) {
                place = place.with(Shape.WAITS)
            }
            picture.set(value)
        }

    override var placeholder: Drawable?
        get() = substitute.get()
        set(value) = substitute.set(value)

    /** Asks the app for the picture. */
    fun load(loader: MarkdownImageLoader) {
        request = loader.load(image, this)
        if (isClosed) endRequest()
    }

    /**
     * Moves the image to a box of another layout, and returns whether its picture has enough pixels
     * for every shape of that and is still the one that the app would load.
     */
    fun moveTo(place: PlacedImage): Boolean {
        if (place.largestWidth > maxWidth || place.largestHeight > maxHeight) return false
        if (!place.image.hasSamePictureAs(image)) return false
        put(place)
        return true
    }

    /**
     * Shows the picture of the image before in the same place until this one has its own, and
     * returns whether that one has to stay open.
     *
     * Another text can have another image in the same place.
     */
    fun follows(other: LoadedImage): Boolean {
        if (!other.place.image.hasSamePictureAs(image)) return false
        val hasPicture = other.shown != null && other.shown === other.picture.drawable
        earlier = if (hasPicture) other else other.earlier
        other.earlier = null
        earlier?.keepAt(place)
        play()
        return hasPicture
    }

    /**
     * Tells the size of the picture for a box that waits for one.
     *
     * The app can know a size at one width only, so a box can wait although its picture is there.
     */
    fun followShape() {
        if (place.shape == Shape.WAITS) tellSize(picture.drawable)
    }

    /** Tells the size again if the box waits for it, because a new text made the core forget it. */
    fun startOver() {
        hasToldSize = false
    }

    /**
     * Tells the size of a picture once for each text, and returns whether the box follows it.
     *
     * Two images with one address can have pictures of different shapes. They would otherwise go on
     * to change the boxes of each other.
     */
    private fun tellSize(picture: Drawable?): Boolean {
        val size = picture?.size ?: return false
        if (hasToldSize) return false
        hasToldSize = true
        return events.onPicture(place.id, size, Size(maxWidth, maxHeight))
    }

    /** Starts or stops an animation when the reader can see the view again or no longer. */
    fun setVisible(isVisible: Boolean) {
        this.isVisible = isVisible
        play()
        earlier?.setVisible(isVisible)
    }

    /**
     * Draws the picture in the box, on a canvas that starts at the top left corner of the text.
     *
     * The canvas of a window throws a plain [RuntimeException] for a bitmap that takes too much
     * memory. The image then fails. It also fails for a bitmap that the app recycled, because
     * Android throws the same there and only the words of the exception differ. An exception of
     * another type is a mistake in the drawable of the app and goes on.
     *
     * @param mark What goes over the picture, or `null` for nothing. A blend mode such as
     *   [BlendMode.SRC_ATOP][android.graphics.BlendMode.SRC_ATOP] keeps it off the corners that a
     *   picture leaves free.
     * @param opacity How much of the picture shows, from 0 to 1.
     */
    fun draw(canvas: Canvas, mark: Paint?, opacity: Float = 1f) {
        if (opacity == 0f) return
        earlier?.takeIf { it.shown != null }?.let { return it.draw(canvas, mark, opacity) }
        val drawable = shown ?: return
        val save = canvas.save()
        canvas.translate(place.frame.left.toFloat(), place.frame.top.toFloat())
        val (width, height) = place.frame.width().toFloat() to place.frame.height().toFloat()
        if (mark != null || opacity < 1) {
            canvas.saveLayerAlpha(0f, 0f, width, height, (255 * opacity).roundToInt())
        }
        try {
            if (canvas.isHardwareAccelerated) {
                drawInWindow(canvas, drawable)
            } else {
                drawable.draw(canvas)
            }
            if (mark != null) canvas.drawRect(0f, 0f, width, height, mark)
        } finally {
            canvas.restoreToCount(save)
        }
    }

    override fun showAlternativeText() {
        checkMainThread()
        if (isClosed || hasFailed) return
        hasFailed = true
        events.onFailed(image)
        close()
    }

    /** Lets go of the picture and ends the work of the app for it. A second call does nothing. */
    override fun close() {
        if (isClosed) return
        closeEarlier()
        picture.set(null)
        substitute.set(null)
        isClosed = true
        endRequest()
    }

    private fun closeEarlier() {
        val earlier = earlier ?: return
        this.earlier = null
        earlier.close()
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

    /**
     * Shows the picture, or else the placeholder.
     *
     * A picture whose shape the box still has to take waits for the next layout, so that the reader
     * sees both in one step.
     */
    private fun show() {
        val picture = picture.drawable
        val waits = place.shape == Shape.WAITS && picture?.size != null
        shown = picture.takeUnless { waits } ?: substitute.drawable
        shown?.let(::fit)
        if (shown != null && shown === picture) closeEarlier()
        play()
        isRecorded = false
        if (shown == null) node.discardDisplayList()
        events.onChanged()
    }

    /** Moves a picture that shows until the next one is there, although the box waits for that. */
    private fun keepAt(place: PlacedImage) = put(place.with(Shape.PICTURE))

    private fun put(place: PlacedImage) {
        val before = this.place
        this.place = place
        earlier?.keepAt(place)
        val hasNewSize =
            before.frame.width() != place.frame.width() ||
                before.frame.height() != place.frame.height()
        if (hasNewSize || before.shape != place.shape) show()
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
        node.setPosition(0, 0, place.frame.width(), place.frame.height())
        val canvas = node.beginRecording()
        isRecorded = true
        try {
            drawable.draw(canvas)
        } finally {
            node.endRecording()
        }
    }

    /**
     * Drops a drawable that the canvas does not draw. Without its picture, the image fails after the
     * view has drawn the rest.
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
        if (drawable === substitute.drawable) return substitute.set(null)
        picture.set(null)
        handler.post { if (picture.drawable == null) showAlternativeText() }
    }

    /** Gives a picture the largest bounds of its shape in the middle of the box. */
    private fun fit(drawable: Drawable) {
        val (width, height) = place.frame.width() to place.frame.height()
        val size = drawable.size ?: return drawable.setBounds(0, 0, width, height)
        val scale = min(width.toDouble() / size.width, height.toDouble() / size.height)
        val fittedWidth = (size.width * scale).roundToInt().coerceAtLeast(1)
        val fittedHeight = (size.height * scale).roundToInt().coerceAtLeast(1)
        val left = (width - fittedWidth) / 2
        val top = (height - fittedHeight) / 2
        drawable.setBounds(left, top, left + fittedWidth, top + fittedHeight)
    }

    /** The size of a drawable, or `null` for one that has none, such as a color. */
    private val Drawable.size: Size?
        get() = Size(intrinsicWidth, intrinsicHeight).takeIf { it.width > 0 && it.height > 0 }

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

    /** Lets the drawable that shows run while the reader can see it, and stops all others. */
    private fun play() {
        for (drawable in listOfNotNull(picture.drawable, substitute.drawable)) {
            val runs = isVisible && drawable === shown && earlier == null
            drawable.setVisible(runs, false)
            if (drawable is Animatable) if (runs) drawable.start() else drawable.stop()
        }
    }

    /** A drawable of the app, which belongs to the image until the app sets another one. */
    private inner class Slot {
        var drawable: Drawable? = null
            private set

        fun get(): Drawable? {
            checkMainThread()
            return drawable
        }

        fun set(next: Drawable?) {
            checkMainThread()
            if (isClosed) return
            val earlier = drawable
            drawable = null
            earlier?.let(::letGo)
            if (isClosed) return
            drawable = next
            next?.callback = callback
            show()
        }

        private fun letGo(drawable: Drawable) {
            if (drawable is Animatable) drawable.stop()
            drawable.callback = null
            handler.removeCallbacksAndMessages(drawable)
        }
    }

    private companion object {
        /** How many characters of an address a message in the log shows at most. */
        const val LOGGED_LENGTH = 100
    }
}
