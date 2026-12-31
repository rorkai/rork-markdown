package com.rork.markdown.frames

import android.graphics.Rect
import android.view.View
import android.view.ViewGroup
import android.view.animation.AnimationUtils
import android.widget.AbsListView
import android.widget.FrameLayout
import android.widget.ScrollView
import com.rork.markdown.InternalMarkdownApi
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min

/**
 * Keeps the text on the screen in its place while text above it gets another height.
 *
 * The scrolling view around the text has to move by the same distance, but not at once. A
 * [ScrollView] in the middle of a fling takes such a move back before it draws. The view therefore
 * draws its text higher by [shift] at first and is that much shorter, so nothing moves on the
 * screen. Once the text has rested for some frames, the view gets its whole height, and the
 * scrolling view moves in the same frame, once for all texts in it.
 *
 * A finger that never rests can put this off, but the distance stays small. It is the error of the
 * estimated heights above the reader, and each of them becomes exact only once.
 *
 * A [layout] of Compose moves in the next frame instead, because it can do that during a fling. It
 * lays out while the window draws, so the views and its place change together.
 */
@OptIn(InternalMarkdownApi::class)
internal class ScrollAnchor(private val view: View) {
    /**
     * How far above its place in the view the text is drawn, in pixels.
     *
     * It is negative when the text above became shorter.
     */
    var shift = 0
        private set

    /** Whether the reader stays at their line when the text above them gets another height. */
    var keepsReader = true
        set(value) {
            field = value
            if (!value) dropShift()
        }

    private val nextFrame = Runnable(::onFrame)
    private var isWaiting = false
    private var restingFrames = 0
    private var latestTop = 0

    /** Whether the view gets its whole height in the next layout. */
    private var getsHeight = false

    /** Where a view was in its scrolling view, and how high it was, before a layout. */
    private class Before(val top: Int, val height: Int)

    /** Where the view was before the layout that measures it, or `null` between two layouts. */
    private var before: Before? = null

    /** How much higher the view became below the reader, in a [layout] that keeps the lower edge. */
    private var growthBelow = 0

    /** The height of the view that [growthBelow] counts from, or `null` for a new text or limit. */
    private var knownHeight: Int? = null

    /** How much lower the view is than its text, until the scrolling view or the [layout] moves. */
    val heldHeight: Int
        get() = shift + growthBelow

    /** The part of [shift] that the view got as height in the latest layout, or 0. */
    private var addedHeight = 0

    /** The part of [growthBelow] that the view got as height in the latest layout, or 0. */
    private var addedBelow = 0

    /** The scrolling layout around the view, or `null` when only views can scroll it. */
    var layout: ScrollingLayout? = null
        set(value) {
            field = value
            layoutTop = null
            notedPosition = value?.position
        }

    private val keepsLowerEdge: Boolean
        get() = layout?.keepsLowerEdge == true

    /**
     * Notes the height that the view gets for a text that nobody reads yet, or whose line the
     * [layout] scrolls to.
     */
    fun noteHeight(height: Int) {
        knownHeight = height
    }

    /**
     * Starts to count anew, because the app gives the view another limit for its height, or because
     * the text has another width and the [layout] scrolls to the line of the reader.
     */
    fun forgetHeight() {
        knownHeight = null
    }

    /** What the texts in the same [layout] have in common, or `null` without one. */
    val layoutId: Any?
        get() = layout?.id

    /** The position that the [layout] has unless the app or the reader moves it. */
    private var notedPosition: Any? = null

    /** Whether the app or the reader moved the [layout] since the text last looked. */
    val isMovedAway: Boolean
        get() = notedPosition?.let { layout?.isMovedFrom(it) } == true

    /** Whether the [layout] showed content before the text of this view. */
    val hasEarlierContent: Boolean
        get() = layout?.hasContent == true

    /** Whether the view shows at its place, which the [layout] may not have given it yet. */
    val isPlaced: Boolean
        get() = layout?.isPlaced != false

    /** Where the reader reads from in the window, as the [layout] said in the latest frame. */
    private var layoutTop: Int? = null

