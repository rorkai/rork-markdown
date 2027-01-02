package com.rork.markdown.frames

import android.animation.ValueAnimator
import android.view.Choreographer
import android.view.View
import android.view.ViewGroup
import android.view.animation.AnimationUtils
import com.rork.markdown.InternalMarkdownApi
import com.rork.markdown.MarkdownDocument
import com.rork.markdown.MarkdownScrollAdjustment
import com.rork.markdown.MarkdownView
import com.rork.markdown.R
import java.lang.ref.WeakReference
import kotlin.math.max

/**
 * Scrolls a view to the end of its content while the texts in it grow, for a reader who is there.
 *
 * All texts in the scrolling view share one, which stays with that view. So do all texts in a
 * scrolling layout of Compose. An [EndFollower] decides whether the reader follows the end. Android
 * has no events for most of what it needs to know, so this class compares each frame with the one
 * before.
 *
 * The view scrolls at the start of a frame, as it does in a fling, so the rows that come in are
 * prepared like all others. Only the first step after a rest comes later, once a layout shows that
 * the content grew.
 */
@OptIn(InternalMarkdownApi::class)
internal class EndScroller private constructor(private val content: ScrolledContent, density: Float) :
    Choreographer.FrameCallback, ScrolledLayout.Follower {
    private val follower = EndFollower(density)

    /**
     * The texts that the window showed in the latest frame, or prepared so far in this one.
     *
     * The app can remove them while the scrolling view stays, so this and all below keep nothing alive.
     */
    private val texts = ArrayList<ShownText>()

    /** The documents of the texts, and those of the frame before the one that the window prepares. */
    private var documents = HashSet<WeakReference<MarkdownDocument>>()
    private var earlierDocuments = HashSet<WeakReference<MarkdownDocument>>()

    /** Whether nothing is known about the place of the content in the latest frame. */
    private var isPlaceUnknown = true

    /**
     * What the content had room for in the latest frame, or `null` before the first one.
     *
     * A view can ask for this while Compose measures it, which must not look at the state of a layout.
     */
    private var size: ContentSize? = null

    /** The number of texts with a finger on them, and one more while a finger scrolls the content. */
    private var touches = 0
    private var isDragged = false

    /**
     * Whether another text takes the place of the one that the reader read, and the window has yet to
     * prepare a frame with it, or to draw that frame.
     */
    private var isReplaced = false
    private var isReplacedInDrawing = false

    /** Whether the reader selected text, or a screen reader reads a line. */
    private var isTextHeld = false

    /** Whether a text grew since the last touch. */
    private var hasGrown = false

    /** The wait of a reader who is at the end only because all content fits, or `null` for any other. */
    private var wait: EndWait? = null

    /**
     * Whether a list that keeps its end by itself moves back for a text that grew there.
     *
     * The content then glides to the new end, or stays if the reader holds the text. Without a text
     * that grew, nothing takes the reader to the end again, for example when an estimated height
     * becomes exact.
     */
    override val decidesAtEnd: Boolean
        get() = hasGrown || isTextHeld || touches > 0

    /** Whether the content moves on at the start of the next frame. */
    var isWaiting = false
        private set

    /** Whether the display calls this at the start of the next frame. */
    private var isPosted = false

    /** The times of the first and the latest frame that the window prepared. */
    private var firstTime = 0L
    private var preparedTime = 0L

    /** The number of frames that the window prepared, because two of them can have the same time. */
    private var frameCount = 0

    /** The time of the latest frame in which the content scrolled. */
    private var scrolledTime = 0L

    /**
     * Whether a text that no earlier frame showed belongs to a new row.
     *
     * The first frame shows only such texts, and a scroll brings in rows that were there before.
     */
    private var showsNewRows = false

    /** The time of the latest step, in nanoseconds. */
    private var stepTime = 0L

    /** What asks for the frames of the glide, or `null` while nothing moves. */
    private var frameRate: FrameRate? = null

    /** The distance to the end after the latest move, and the moves in a row that left it so. */
    private var latestDistance = 0
    private var blockedFrames = 0

    /** Whether the reader follows the end, so that they are there again in another view. */
    val followsEnd: Boolean
        get() = follower.followsEnd

    /**
     * Goes to the end if the scrolling view shows its first frame, and does nothing after that.
     *
     * Another text can have prepared that frame already.
     */
    fun returnToEnd() {
        if (preparedTime != firstTime) return
        follower.returnToEnd()
        waitForFrame()
    }

    /**
     * Notes that a document got more text or ended, unless the reader waits for a later one.
     *
     * The app can also have scrolled just before, which shows only in the next frame.
     */
    fun noteGrowth(document: MarkdownDocument) {
        val event = if (document.isFinished) ScrollEvent.TEXT_FINISHED else ScrollEvent.TEXT_GREW
        val wait = wait
        if (wait?.endsWith(document.reference) == false) wait.heldGrowth = event else handle(event)
    }

    /**
     * Notes what happened to a text in the scrolling view.
     *
     * Two fingers can be on two texts, and the last one to lift lets the content go.
     */
    fun handle(event: ScrollEvent) {
        if (event == ScrollEvent.TOUCHED) touches++
        if (event == ScrollEvent.LET_GO && --touches > 0) return
        when (event) {
            ScrollEvent.TEXT_GREW,
            ScrollEvent.TEXT_FINISHED -> {
                hasGrown = true
                wait = null
            }
            ScrollEvent.TOUCHED -> {
                hasGrown = false
                wait = wait?.takeIf { it.endsOnlyWithLaterDocument }?.also { it.heldGrowth = null }
                noteRoom()
            }
            ScrollEvent.DOCUMENT_REPLACED -> {
                hasGrown = false
                wait = null
            }
            else -> {}
        }
        follower.handle(event)
        waitForFrame()
    }

    /** Forgets what the reader followed. */
    private fun forget() {
        hasGrown = false
        wait = null
        follower.handle(ScrollEvent.DOCUMENT_REPLACED)
    }

    /** Notes that another text takes the place of a document, which counts if the reader read it. */
    fun replace(document: MarkdownDocument) {
        if (readText()?.reference === document.reference) replaceReadText()
    }

    /** Returns the text that the reader read in the latest frame, which is the topmost one. */
    private fun readText(): ShownText? =
        texts.filter { it.top + it.height > 0 }.minByOrNull { it.top }

    private fun replaceReadText() {
        isReplaced = content.changesInDrawing
        handle(ScrollEvent.DOCUMENT_REPLACED)
    }

    /**
     * Forgets once more what the reader followed before another text took its place.
     *
     * Content that changes while the window draws still has the end of the earlier text before that,
     * where the reader can be.
     */
    private fun finishReplacing() {
        if (isReplacedInDrawing) forget()
        isReplacedInDrawing = false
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
            if (preparedTime == 0L) firstTime = time
            showsNewRows = preparedTime != 0L
            preparedTime = time
            frameCount++
            val wasSeen = texts.any { content.viewOf(it) != null }
            noteChanges(time)
            step(time * NANOSECONDS_PER_MILLISECOND, wasSeen)
            notePlace()
            if (scrolledTime == time) showsNewRows = false
            val latest = documents
            documents = earlierDocuments
            documents.clear()
            earlierDocuments = latest
            texts.clear()
            if (isReplaced) isReplacedInDrawing = true
            isReplaced = false
        }
        note(text)
        if (content.changesInDrawing) lookAtNextFrame()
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
        forget()
        Choreographer.getInstance().removeFrameCallback(this)
        isPosted = false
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
        isPosted = false
        isWaiting = false
        if (content.view?.isAttachedToWindow == true) {
            val time = frameTimeNanos / NANOSECONDS_PER_MILLISECOND
            finishReplacing()
            content.letFling(time)
            noteChanges(time)
            step(frameTimeNanos)
            notePlace()
        }
        followRate()
    }

    /** Asks for the frames that a glide needs, for the scrolling view and for the texts in it. */
    private fun followRate() {
        if (isWaiting == (frameRate != null)) return
        val rate = frameRate ?: FrameRate(content.view ?: return)
        rate.follow(Motion.GLIDE, isWaiting)
        frameRate = rate.takeIf { isWaiting }
        for (text in texts) text.view?.frameRate?.follow(Motion.GLIDE, isWaiting)
    }

    /** Runs a scroll that neither the app nor the reader asked for. */
    fun scroll(work: () -> Unit) {
        val before = content.move(texts)
        work()
        val after = content.move(texts)
        if (before != null && after != null) noteMove(after - before) else isPlaceUnknown = true
    }

    /** Notes by how much a `ScrollView` moved itself in this frame, as in a fling. */
    fun noteFling(distance: Int) {
        if (distance == 0) return
        val time = AnimationUtils.currentAnimationTimeMillis()
        scrolledTime = time
        content.noteFling(distance, time)
        noteScroll(ScrollEvent.FLUNG, distance)
    }

    /** Notes that the reader or the app scrolled, who no longer wait at the top then. */
    private fun noteScroll(event: ScrollEvent, distance: Int) {
        wait?.heldGrowth?.let(::handle)
        wait = null
        follower.handle(event, distance)
    }

    /** Notes that a layout moved the content of the scrolling view up by a distance. */
    fun noteMove(distance: Int) {
        content.noteMove(distance)
        for (text in texts) text.top -= distance
    }

    /**
     * Tells the follower what the reader and the app did since the latest frame.
     *
     * A list that lays out its rows from another one at a new size did not scroll.
     *
     * A view that is as high as its content gets higher with each line, up to some height. The reader
     * sees more then, so this is no other size that takes them to the end at once.
     *
     * A layout of Compose does not tell why it lets go of a text. If nobody scrolled, the text did not
     * leave the screen, so the app shows something else in its place.
     */
    private fun noteChanges(time: Long) {
        val newSize = content.size
        val earlierSize = size ?: newSize
        val hasNewSize = newSize != earlierSize
        if (hasNewSize && !newSize.isOnlyHigherThan(earlierSize)) follower.handle(ScrollEvent.RESIZED)
        size = newSize
        if (content.isDragged != isDragged) {
            isDragged = !isDragged
            handle(if (isDragged) ScrollEvent.TOUCHED else ScrollEvent.LET_GO)
        }
        val distance = if (hasNewSize && !content.keepsPlace) 0 else scrolledDistance()
        if (distance != 0) {
            scrolledTime = time
            val isFling = content.isFling(distance, time, isTouched = touches > 0)
            noteScroll(if (isFling) ScrollEvent.FLUNG else ScrollEvent.SCROLLED, distance)
        } else if (!hasNewSize && content.changesInDrawing) {
            val read = readText()
            if (read != null && content.viewOf(read) == null) replaceReadText()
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
        val move = content.move(texts) ?: -content.size.height
        return if (move < 0 && !content.canScrollDown) 0 else move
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
        val height = content.size.height
        content.findEnd()
        for (count in 1..MOST_STEPS) {
            val isKnown =
                wasSeen || !content.isList || content.distance == 0 || follower.followsEnd
            val isExact = content.isExact && isKnown
            val distance = follower.step(content.distance, isExact, height, seconds)
            if (distance == 0) break
            content.scrollBy(distance)
            frameRate?.noteMove()
            val isTakenBack = takeBack(time / NANOSECONDS_PER_MILLISECOND)
            content.findEnd()
            blockedFrames = if (content.distance == latestDistance) blockedFrames + 1 else 0
            latestDistance = content.distance
            if (distance < height || isTakenBack) break
            seconds = 0f
        }
        waitForFrame()
    }

    /**
     * Lets a fling take back the step of the glide in this frame.
     *
     * @return Whether it did.
     */
    private fun takeBack(time: Long): Boolean {
        val distance = content.takeBack(time)
        if (distance == 0) return false
        scrolledTime = time
        noteScroll(ScrollEvent.FLUNG, distance)
        return true
    }

    /** Notes where the content is, so that the next frame can tell whether it moved. */
    private fun notePlace() {
        isPlaceUnknown = false
        wait?.heldGrowth = null
        content.notePlace()
        noteRoom()
        texts.removeAll { content.viewOf(it) == null }
        for (text in texts) {
            val view = content.viewOf(text)!!
            text.top = content.topOf(view)
            text.height = view.height
        }
    }

    /**
     * Notes a text that the frame shows, which is new to the reader if its row is.
     *
     * The content already went to its end in this frame, but not for this text. Only a list has rows. A
     * new text elsewhere takes the reader along once it grows.
     */
    private fun note(text: MarkdownView) {
        val document = text.document ?: return
        if (text.scrollAdjustment != MarkdownScrollAdjustment.AUTOMATIC) return
        if (!content.holds(text)) return
        texts += ShownText(document.reference, content.topOf(text), text.height)
        documents += document.reference
        wait?.note(document.reference, frameCount)
        val isNew = content.isList && showsNewRows && document.reference !in earlierDocuments
        if (!isNew || document.isFinished) return
        handle(ScrollEvent.TEXT_GREW)
        step(stepTime)
        notePlace()
    }

    /**
     * Lets a reader wait for a text to grow while all content fits on the screen.
     *
     * The end is where they are then, but they did not choose it. Once other content than a new row makes
     * it all too tall, they wait for a later document.
     */
    private fun noteRoom() {
        if (hasGrown) return
        if (content.fits) {
            val latest = wait?.takeUnless { it.endsOnlyWithLaterDocument }
            wait = (latest ?: EndWait(documents, frameCount)).also { it.rowCount = content.rowCount }
            return
        }
        val wait = wait ?: return
        if (wait.endsOnlyWithLaterDocument) return
        if (!content.canScrollDown || content.isList && wait.hasNewRow(content.rowCount)) {
            this.wait = null
        } else {
            wait.endsOnlyWithLaterDocument = true
        }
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
        lookAtNextFrame()
    }

    /** Looks at the content once more at the start of the next frame, which need not draw anything. */
    private fun lookAtNextFrame() {
        if (isPosted) return
        isPosted = true
        Choreographer.getInstance().postFrameCallback(this)
    }

    /** Lets the content go on, for which no frame comes by itself. */
    override fun onDragEnd() = lookAtNextFrame()

    companion object {
        /** The most screens by which a reader goes to the end of a list in one frame. */
        private const val MOST_STEPS = 10
        private const val MOST_BLOCKED_FRAMES = 100

        private const val NANOSECONDS_PER_SECOND = 1e9f
        private const val NANOSECONDS_PER_MILLISECOND = 1_000_000L

        /** Returns the scroller of a scrolling view, or `null` before a text in it needed one. */
        fun of(parent: ViewGroup): EndScroller? =
            parent.getTag(R.id.markdown_end_scroller) as? EndScroller

        /** Returns the scroller of a scrolling layout, or `null` before a text in it needed one. */
        fun of(layout: ScrolledLayout): EndScroller? = layout.follower as? EndScroller

        /** Returns the scroller that all texts in a scrolling view share. */
        fun sharedBy(parent: ViewGroup): EndScroller =
            of(parent)
                ?: EndScroller(ViewContent.of(parent), parent.density).also {
                    parent.setTag(R.id.markdown_end_scroller, it)
                }

        /** Returns the scroller that all texts in a scrolling layout share, for one of these texts. */
        fun sharedBy(layout: ScrolledLayout, text: MarkdownView): EndScroller =
            of(layout)
                ?: EndScroller(LayoutContent(layout), text.density).also { layout.follower = it }

        private val View.density: Float
            get() = resources.displayMetrics.density
    }
}
