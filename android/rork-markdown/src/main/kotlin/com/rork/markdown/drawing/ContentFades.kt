package com.rork.markdown.drawing

import android.animation.ValueAnimator
import android.graphics.Rect
import android.os.Build
import android.view.View
import com.rork.markdown.core.CoreDocument
import com.rork.markdown.core.CoreFades

/** The fades of the content that the text of a [view] gains. */
internal class ContentFades(private val view: View) {
    /** Whether new content fades in. */
    var isOn = false
        set(value) {
            field = value
            if (!value) forget()
        }

    /** Returns the time of the frame that the view draws, in milliseconds. A test sets its own. */
    var time: () -> Long = view::getDrawingTime

    /** What the core knows about the view, or `null` until it draws with fades. */
    private var fades: CoreFades? = null

    /** What fades in since the latest layout or the latest move of the heights that the view draws. */
    private var parts: FadingParts? = null
    private var pieces: FadingPieces? = null
    private var revision = NO_REVISION
    private var heights = Heights(0, 0)
    private val visible = Rect()

    /** Whether the view asks for [FRAME_RATE] now. */
    private var asksForRate = false

    /**
     * Returns how much of the new content shows in the frame that the view draws, or `null` when all
     * of it does.
     *
     * The view draws again in the next frame while something fades in, and not after that.
     *
     * @param heights The heights of the text that the frame draws.
     */
    fun frame(document: CoreDocument, heights: Heights): FadingFrame? {
        val frame = if (isOn) next(document, heights) else null
        askForRate(frame != null)
        if (frame != null) view.postInvalidateOnAnimation()
        return frame
    }

    /**
     * Notes before each frame what the view shows without drawing.
     *
     * An empty text gives the view no height, and Android draws no such view. The first drawing would
     * take the first words for a text that was there before. A view that scrolled away does not draw
     * either, and what arrives there shows at once when it comes back. It can come back without
     * another drawing, and what arrives after that is new.
     */
    fun follow(document: CoreDocument) {
        if (!isOn) return
        val text = Heights(0, document.height)
        if (text.size == 0) {
            next(document, text)
            askForRate(false)
        } else if (!view.getLocalVisibleRect(visible)) {
            forget()
        } else if (revision == NO_REVISION) {
            next(document, text)
        }
    }

    private fun next(document: CoreDocument, heights: Heights): FadingFrame? {
        if (!ValueAnimator.areAnimatorsEnabled()) {
            forget()
            return null
        }
        val now = time() / 1_000.0
        val isOver = parts?.let { now >= it.end } == true
        if (isOver || document.revision != revision || heights != this.heights) {
            val fades = fades ?: CoreFades().also { fades = it }
            parts = fades.update(document, heights, now)
            pieces = parts?.let { FadingPieces() }
            revision = document.revision
            this.heights = heights
        }
        val (parts, pieces) = (parts ?: return null) to (pieces ?: return null)
        return FadingFrame(parts, pieces, now)
    }

    /** Lets the view show all of its text at once in the next frame. */
    fun forget() {
        askForRate(false)
        if (revision == NO_REVISION) return
        fades?.forget()
        parts = null
        pieces = null
        revision = NO_REVISION
    }

    /**
     * Asks for fewer frames than a fast display shows while something fades in, unless the app chose a
     * rate for the view itself.
     *
     * A fade needs no more, and a scroll or a touch still gets all frames, because Android takes the
     * highest rate that something in the window asks for. Without a rate, Android would raise it for a
     * view that grows.
     */
    private fun askForRate(isFading: Boolean) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.VANILLA_ICE_CREAM) return
        if (isFading && view.requestedFrameRate.isNaN()) {
            view.requestedFrameRate = FRAME_RATE
            asksForRate = true
        } else if (!isFading && asksForRate) {
            if (view.requestedFrameRate == FRAME_RATE) {
                view.requestedFrameRate = View.REQUESTED_FRAME_RATE_CATEGORY_DEFAULT
            }
            asksForRate = false
        }
    }

    private companion object {
        const val NO_REVISION = -1L

        /** The frames in a second, as many as a fade gets on iOS. */
        const val FRAME_RATE = 60f
    }
}