    /** Whether the [layout] scrolls the text, and not a view. */
    val isInLayout: Boolean
        get() = layoutTop != null

    /**
     * Where the view was in its scrolling view at the latest [noteReader], or `null` once it is
     * hidden.
     */
    private var notedPlace: Int? = null

    /** The rows of the list around the view at the latest [noteList]. */
    private var rows: ListRows? = null

    /** The time of the first frame since which the screen shows the view, or `null` if it does not. */
    private var shownSince: Long? = null

    /** Whether the screen showed something of the view in the frame before. */
    val wasShown: Boolean
        get() = shownSince?.let { it < AnimationUtils.currentAnimationTimeMillis() } == true

    /**
     * How far below the top of the scrolling view the reader read from at the latest [noteReader].
     *
     * The scrolling view can get another padding with its width, and its content moves only in the
     * layout after that.
     */
    private var notedInset: Int? = null

    /** Whether the view shows other text than at the latest [noteReader]. */
    val hasMoved: Boolean
        get() = notedPlace != scrollingParent()?.let(::contentTopIn)

    /** Whether the latest layout gave the view another height, and nothing has moved for it yet. */
    val hasNewHeight: Boolean
        get() = before?.let { getsHeight || it.height != view.height } == true

    /** Whether the view showed text in this window. */
    private var hasShown = false

    /** Where the view was in its window in the latest frame, whether or not the screen showed it. */
    private var framePlace: Int? = null
    private val visible = Rect()
    private val place = IntArray(2)

    /**
     * Keeps the text in its place after the text above it became longer by a distance.
     *
     * A view without a window has no reader, so its text stays in its usual place.
     *
     * @param height The height that the view gets for the text now.
     */
    fun add(distance: Int, height: Int) {
        if (!view.isAttachedToWindow) return
        val growth = height - (knownHeight ?: height)
        noteHeight(height)
        if (!keepsReader) return
        if (isInLayout) {
            val below = if (keepsLowerEdge) growth - distance else 0
            shift += distance
            growthBelow += below
            if (distance != 0 || below != 0) view.postInvalidateOnAnimation()
            return
        }
        hold(distance)
    }

    /** Does the same for a view that ends above the reader, because the app limits its height. */
    fun addAbove(height: Int) = add(height - (knownHeight ?: height), height)

    /** Draws the text higher by a distance until a view that scrolls moves by it. */
    private fun hold(distance: Int) {
        shift += distance
        if (shift == 0 || isWaiting || getsHeight) return
        restingFrames = 0
        latestTop = top()
        waitForFrame()
    }

    /**
     * Ends the distance after a jump of a screen or more that ends near the start of the text.
     *
     * Nothing that the reader saw is left there, so an app that scrolls to the start gets there.
     * Farther down the distance stays, because a fast fling with a slow frame jumps too.
     *
     * @param top The height from the start of the view's content down to its [readerTop].
     */
    private fun followJump(top: Int) {
        if (hasJumped() && top < abs(shift)) shift = 0
        hasShown = true
        framePlace = top()
    }

    /** How far down the view moved in its window since the latest frame, or `null` without one. */
    val move: Int?
        get() = framePlace?.let { top() - it }

    /** Returns whether the view moved by a screen or more since the latest frame. */
    fun hasJumped(): Boolean {
        val move = move ?: return false
        val height = if (isInLayout) layout?.height else scrollingParent()?.height
        return abs(move) >= (height ?: Int.MAX_VALUE)
    }

    /** Moves the text up to the reader when there would be empty room above it. */
    private fun closeRoom(top: Int) {
        shift = max(shift, -max(top, 0))
    }

