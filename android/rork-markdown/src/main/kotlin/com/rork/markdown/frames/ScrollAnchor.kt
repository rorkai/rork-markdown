package com.rork.markdown.frames

import android.graphics.Rect
import android.view.View
import android.view.ViewGroup
import android.view.animation.AnimationUtils
import android.widget.AbsListView
import android.widget.FrameLayout
import android.widget.ScrollView
import kotlin.math.abs
import kotlin.math.max

/**
 * Keeps the text on the screen in its place while text above it gets another height.
 *
 * The scrolling view around the text has to move by the same distance, but not at once. A
 * [ScrollView] in the middle of a fling takes such a move back before it draws. The view therefore
 * draws its text higher by [shift] at first and is that much shorter, so nothing moves on the
 * screen. Once the text has rested for some frames, the view gets its whole height, and the
 * scrolling view moves in the same frame.
 *
 * A finger that never rests can put this off, but the distance stays small. It is the error of the
 * estimated heights above the reader, and each of them becomes exact only once.
 */
internal class ScrollAnchor(private val view: View) {
    /**
     * How far above its place in the view the text is drawn, in pixels.
     *
     * It is negative when the text above became shorter.
     */
    var shift = 0
        private set

    private val nextFrame = Runnable(::onFrame)
    private var isWaiting = false
    private var restingFrames = 0
    private var latestTop = 0

    /** Whether the view gets its whole height in the next layout. */
    private var getsHeight = false

    /** Where the view was before it got its whole height, or `null` until then. */
    private var topBefore: Int? = null

    /** Where the view was in its window when it last showed text there. */
    private var shownPlace: Int? = null
    private var hasNewWidth = false
    private val visible = Rect()
    private val place = IntArray(2)

    /**
     * Keeps the text in its place after the text above it became longer by a distance.
     *
     * A view without a window has no reader, so its text stays in its usual place.
     */
    fun add(distance: Int) {
        if (!view.isAttachedToWindow) return
        shift += distance
        if (shift == 0 || isWaiting || getsHeight) return
        restingFrames = 0
        latestTop = top()
        waitForFrame()
    }

    /**
     * Notes what a view on the screen shows of its text now.
     *
     * After a jump of a screen or more, nothing that the reader saw is left there. When it ends
     * near the start of the text, the distance ends with it, so that an app that scrolls to the
     * start gets there. Farther down it stays, because a fast fling with a slow frame jumps too.
     *
     * The distance also never leaves empty room above the text. The start of the text stays at the
     * top of the screen until the scrolling view has moved past the room.
     *
     * @param top The height from the start of the view's content down to its [readerTop].
     */
    fun follow(top: Int) {
        val place = top()
        val moved = abs(place - (shownPlace ?: place))
        shownPlace = place
        val screen = scrollingParent()?.height ?: Int.MAX_VALUE
        shift = if (moved >= screen && top < abs(shift)) 0 else max(shift, -max(top, 0))
    }

    /**
     * Notes that the text got another width in this layout.
     *
     * The layout does not know yet how far that moves the text of the reader. When the text got
     * shorter, the scrolling view can therefore move up to its new end too early.
     */
    fun onNewWidth() {
        hasNewWidth = true
    }

    /**
     * Ends the distance without a move of the scrolling view, when the view lies below the screen.
     *
     * Nothing that the reader sees depends on it then.
     */
    fun dropShift() {
        shift = 0
    }

    /** Returns how much shorter than its text the view is in the layout that measures it now. */
    fun onMeasure(): Int {
        if (!getsHeight) return shift
        topBefore = topBefore ?: top()
        return 0
    }

    /**
     * Moves the scrolling view when the view got its whole height in the layout of this frame.
     *
     * If the scrolling view moved during that layout, the app moved it and knows the new height, so
     * its place counts. The exception is a scrolling view that came to its end because the text
     * became shorter.
     *
     * A move alone asks for a drawing only in the next frame, so the scrolling view is also told to
     * draw in this one.
     */
    fun onPreDraw() {
        if (hasNewWidth) followNewEnd()
        val before = topBefore ?: return
        val movedDown = top() - before
        val distance = shift + movedDown
        shift = 0
        getsHeight = false
        topBefore = null
        val parent = scrollingParent() ?: return
        val isAtEnd = movedDown > 0 && distance < 0 && !canScroll(parent, 1)
        if (movedDown != 0 && !isAtEnd) return
        if (parent is AbsListView) scroll(parent, distance) else parent.scrollBy(0, distance)
        parent.invalidate()
    }

    /** Keeps the text in its place when the scrolling view moved to its end at a new width. */
    private fun followNewEnd() {
        hasNewWidth = false
        val place = top()
        val movedDown = place - (shownPlace ?: return)
        val parent = scrollingParent() ?: return
        if (movedDown <= 0 || canScroll(parent, 1)) return
        shownPlace = place
        add(movedDown)
    }

