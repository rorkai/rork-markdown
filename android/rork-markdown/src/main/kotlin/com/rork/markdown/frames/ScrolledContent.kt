package com.rork.markdown.frames

import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import com.rork.markdown.MarkdownDocument
import com.rork.markdown.MarkdownView
import java.lang.ref.WeakReference
import kotlin.math.max

/** A text as a frame showed it, with its top in the scrolling view. */
internal class ShownText(val reference: WeakReference<MarkdownDocument>, var top: Int) {
    /** The view that shows the text now, or `null` without any. */
    val view: MarkdownView?
        get() = reference.get()?.shownBy
}

/**
 * The content that an [EndScroller] takes to its end.
 *
 * It says where the content is and how far the end is below what the reader sees. All heights and
 * distances are in pixels.
 */
internal abstract class ScrolledContent {
    /** The view that shows the content. */
    abstract val view: View

    /** The height of what the reader sees, without the padding. */
    abstract val height: Int

    /** What the content has room for. It equals an earlier one while the size stays. */
    abstract val size: Any

    /** How far the end is below what the reader sees, as [findEnd] found it. */
    abstract val distance: Int

    /** Whether nothing is below the [distance]. */
    abstract val isExact: Boolean

    /** Whether the content tells its end also after frames in which no text showed. */
    abstract val knowsEnd: Boolean

    /** Whether the content keeps its place when it gets another [size]. */
    abstract val keepsPlace: Boolean

    /** Whether the content can scroll farther down. */
    abstract val canScrollDown: Boolean

    /** Finds the end in the latest layout. */
    abstract fun findEnd()

    abstract fun scrollBy(distance: Int)

    /** Returns whether a view shows its text in the content. */
    abstract fun holds(text: MarkdownView): Boolean

    /** Returns how far below the edge where the reader starts to read a text starts. */
    abstract fun topOf(text: MarkdownView): Int

    /** Notes where the content is, for the next [move]. */
    abstract fun notePlace()

    /** Notes that a layout moved the content up by a distance. */
    abstract fun noteMove(distance: Int)

    /**
     * Returns how far the content moved up since the latest [notePlace], or `null` if nothing is left
     * of what the reader saw.
     *
     * @param texts The texts that the content shows now, with their places at that time.
     */
    abstract fun move(texts: List<ShownText>): Int?

    /**
     * Returns whether a move belongs to a fling, or to a scroll that the app animates.
     *
     * @param isTouched Whether a finger is on a text.
     */
    abstract fun isFling(distance: Int, time: Long, isTouched: Boolean): Boolean

    /** Notes that a fling moved the content up by a distance. */
    open fun noteFling(distance: Int, time: Long) = noteMove(distance)

    /** Lets content in a fling move before it glides. */
    open fun letFling(time: Long) {}

    /**
     * Lets content in a fling take back the step of the glide in this frame.
     *
     * @return How far the fling moved the content instead, or 0 if the step stays.
     */
    open fun takeBack(time: Long): Int = 0

    /** Returns the view in the content that shows a text now, or `null` without any. */
    fun viewOf(text: ShownText): MarkdownView? = text.view?.takeIf(::holds)
}

/** The content of a view that scrolls. */
internal abstract class ViewContent(final override val view: ViewGroup) : ScrolledContent() {
    private val end = ContentEnd(view)

    final override val height: Int
        get() = max(view.height - view.paddingTop - view.paddingBottom, 0)

    final override val size: Any
        get() = Size(view.width, view.height, view.paddingTop, view.paddingBottom)

    final override val distance: Int
        get() = end.distance

    final override val isExact: Boolean
        get() = end.isExact

    final override val canScrollDown: Boolean
        get() = ScrollAnchor.canScroll(view, 1)

    final override fun findEnd() = end.update()

    final override fun scrollBy(distance: Int) = ScrollAnchor.scroll(view, distance)

    final override fun holds(text: MarkdownView): Boolean =
        generateSequence<Any>(text.parent) { (it as? View)?.parent }.any { it === view }

    final override fun topOf(text: MarkdownView): Int = text.topIn(view) - view.paddingTop

    private data class Size(val width: Int, val height: Int, val top: Int, val bottom: Int)

    companion object {
        fun of(view: ViewGroup): ViewContent =
            if (view is FrameLayout) ScrollViewContent(view) else ListContent(view)
    }
}

/**
 * The single child of a view that scrolls it, such as a `ScrollView`.
 *
 * Such a view moves in a fling also while the window draws.
 */
private class ScrollViewContent(view: ViewGroup) : ViewContent(view) {
    private var offset = 0

    /** The time at which a fling moved the content last, in milliseconds. */
    private var flingTime = 0L

    override val knowsEnd: Boolean
        get() = true

    override val keepsPlace: Boolean
        get() = true

    override fun notePlace() {
        offset = view.scrollY
    }

    override fun noteMove(distance: Int) {
        offset += distance
    }

    override fun noteFling(distance: Int, time: Long) {
        super.noteFling(distance, time)
        flingTime = time
    }

    override fun move(texts: List<ShownText>): Int = view.scrollY - offset

    override fun isFling(distance: Int, time: Long, isTouched: Boolean): Boolean =
        time - flingTime <= LONGEST_PAUSE

    override fun letFling(time: Long) {
        takeBack(time)
    }

    /**
     * Lets the view go on from where its fling was, and notes that it moved.
     *
     * A fling can also stand still for a while before it ends. Only a step tells whether it still
     * moves, and this way no frame shows that step.
     */
    override fun takeBack(time: Long): Int {
        val earlier = view.scrollY
        ScrollAnchor.letMove(view)
        val distance = view.scrollY - earlier
        if (distance != 0) flingTime = time
        return distance
    }

    private companion object {
        /** The longest time in milliseconds for which a fling can stand still at its turning point. */
        const val LONGEST_PAUSE = 200L
    }
}

/**
 * The rows of a list.
 *
 * A list has no offset. It keeps the top of its topmost row while others change their heights, so
 * that row tells whether it moved. A list also uses the view of a row again for another one, so the
 * topmost text that it still shows tells how far.
 */
private class ListContent(view: ViewGroup) : ViewContent(view) {
    /** The topmost row at the latest [notePlace], and its top. */
    private var row = WeakReference<View>(null)
    private var rowTop = 0

    override val knowsEnd: Boolean
        get() = false

    /** A list with another size can lay out its rows from another one. */
    override val keepsPlace: Boolean
        get() = false

    override fun notePlace() {
        val topmost =
            (0 until view.childCount)
                .map(view::getChildAt)
                .filter { it.bottom > view.paddingTop }
                .minByOrNull { it.top }
        if (row.get() !== topmost) row = WeakReference(topmost)
        rowTop = topmost?.top ?: 0
    }

    override fun noteMove(distance: Int) {
        rowTop -= distance
    }

    override fun move(texts: List<ShownText>): Int? {
        val row = row.get()
        if (row?.parent === view && row.top == rowTop) return 0
        val text = texts.filter { viewOf(it) != null }.minByOrNull { it.top } ?: return null
        return text.top - topOf(viewOf(text)!!)
    }

    /**
     * A list does not tell why it moves, so all that it does without a finger on a text counts.
     *
     * A scroll up ends the following in any case.
     */
    override fun isFling(distance: Int, time: Long, isTouched: Boolean): Boolean =
        distance > 0 && !isTouched
}