    /**
     * Ends the distance once the reader comes to the start of the text, where they would see that
     * text is missing or that there is empty room.
     *
     * The view then gets its whole height at once, and the scrolling view moves with it. A
     * [ScrollView] in a fling takes that move back, so there the start of the text stays at the top
     * of the screen until the scrolling view has moved past the room.
     *
     * A jump from rest that puts the start at the top of the scrolling view comes from the app,
     * because a finger needs several frames. The start of the text then stays there.
     *
     * @param readerTop Where the reader reads from in the view, as [readerTop] returns it.
     * @return Whether the view needs another layout before it shows the start.
     */
    fun meetStart(readerTop: Int): Boolean {
        val top = readerTop - view.paddingTop
        followJump(top)
        if (isInLayout) return false
        val lacksText = shift > 0 && readerTop == 0
        val showsRoom = shift < 0 && top < -shift
        if (getsHeight || !lacksText && !showsRoom) return getsHeight
        val hasJumped = restingFrames > 1 && top() != latestTop
        val isInFling = scrollingParent()?.let(Flings::moves) == true
        when {
            hasJumped && isStartAtTop() -> {
                shift = 0
                view.invalidate()
            }
            showsRoom && isInFling -> closeRoom(top)
            else -> getsHeight = true
        }
        return getsHeight
    }

    /** Returns whether the scrolling view shows its own start, or that of the view at its top. */
    private fun isStartAtTop(): Boolean {
        val parent = scrollingParent() ?: return true
        return !canScroll(parent, -1) || contentTopIn(parent) == insetOf(parent)
    }

    /**
     * Remembers for which place of the view the text of the reader is noted.
     *
     * The reader can scroll on before a layout, and the noted text is then not the one they see. If
     * they came to the start of the text, it moves up to them, unless the next layout ends the
     * distance.
     *
     * @param top The height from the start of the view's content down to its [readerTop].
     */
    fun noteReader(top: Int) {
        followJump(top)
        if (!getsHeight) closeRoom(top)
        shownSince = shownSince ?: AnimationUtils.currentAnimationTimeMillis()
        if (isInLayout) {
            notedPlace = contentTop()
            notedInset = layoutTop
            return
        }
        val parent = scrollingParent()
        notedPlace = parent?.let(::contentTopIn)
        notedInset = parent?.let(::insetOf)
    }

    /**
     * Notes what the list around the view shows in this frame.
     *
     * A list takes its rows out while it lays them out, so this is the last time to look.
     */
    fun noteList() {
        rows = scrollingParent()?.let(ListRows::of)
    }

    /** Whether the list around the view got another width since the latest frame. */
    val hasNewListWidth: Boolean
        get() = rows?.hasNewWidth == true

    /**
     * Returns how many pixels the view started below where the reader reads from in the frame before,
     * or `null` when it did not show.
     */
    fun latestStart(): Int? = notedInset?.let { inset -> notedPlace?.minus(inset) }

    /** Returns the rows of a list before the layout that measures the view now. */
    fun rowsIn(list: ViewGroup): ListRows? {
        val noted = notedPlace ?: return null
        return rows?.movedBy(contentTopIn(list) - noted)
    }

    /** Notes where the view is while the screen shows nothing of it. */
    fun noteHidden() {
        forgetReader()
        framePlace = top()
    }

    /** Notes that the screen shows nothing of the view. */
    fun forgetReader() {
        notedPlace = null
        shownSince = null
    }

    /**
     * Ends the distance without a move of the scrolling view.
     *
     * This is for a view below the screen, where the reader does not see that it moves, and for one
     * whose scrolling view moves to the text of the reader anyway.
     */
    fun dropShift() {
        getsHeight = false
        before = null
        addedHeight = 0
        shift = 0
        addedBelow = 0
        growthBelow = 0
    }

    /**
     * Accepts the position that the [layout] has in this pass, unless somebody moved it there.
     *
     * The layout can come to its new end when its content becomes shorter. That shows only in the
     * pass itself, because the texts can move the layout away from there before the next frame.
     */
    fun acceptEnd() {
        if (!isMovedAway) notedPosition = layout?.position
    }

    /** Returns the height that keeps the view in the [layout] until it scrolls to a line, or 0. */
    fun heightToKeep(start: Int): Int = layout?.heightToKeep(start, view.height) ?: 0

    /** Asks the [layout] where it is, for the frame that the view prepares now. */
    fun findLayout() {
        layoutTop = layout?.readerTop()
    }