    /** Moves a list by a distance, of which it takes less than its height at once. */
    private fun scroll(list: AbsListView, distance: Int) {
        val most = max(list.height - list.paddingTop - list.paddingBottom - 1, 1)
        var rest = distance
        while (rest != 0) {
            val step = rest.coerceIn(-most, most)
            list.scrollListBy(step)
            rest -= step
        }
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
            for (call in 1..MOST_SCROLL_CALLS) {
                val before = parent.scrollY
                parent.computeScroll()
                if (parent.scrollY == before) break
            }
        }
    }

    /**
     * Returns the view around the text that scrolls up or down with a single child, as a
     * [ScrollView] does, or `null` without any.
     *
     * A list does not count, because it brings its rows back itself in the next window.
     */
    fun scrollView(): FrameLayout? = scrollingParent() as? FrameLayout

    /**
     * Returns how far the view starts below the top of its [scrollView], or `null` when the reader
     * does not need it to find the same line in the next window.
     *
     * That is so for a text that does not show or shows only under a bar. It is also so at the very
     * top, where the reader stays anyway. The window of a replaced activity is hidden already, so
     * only the views in it count.
     */
    fun startInScrollView(): Int? {
        val parent = scrollView() ?: return null
        val isHidden =
            generateSequence(view) { it.parent as? View }
                .takeWhile { it !== parent }
                .any { it.visibility != View.VISIBLE }
        if (isHidden || !canScroll(parent, -1) || !view.getLocalVisibleRect(visible)) return null
        val visibleBottom = visible.bottom
        val start = contentTop() - topOfContent(parent)
        return start.takeIf { it + visibleBottom > 0 }
    }

    /**
     * Scrolls until a height of the view is at the top of its [scrollView].
     *
     * A move alone asks for a drawing only in the next frame, so the scrolling view is also told to
     * draw in this one.
     *
     * @return Whether it got there, which a scrolling view with too little content below does not.
     */
    fun scrollTo(height: Int): Boolean {
        val parent = scrollView() ?: return false
        parent.scrollBy(0, contentTop() + height - topOfContent(parent))
        parent.invalidate()
        return contentTop() + height == topOfContent(parent)
    }

    /** Forgets the distance, when the view shows another text or leaves its window. */
    fun reset() {
        view.removeCallbacks(nextFrame)
        isWaiting = false
        getsHeight = false
        topBefore = null
        shownPlace = null
        hasNewWidth = false
        shift = 0
    }

    /** Returns whether a view that is not on the screen lies above what the reader sees. */
    fun isAboveScreen(): Boolean {
        val parent = scrollingParent() ?: return false
        val top = top()
        parent.getLocationInWindow(place)
        return top < place[1]
    }

    /**
     * Looks whether the text rests, once in each frame.
     *
     * Only a distance keeps this going, and it draws nothing. The layout at the end asks for the
     * frame that it needs. When the reader comes to the start of the view and text above the screen
     * is missing there, the wait is over at once. The reader can then scroll on to the missing
     * text. A jump from rest to the very start comes from the app, because a finger needs several
     * frames, so the start of the text shows there instead.
     *
     * The wait is also over at once without a scrolling view, where the text can only move. A list
     * does not know whether it can scroll while it lays out its rows, so this is the place to look.
     *
     * The app can have scrolled since the last frame, so that comes first.
     */
    private fun onFrame() {
        isWaiting = false
        val readerTop = if (view.getLocalVisibleRect(visible)) readerTop(visible.top) else null
        if (readerTop != null) follow(readerTop - view.paddingTop)
        if (shift == 0) return
        val top = top()
        val wasResting = restingFrames > 1
        restingFrames = if (top == latestTop) restingFrames + 1 else 0
        latestTop = top
        val lacksText = shift > 0 && readerTop == 0
        if (lacksText && wasResting && restingFrames == 0) {
            shift = 0
            view.invalidate()
            return
        }
        val isOver = restingFrames >= RESTING_FRAMES || lacksText || scrollingParent() == null
        if (isOver && isFirstInFrame()) {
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
        val parent = scrollingParent() ?: return visibleTop
        return max(visibleTop, topOfContent(parent) - contentTop())
    }

    /**
     * Returns where a scrolling view shows its content below its padding, in its window.
     *
     * A view around the scrolling view can hide its top, and even more than the padding.
     */
    private fun topOfContent(parent: ViewGroup): Int {
        val isVisible = parent.getLocalVisibleRect(visible)
        val hiddenHeight = if (isVisible) visible.top - parent.scrollY else 0
        parent.getLocationInWindow(place)
        return place[1] + max(parent.paddingTop, hiddenHeight)
    }

    /** Returns the top of what the view shows in its window, which an app can scroll itself. */
    private fun contentTop(): Int = top() - view.scrollY

    /** Returns the top of the view in its window. */
    private fun top(): Int {
        view.getLocationInWindow(place)
        return place[1]
    }

    /**
     * Returns the nearest view around the text that scrolls up or down, or `null` without any.
     *
     * The view that Compose draws in also says that it can scroll, but it cannot move its content.
     * It differs from the others in that it does not delay the pressed state of its children.
     */
    private fun scrollingParent(): ViewGroup? =
        parents().firstOrNull {
            it.shouldDelayChildPressedState() &&
                (canScroll(it, 1) || canScroll(it, -1))
        }

    /**
     * Returns whether a view can scroll down or up, for a positive or a negative direction.
     *
     * When the scroll bar of a list counts whole rows only, so does its `canScrollVertically`.
     */
    private fun canScroll(parent: ViewGroup, direction: Int): Boolean =
        if (parent is AbsListView) {
            parent.canScrollList(direction)
        } else {
            parent.canScrollVertically(direction)
        }

    private fun parents(): Sequence<ViewGroup> =
        generateSequence(view.parent as? ViewGroup) { it.parent as? ViewGroup }

    private companion object {
        /**
         * The frames without a move after which the text rests.
         *
         * The last pixels of a fling can take a few frames each, and the scrolling view must not
         * move before they are over.
         */
        const val RESTING_FRAMES = 10

        /** The most times that a view around the text is asked to scroll on in one frame. */
        const val MOST_SCROLL_CALLS = 4

        private var latestFrame = -1L

        /**
         * Returns whether no other view gets its whole height in this frame.
         *
         * Two of them in one scrolling view would each see the move of the other one as that of the
         * app.
         */
        fun isFirstInFrame(): Boolean {
            val frame = AnimationUtils.currentAnimationTimeMillis()
            return (frame != latestFrame).also { latestFrame = frame }
        }
    }
}
