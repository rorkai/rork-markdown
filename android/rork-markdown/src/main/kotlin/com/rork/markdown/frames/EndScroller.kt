package com.rork.markdown.frames

import android.animation.ValueAnimator
import android.view.Choreographer
import android.view.View
import android.view.ViewGroup
import android.view.animation.AnimationUtils
import android.widget.FrameLayout
import android.widget.ScrollView
import com.rork.markdown.MarkdownDocument
import com.rork.markdown.MarkdownScrollAdjustment
import com.rork.markdown.MarkdownView
import com.rork.markdown.R
import java.lang.ref.WeakReference
import kotlin.math.max

/**
 * Scrolls a view to the end of its content while the texts in it grow, for a reader who is there.
 *
 * All texts in the scrolling view share one, which stays with that view. An [EndFollower] decides
 * whether the reader follows the end. Android has no events for most of what it needs to know, so
 * this class compares each frame with the one before.
 *
 * The view scrolls at the start of a frame, as it does in a fling, so the rows that come in are
 * prepared like all others. Only the first step after a rest comes later, once a layout shows that
 * the content grew.
 */
internal class EndScroller private constructor(private val parent: ViewGroup) :
    Choreographer.FrameCallback {
    /** A text as a frame showed it, with its top in the scrolling view. */
    private class ShownText(val reference: WeakReference<MarkdownDocument>, var top: Int) {
        /** The view that shows the text now, or `null` without any. */
        val view: MarkdownView?
            get() = reference.get()?.shownBy
    }

    private val follower = EndFollower(parent.resources.displayMetrics.density)

    /**
     * The texts that the window showed in the latest frame, or prepared so far in this one.
     *
     * The app can remove them while the scrolling view stays, so this and all below keep nothing alive.
     */
    private val texts = ArrayList<ShownText>()

    /** The documents of the texts, and those of the frame before the one that the window prepares. */
    private var documents = HashSet<WeakReference<MarkdownDocument>>()
    private var earlierDocuments = HashSet<WeakReference<MarkdownDocument>>()

    /** The topmost row that a list showed, and its top. */
    private var row = WeakReference<View>(null)
    private var rowTop = 0

    /** The offset of any other scrolling view. */
    private var offset = 0

    /** The time at which a fling moved the scrolling view last, in milliseconds. */
    private var flingTime = 0L

    /** Whether nothing is known about the place of the content in the latest frame. */
    private var isPlaceUnknown = true
    private var size = Size(parent)

    /** The number of texts with a finger on them. */
    private var touchedTexts = 0

    /** Whether the reader selected text, or a screen reader reads a line. */
    private var isTextHeld = false

    /** Whether the content moves on at the start of the next frame. */
    var isWaiting = false
        private set

    /** The times of the latest frame that the window prepared and in which the content scrolled. */
    private var preparedTime = 0L
    private var scrolledTime = 0L

    /**
     * Whether a text that no earlier frame showed belongs to a new row.
     *
     * The first frame shows only such texts, and a scroll brings in rows that were there before.
     */
    private var showsNewRows = false

    /** The time of the latest step, in nanoseconds. */
    private var stepTime = 0L

    private val end = ContentEnd(parent)
    private val frameRate = FrameRate(parent)

    /** Whether the glide asks for its frames now. */
    private var isRateAsked = false

    /** The distance to the end after the latest move, and the moves in a row that left it so. */
    private var latestDistance = 0
    private var blockedFrames = 0

    /** Whether the reader follows the end, so that they are there again in another view. */
    val followsEnd: Boolean
        get() = follower.followsEnd

    /** Goes to the end in the first frame of the scrolling view, and does nothing after that. */
    fun returnToEnd() {
        if (preparedTime == 0L) follower.returnToEnd()
    }

    /**
     * Notes what happened to a text in the scrolling view.
     *
     * Two fingers can be on two texts, and the last one to lift lets the content go.
     */
    fun handle(event: ScrollEvent) {
        if (event == ScrollEvent.TOUCHED) touchedTexts++
        if (event == ScrollEvent.LET_GO && --touchedTexts > 0) return
        follower.handle(event)
        waitForFrame()
    }

    /** Notes that another text takes the place of a document, which counts if the reader read it. */
    fun replace(document: MarkdownDocument) {
        val read =
            texts
                .filter { it.top + (it.view?.height ?: 0) > parent.paddingTop }
                .minByOrNull { it.top }
        if (read?.reference === document.reference) handle(ScrollEvent.DOCUMENT_REPLACED)
    }

    /**
     * Follows the end in the frame that the window prepares, before a text in the scrolling view
     * lays out what the frame shows of it.
     *
     * The first text of a frame does this for all of them. A device that is late can prepare two
     * frames with the same time, and a text then comes again.
     *
     * A glide does not move here if it moved at the start of the frame, because no time has passed.
     */
    fun prepareFrame(text: MarkdownView) {
        val time = AnimationUtils.currentAnimationTimeMillis()
        if (time != preparedTime || text.document?.reference in documents) {
            showsNewRows = preparedTime != 0L
            preparedTime = time
            val wasSeen = texts.any { it.shownBy() != null }
            noteChanges(time)
            step(time * NANOSECONDS_PER_MILLISECOND, wasSeen)
            notePlace()
            if (scrolledTime == time) showsNewRows = false
            val latest = documents
            documents = earlierDocuments
            documents.clear()
            earlierDocuments = latest
            texts.clear()
        }
        note(text)
        followRate()
        text.frameRate.follow(Motion.GLIDE, isWaiting)
    }

    /**
     * Follows the end no longer for a text, because the app does that now or wants nobody to.
     *
     * The content stops at once if no other text on the screen follows the end.
     */
    fun leave(text: MarkdownView) {
        texts.removeAll { it.view === text }
        text.frameRate.follow(Motion.GLIDE, isMoving = false)
        if (texts.isNotEmpty()) return
        follower.handle(ScrollEvent.DOCUMENT_REPLACED)
        Choreographer.getInstance().removeFrameCallback(this)
        isWaiting = false
        followRate()
    }

    /**
     * Moves the content on at the start of a frame.
     *
     * It goes on after the last text has left the screen, because the end can be below a high row of
     * the app.
     */
    override fun doFrame(frameTimeNanos: Long) {
        isWaiting = false
        if (parent.isAttachedToWindow) {
            val time = frameTimeNanos / NANOSECONDS_PER_MILLISECOND
            letFling(time)
            noteChanges(time)
            step(frameTimeNanos)
            notePlace()
        }
        followRate()
    }

    /** Asks for the frames that a glide needs, for the scrolling view and for the texts in it. */
    private fun followRate() {
        if (isRateAsked == isWaiting) return
        isRateAsked = isWaiting
        frameRate.follow(Motion.GLIDE, isWaiting)
        for (text in texts) text.view?.frameRate?.follow(Motion.GLIDE, isWaiting)
    }

    /** Runs a scroll that neither the app nor the reader asked for. */
    fun scroll(work: () -> Unit) {
        val before = move()
        work()
        val after = move()
        if (before != null && after != null) noteMove(after - before) else isPlaceUnknown = true
    }

    /** Notes by how much a [ScrollView] moved itself in this frame, as in a fling. */
    fun noteFling(distance: Int) {
        if (distance == 0) return
        val time = AnimationUtils.currentAnimationTimeMillis()
        flingTime = time
        scrolledTime = time
        offset += distance
        follower.handle(ScrollEvent.FLUNG, distance)
    }

    /** Lets a [ScrollView] in a fling move before the content glides. */
    private fun letFling(time: Long) {
        if (parent !is FrameLayout) return
        val earlier = parent.scrollY
        ScrollAnchor.letMove(parent)
        if (parent.scrollY != earlier) flingTime = time
    }

    /**
     * Lets a [ScrollView] in a fling take back the step of the glide in this frame.
     *
     * It goes on from where it was, and can also stand still for a while before it ends. Only a step
     * tells whether it still moves, and this way no frame shows that step.
     *
     * @return Whether the step was taken back.
     */
    private fun takeBack(time: Long): Boolean {
        if (parent !is FrameLayout) return false
        val place = parent.scrollY
        ScrollAnchor.letMove(parent)
        if (parent.scrollY == place) return false
        flingTime = time
        scrolledTime = time
        follower.handle(ScrollEvent.FLUNG, parent.scrollY - place)
        return true
    }

    /**
     * Returns whether a move since the latest frame belongs to a fling, or to a scroll that the app
     * animates.
     *
     * A [ScrollView] in a fling also moves while the window draws. A list does not tell why it moves,
     * so all that it does without a finger on a text counts. A scroll up ends the following in any
     * case.
     */
    private fun isInFling(distance: Int, time: Long): Boolean =
        if (parent is FrameLayout) time - flingTime <= LONGEST_PAUSE else distance > 0 && touchedTexts == 0

    /** Notes that a layout moved the content of the scrolling view up by a distance. */
    fun noteMove(distance: Int) {
        offset += distance
        rowTop -= distance
        for (text in texts) text.top -= distance
    }

    /**
     * Tells the follower what the reader and the app did since the latest frame.
     *
     * A list with another size can lay out its rows from another one, which does not count as a
     * scroll.
     */
    private fun noteChanges(time: Long) {
        val hasNewSize = !size.isOf(parent)
        if (hasNewSize) {
            size = Size(parent)
            follower.handle(ScrollEvent.RESIZED)
        }
        val distance = if (hasNewSize && parent !is FrameLayout) 0 else scrolledDistance()
        if (distance != 0) {
            scrolledTime = time
            val isInFling = isInFling(distance, time)
            follower.handle(if (isInFling) ScrollEvent.FLUNG else ScrollEvent.SCROLLED, distance)
        }
        val isHeld = texts.any { it.view?.isTextHeld == true }
        if (isHeld != isTextHeld) {
            isTextHeld = isHeld
            follower.handle(if (isHeld) ScrollEvent.TEXT_SELECTED else ScrollEvent.SELECTION_ENDED)
        }
    }

    /**
     * Returns how far the reader or the app scrolled down since the latest frame.
     *
     * A scrolling view that came to its new end, because its content became shorter, did not scroll.
     * If nothing is left that the reader saw, nobody knows the direction. That counts as a scroll up,
     * which ends the following.
     */
    private fun scrolledDistance(): Int {
        if (isPlaceUnknown) return 0
        val move = move() ?: -parent.height
        return if (move < 0 && !ScrollAnchor.canScroll(parent, 1)) 0 else move
    }

    /**
     * Returns how far the content moved up since the latest frame, or `null` if nothing is left of
     * what the reader saw.
     *
     * A list has no offset. It keeps the top of its topmost row while others change their heights,
     * so that row tells whether it moved. A list also uses the view of a row again for another one,
     * so the topmost text that it still shows tells how far.
     */
    private fun move(): Int? {
        if (parent is FrameLayout) return parent.scrollY - offset
        val row = row.get()
        if (row?.parent === parent && row.top == rowTop) return 0
        val text = texts.filter { it.shownBy() != null }.minByOrNull { it.top } ?: return null
        return text.top - text.shownBy()!!.topIn(parent)
    }

    /** Returns the view in the scrolling view that shows a text now, or `null` without any. */
    private fun ShownText.shownBy(): MarkdownView? =
        view?.takeIf { shown ->
            generateSequence<Any>(shown.parent) { (it as? View)?.parent }.any { it === parent }
        }

    /**
     * Scrolls as far as the follower says for this frame.
     *
     * A reader who does not glide goes to the end of the rows that a list has laid out, and past it by
     * the height of the list. The list lays out more rows then, so this goes on in the same frame.
     *
     * @param wasSeen Whether a text was in the scrolling view before. Nobody watches a list that shows
     *   only views of the app, so its end counts as unknown in the first frame that shows a text. A
     *   fling can have begun by then, and the text can have grown.
     */
    private fun step(time: Long, wasSeen: Boolean = true) {
        var seconds = if (stepTime == 0L) 0f else max(time - stepTime, 0) / NANOSECONDS_PER_SECOND
        stepTime = max(time, stepTime)
        follower.glides = ValueAnimator.areAnimatorsEnabled()
        val height = max(parent.height - parent.paddingTop - parent.paddingBottom, 0)
        end.update()
        for (count in 1..MOST_STEPS) {
            val isKnown = wasSeen || parent is FrameLayout || end.distance == 0 || follower.followsEnd
            val distance = follower.step(end.distance, end.isExact && isKnown, height, seconds)
            if (distance == 0) break
            ScrollAnchor.scroll(parent, distance)
            frameRate.noteMove()
            val isTakenBack = takeBack(time / NANOSECONDS_PER_MILLISECOND)
            end.update()
            blockedFrames = if (end.distance == latestDistance) blockedFrames + 1 else 0
            latestDistance = end.distance
            if (distance < height || isTakenBack) break
            seconds = 0f
        }
        waitForFrame()
    }

    /** Notes where the content is, so that the next frame can tell whether it moved. */
    private fun notePlace() {
        isPlaceUnknown = false
        offset = parent.scrollY
        texts.removeAll { it.shownBy() == null }
        for (text in texts) text.top = text.shownBy()!!.topIn(parent)
        if (parent is FrameLayout) return
        val topmost =
            (0 until parent.childCount)
                .map(parent::getChildAt)
                .filter { it.bottom > parent.paddingTop }
                .minByOrNull { it.top }
        if (row.get() !== topmost) row = WeakReference(topmost)
        rowTop = topmost?.top ?: 0
    }

    /**
     * Notes a text that the frame shows, which is new to the reader if its row is.
     *
     * The content already went to its end in this frame, but not for this text.
     */
    private fun note(text: MarkdownView) {
        val document = text.document ?: return
        if (text.scrollAdjustment != MarkdownScrollAdjustment.AUTOMATIC) return
        texts += ShownText(document.reference, text.topIn(parent))
        documents += document.reference
        val isNew = showsNewRows && document.reference !in earlierDocuments
        if (!isNew || document.isFinished) return
        handle(ScrollEvent.TEXT_GREW)
        step(stepTime)
        notePlace()
    }

    /**
     * Asks for the next frame if the content moves on.
     *
     * A scrolling view of the app can refuse to scroll, and one in a fling takes each move back. Such
     * a view gets no more frames after a while, until something changes in it.
     */
    private fun waitForFrame() {
        if (isWaiting || blockedFrames > MOST_BLOCKED_FRAMES || !follower.needsFrame) return
        isWaiting = true
        Choreographer.getInstance().postFrameCallback(this)
    }

    /** What a scrolling view has room for. */
    private class Size(parent: ViewGroup) {
        private val width = parent.width
        private val height = parent.height
        private val top = parent.paddingTop
        private val bottom = parent.paddingBottom

        fun isOf(parent: ViewGroup): Boolean =
            width == parent.width &&
                height == parent.height &&
                top == parent.paddingTop &&
                bottom == parent.paddingBottom
    }

    companion object {
        /** The most screens by which a reader goes to the end of a list in one frame. */
        private const val MOST_STEPS = 10
        private const val MOST_BLOCKED_FRAMES = 100

        /** The longest time in milliseconds for which a fling can stand still at its turning point. */
        private const val LONGEST_PAUSE = 200L
        private const val NANOSECONDS_PER_SECOND = 1e9f
        private const val NANOSECONDS_PER_MILLISECOND = 1_000_000L

        /** Returns the scroller of a scrolling view, or `null` before a text in it needed one. */
        fun of(parent: ViewGroup): EndScroller? =
            parent.getTag(R.id.markdown_end_scroller) as? EndScroller

        /** Returns the scroller that all texts in a scrolling view share. */
        fun sharedBy(parent: ViewGroup): EndScroller =
            of(parent) ?: EndScroller(parent).also { parent.setTag(R.id.markdown_end_scroller, it) }
    }
}