    /**
     * Asks the [layout] to move by the distance, in the same pass in which the view gets its height.
     *
     * At the end of its content, the layout may not go as far as the text becomes longer. The rest of
     * the distance then stays until the reader makes room for it. If the app sent the layout to
     * another place since the latest frame, that place counts, and the layout does not move.
     */
    fun moveLayout() {
        val layout = layout?.takeIf { isInLayout } ?: return
        val above = shift - addedHeight
        val below = growthBelow - addedBelow
        if (above != 0 || below != 0) {
            val distance = if (keepsLowerEdge) below else above
            val decidesAtEnd = layout.content?.follower?.decidesAtEnd == true
            val canMove = layout.roomFor(distance) != 0
            val staysAtEnd = keepsLowerEdge && layout.isAtStart && !(decidesAtEnd && canMove)
            val staysThere = staysAtEnd || isMovedAway && layout.isAtExactPlace
            val part = if (staysThere) distance else layout.roomFor(distance)
            addedHeight += if (keepsLowerEdge) above else part
            addedBelow += if (keepsLowerEdge) part else below
            if (part != 0 || keepsLowerEdge && above != 0) view.requestLayout()
            if (part != 0 && !staysThere) layout.scrollBy(part)
        }
        notedPosition = layout.position
    }

    /** Ends the part of the distance that the view got as height when the [layout] moved. */
    fun finishMove() {
        if (!isInLayout) return
        shift -= addedHeight
        growthBelow -= addedBelow
        addedHeight = 0
        addedBelow = 0
    }

    /**
     * Returns how many pixels the view started below where the reader reads from in the frame before,
     * or `null` when they do not need it to find the same line at another width.
     *
     * That is so for a text that did not show, and at the edge where the [layout] starts.
     */
    fun startInLayout(): Int? =
        latestStart()?.takeIf {
            keepsReader && it + view.height > 0 && layout?.isAtStart == false
        }

    /**
     * Asks the [layout] to scroll until a height of the view is where the reader reads from, for the
     * height that the view gets then.
     */
    fun scrollLayoutTo(height: Int, viewHeight: Int) {
        layout?.scrollTo(height, viewHeight)
        notedPosition = layout?.position
    }

    /** Returns whether a height of the view is where the reader reads from in the [layout]. */
    fun isAt(height: Int): Boolean = layoutTop == contentTop() + height

    /** Returns how much shorter than its text the view is in the layout that measures it now. */
    fun onMeasure(): Int {
        if (isInLayout) return heldHeight - addedHeight - addedBelow
        if (getsHeight || wasShown) {
            before = before ?: Before(topIn(scrollingParent()), view.height)
        }
        if (!getsHeight) return shift
        addedHeight = shift
        return 0
    }

    /**
     * Forgets where the view was before the layout, and ends the part of the distance that it got as
     * height.
     *
     * A text that got another width in the same layout can have moved farther than that.
     */
    fun finishLayout() {
        before = null
        if (!getsHeight) return
        getsHeight = false
        val rest = shift - addedHeight
        addedHeight = 0
        shift = 0
        if (rest != 0) hold(rest)
    }

    /**
     * Moves the views around the text to where this frame shows them.
     *
     * A [ScrollView] in a fling does that only while it draws, which is too late to lay out what
     * comes into view. At the end of its content, it first uses a part of the fling to take back
     * the stretch of an overscroll, and moves by that part when it is asked again. The place is
     * final once a call changes nothing.
     */
    fun finishScroll() {
        for (parent in parents()) {
            val start = parent.scrollY
            letMove(parent)
            Flings.note(parent, parent.scrollY != start)
            EndScroller.of(parent)?.noteFling(parent.scrollY - start)
        }
    }

    /**
     * Returns the view around the text that scrolls up or down with a single child, as a
     * [ScrollView] does, or `null` without any.
     *
     * A list does not count.
     */
    fun scrollView(): FrameLayout? = scrollingParent() as? FrameLayout

    /**
     * Returns how many pixels the view starts below where the reader reads from in a scrolling view
     * around it, or `null` when they do not need it to find the same line at another width.
     *
     * That is so for a text that does not show or shows only under a bar, and for one that has not
     * shown in this window yet, such as that of a new row. It is also so at the very top, where the
     * reader stays anyway. The window of a replaced activity is hidden already, so only the views in
     * it count.
     */
    fun startIn(parent: ViewGroup): Int? {
        if (!hasShown) return null
        val isHidden =
            generateSequence(view) { it.parent as? View }
                .takeWhile { it !== parent }
                .any { it.visibility != View.VISIBLE }
        if (isHidden || !canScroll(parent, -1) || !view.getLocalVisibleRect(visible)) return null
        val visibleBottom = visible.bottom
        val start = contentTopIn(parent) - (notedInset ?: insetOf(parent))
        return start.takeIf { it + visibleBottom > 0 }
    }

    /**
     * Scrolls until a height of the view is at the top of its [scrollingParent].
     *
     * A [ScrollView] in a fling takes the move back, and then the text moves by it instead.
     *
     * @return Whether it got there, which a scrolling view with too little content below does not.
     */
    fun scrollTo(height: Int): Boolean {
        val parent = scrollingParent() ?: return false
        scroll(parent, contentTopIn(parent) + height - insetOf(parent))
        val isThere = contentTopIn(parent) + height == insetOf(parent)
        val offset = parent.scrollY
        parent.computeScroll()
        framePlace = top()
        hold(offset - parent.scrollY)
        return isThere
    }

    /** Forgets the distance, when the view shows another text or leaves its window. */
    fun reset() {
        view.removeCallbacks(nextFrame)
        isWaiting = false
        getsHeight = false
        before = null
        addedHeight = 0
        hasShown = false
        framePlace = null
        notedPlace = null
        notedInset = null
        rows = null
        shift = 0
        addedBelow = 0
        growthBelow = 0
        knownHeight = null
    }

    fun isAbove(other: ScrollAnchor): Boolean = top() < other.top()

    /**
     * Returns whether a view that is not on the screen moves the reader when it gets another height.
     *
     * A [layout] that keeps the lower edge of its content is moved by what lies below the reader.
     */
    fun movesReader(): Boolean = isAboveScreen() != keepsLowerEdge

    /** Returns whether a view that is not on the screen lies above what the reader sees. */
    fun isAboveScreen(): Boolean {
        layoutTop?.let { return top() < it }
        val parent = scrollingParent() ?: return false
        return topIn(parent) < 0
    }

    /**
     * Looks whether the text rests, once in each frame.
     *
     * Only a distance keeps this going, and it draws nothing. The layout at the end asks for the
     * frame that it needs. The wait is over at once when the reader comes to the start of the text,
     * as [meetStart] explains.
     *
     * The wait is also over at once without a scrolling view, where the text can only move. A list
     * does not know whether it can scroll while it lays out its rows, so this is the place to look.
     *
     * The app can have scrolled since the last frame, so that comes first.
     */
    private fun onFrame() {
        isWaiting = false
        if (getsHeight || isInLayout) return
        val isVisible = view.getLocalVisibleRect(visible)
        val meetsStart = isVisible && meetStart(readerTop(visible.top))
        if (shift == 0) return
        val top = top()
        restingFrames = if (top == latestTop) restingFrames + 1 else 0
        latestTop = top
        val isOver = meetsStart || restingFrames >= RESTING_FRAMES || scrollingParent() == null
        if (isOver) {
            getsHeight = true
            view.requestLayout()
        } else {
            waitForFrame()
        }
    }

    private fun waitForFrame() {
        isWaiting = true
        view.postOnAnimation(nextFrame)
    }

    /**
     * Returns where the reader reads from in the view, when the screen shows it from [visibleTop].
     *
     * A scrolling view that does not clip to its padding also shows text above that. It lies under
     * a bar then, such as the status bar, which is what the app keeps the padding free for.
     */
    fun readerTop(visibleTop: Int): Int {
        layoutTop?.let { return max(visibleTop, it - contentTop()) }
        val parent = scrollingParent() ?: return visibleTop
        return max(visibleTop, insetOf(parent) - contentTopIn(parent))
    }

    /**
     * Returns how far below its top a scrolling view shows its content, which is below its padding.
     *
     * A view around the scrolling view can hide its top, and even more than the padding.
     */
    private fun insetOf(parent: ViewGroup): Int {
        val isVisible = parent.getLocalVisibleRect(visible)
        val hiddenHeight = if (isVisible) visible.top - parent.scrollY else 0
        return max(parent.paddingTop, hiddenHeight)
    }

    /**
     * Returns the top of what the view shows in a scrolling view around it.
     *
     * An app can scroll the view itself.
     */
    private fun contentTopIn(parent: ViewGroup): Int = topIn(parent) - view.scrollY

    /**
     * Returns the top of the view in a view around it, or in its window for `null`.
     *
     * This is the place that the layout gave it. The item animator of a list can show the row at its
     * earlier place at first, so that it slides to the new one.
     */
    fun topIn(parent: ViewGroup?): Int =
        generateSequence(view) { it.parent as? View }
            .takeWhile { it !== parent }
            .sumOf { it.top - ((it.parent as? View)?.scrollY ?: 0) }

    /** Returns the top of the view in its window, where the next pass of a [layout] puts it. */
    private fun top(): Int {
        view.getLocationInWindow(place)
        return place[1] - pendingScroll
    }

    /** How far the [layout] moves the view up in its next pass. */
    val pendingScroll: Int
        get() = if (isInLayout) layout?.pendingScroll ?: 0 else 0

    /**
     * Finds the part of the view that the screen shows, after the next pass of a [layout].
     *
     * @param part Gets the part, in the coordinates of the view.
     * @return Whether the screen shows any of it.
     */
    fun findVisiblePart(part: Rect): Boolean {
        val top = layoutTop
        val height = layout?.height
        if (top == null || height == null || pendingScroll == 0) return view.getLocalVisibleRect(part)
        val place = top()
        val start = max(top, 0) - place
        val end = min(top + height, view.rootView.height) - place
        part.set(0, max(start, 0), view.width, min(end, view.height))
        return part.top < part.bottom
    }

    /** Returns how far the view is below where the reader reads from in the [layout]. */
    fun topInLayout(): Int = top() - (layout?.readerTop() ?: 0)

    /** Returns the top of what the view shows in its window, because an app can scroll it itself. */
    private fun contentTop(): Int = top() - view.scrollY

    /**
     * Returns the nearest view around the text that scrolls up or down, or `null` without any.
     *
     * The view that Compose draws in also says that it can scroll, but it cannot move its content.
     * It differs from the others in that it does not delay the pressed state of its children.
     */
    fun scrollingParent(): ViewGroup? =
        parents().firstOrNull {
            it.shouldDelayChildPressedState() &&
                (canScroll(it, 1) || canScroll(it, -1))
        }

    /** Returns the views around the text that scroll, or could with more content. */
    fun scrollingViews(): Sequence<ViewGroup> =
        parents().filter { it.shouldDelayChildPressedState() }

    /**
     * Returns the nearest view around the text that delays the pressed state of its children, such
     * as a list that does not know yet whether it can scroll, or `null` without any.
     */
    fun container(): ViewGroup? = scrollingViews().firstOrNull()

    private fun parents(): Sequence<ViewGroup> =
        generateSequence(view.parent as? ViewGroup) { it.parent as? ViewGroup }

    companion object {
        /**
         * The frames without a move after which the text rests.
         *
         * The last pixels of a fling can take a few frames each, and the scrolling view must not
         * move before they are over.
         */
        private const val RESTING_FRAMES = 10

        /** The most times that a view around the text is asked to scroll on in one frame. */
        private const val MOST_SCROLL_CALLS = 4

        /**
         * Moves a scrolling view by the heights that its texts got in the latest layout.
         *
         * A `RecyclerView` can start at its end. It then keeps the lower edge of its rows, and all
         * that grows below the reader moves them up. What gets shorter there moves them down, but not
         * past the top of the list. Such a list moves back. At its end it does so only if
         * [EndScroller.decidesAtEnd] is `true`, and stays there otherwise.
         *
         * If the scrolling view moved in any other way during that layout, the app moved it and
         * knows the new heights, so its place counts. The exception is a scrolling view that came to
         * its end because the texts became shorter.
         */
        fun takeHeights(parent: ViewGroup?, anchors: List<ScrollAnchor>) {
            val (keeping, others) = anchors.partition { it.keepsReader }
            for (anchor in others) anchor.finishLayout()
            val moved = keeping.filter { it.hasNewHeight }
            val topmost = moved.minByOrNull { it.top() } ?: return
            val movedDown = topmost.topIn(parent) - topmost.before!!.top
            val growth = moved.sumOf { it.view.height - it.before!!.height }
            val distance = moved.sumOf { it.addedHeight } + movedDown
            for (anchor in moved) anchor.finishLayout()
            if (parent == null || distance == 0) return
            val isList = parent !is FrameLayout
            val isAtEnd = !canScroll(parent, 1)
            val decidesAtEnd = EndScroller.of(parent)?.decidesAtEnd == true
            val staysAtEnd = isAtEnd && (!decidesAtEnd || anchors.any { it.hasNewListWidth })
            val keptEnd = isList && movedDown == -growth && !staysAtEnd
            val cameToStart = isList && movedDown in 1..-growth && !canScroll(parent, -1)
            val cameToEnd = movedDown > 0 && distance < 0 && isAtEnd
            if (movedDown != 0 && !keptEnd && !cameToStart && !cameToEnd) return
            EndScroller.of(parent)?.noteMove(-movedDown)
            scroll(parent, distance)
            if (isList) stopSlides(parent, distance)
        }

        /**
         * Shows the rows in their places that a list moved in its layout and that moved back now.
         *
         * The item animator of a `RecyclerView` shows such a row at its earlier place at first, and
         * the row would slide from there although it is where it was.
         */
        private fun stopSlides(parent: ViewGroup, distance: Int) {
            for (index in 0 until parent.childCount) {
                val row = parent.getChildAt(index)
                if (row.translationY == -distance.toFloat()) row.translationY = 0f
            }
        }

        /**
         * Moves a scrolling view by a distance for a text in it, which is no scroll of the reader.
         */
        fun scroll(parent: ViewGroup, distance: Int) {
            val scroller = EndScroller.of(parent) ?: return move(parent, distance)
            scroller.scroll { move(parent, distance) }
        }

        /**
         * Moves a scrolling view by a distance, of which a list takes less than its height at once.
         *
         * This counts as a scroll of the reader, such as one with a key, and a move up ends the
         * following of the end. A text that keeps the reader in place uses [scroll].
         *
         * A move alone asks for a drawing only in the next frame, so the scrolling view is also told
         * to draw in this one.
         */
        fun move(parent: ViewGroup, distance: Int) {
            if (parent is AbsListView) {
                val most = max(parent.height - parent.paddingTop - parent.paddingBottom - 1, 1)
                var rest = distance
                while (rest != 0) {
                    val step = rest.coerceIn(-most, most)
                    parent.scrollListBy(step)
                    rest -= step
                }
            } else {
                parent.scrollBy(0, distance)
            }
            parent.invalidate()
        }

        /** Lets a view that moves itself, as in a fling, get to its place for this frame. */
        fun letMove(parent: ViewGroup) {
            for (call in 1..MOST_SCROLL_CALLS) {
                val before = parent.scrollY
                parent.computeScroll()
                if (parent.scrollY == before) break
            }
        }

        /**
         * Returns whether a view can scroll down or up, for a positive or a negative direction.
         *
         * When the scroll bar of a list counts whole rows only, so does its `canScrollVertically`.
         */
        fun canScroll(parent: ViewGroup, direction: Int): Boolean =
            if (parent is AbsListView) {
                parent.canScrollList(direction)
            } else {
                parent.canScrollVertically(direction)
            }
    }
}
