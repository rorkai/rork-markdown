package com.rork.markdown.frames

import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import com.rork.markdown.InternalMarkdownApi
import com.rork.markdown.MarkdownDocument
import com.rork.markdown.MarkdownView
import java.lang.ref.WeakReference
import kotlin.math.max

/** A text as a frame showed it, with its top in the scrolling view and its height. */
internal class ShownText(
    val reference: WeakReference<MarkdownDocument>,
    var top: Int,
    var height: Int,
) {
    /** The view that shows the text now, or `null` without any. */
    val view: MarkdownView?
        get() = reference.get()?.shownBy
}

/** The room that a scrolling view has for its content, whose height does not count the padding. */
internal data class ContentSize(val width: Int, val height: Int, val top: Int, val bottom: Int) {
    /** Returns whether the view got higher, and is otherwise the same as with an [earlier] size. */
    fun isOnlyHigherThan(earlier: ContentSize): Boolean =
        height > earlier.height && copy(height = earlier.height) == earlier
}

/**
 * The content that an [EndScroller] takes to its end.
 *
 * It says where the content is and how far the end is below what the reader sees. All heights and
 * distances are in pixels.
 */
internal abstract class ScrolledContent {
    /** The view that shows the content, or `null` without any. */
    abstract val view: View?

    abstract val size: ContentSize

    /** How far the end is below what the reader sees, as [findEnd] found it. */
    abstract val distance: Int

    /** Whether nothing is below the [distance]. */
    abstract val isExact: Boolean

    /**
     * Whether the content is a list, which lays out only its rows on the screen.
     *
     * It does not tell its end after frames in which no text showed.
     */
    abstract val isList: Boolean

    /** The number of rows in a list, or `null` for other content and for a list that does not tell. */
    abstract val rowCount: Int?

    /** Whether all of the content fits on the screen. */
    abstract val fits: Boolean

    /** Whether the content keeps its place when it gets another [size]. */
    abstract val keepsPlace: Boolean

    /** Whether the content can scroll farther down. */
    abstract val canScrollDown: Boolean

    /**
     * Whether a finger scrolls the content or rests after it did.
     *
     * A view does not tell that.
     */
    open val isDragged: Boolean
        get() = false

    /**
     * Whether the content can get its new heights while the window draws.
     *
     * Nothing before the drawing can see them then.
     */
    open val changesInDrawing: Boolean
        get() = false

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
    open fun noteMove(distance: Int) {}

    /**
     * Returns how far the reader or the app scrolled down since the latest [notePlace], or `null` if
     * nothing is left of what the reader saw.
     *
     * @param texts The texts that the content shows now, with their places at that time.
     */
    abstract fun move(texts: List<ShownText>): Int?

    /**
     * Returns whether a move belongs to a fling, or to a scroll that the app animates.
     *
     * @param isTouched Whether a finger is on a text or scrolls the content.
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

    final override val size: ContentSize
        get() {
            val height = max(view.height - view.paddingTop - view.paddingBottom, 0)
            return ContentSize(view.width, height, view.paddingTop, view.paddingBottom)
        }

    final override val distance: Int
        get() = end.distance

    final override val isExact: Boolean
        get() = end.isExact

    final override val rowCount: Int?
        get() = end.rowCount

    final override val canScrollDown: Boolean
        get() = ScrollAnchor.canScroll(view, 1)

    final override val fits: Boolean
        get() = !canScrollDown && !ScrollAnchor.canScroll(view, -1)

    final override fun findEnd() = end.update()

    final override fun scrollBy(distance: Int) = ScrollAnchor.scroll(view, distance)

    final override fun holds(text: MarkdownView): Boolean =
        generateSequence<Any>(text.parent) { (it as? View)?.parent }.any { it === view }

    final override fun topOf(text: MarkdownView): Int = text.topIn(view) - view.paddingTop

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

    override val isList: Boolean
        get() = false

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

    /**
     * The room above the rows at that time, if all of them fit.
     *
     * A list from its end moves its rows up into that room as they grow, which is no scroll.
     */
    private var room = 0

    override val isList: Boolean
        get() = true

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
        room = if (fits) max(rowTop - view.paddingTop, 0) else 0
    }

    override fun noteMove(distance: Int) {
        rowTop -= distance
    }

    override fun move(texts: List<ShownText>): Int? {
        val row = row.get()
        if (row?.parent === view && row.top == rowTop) return 0
        val text = texts.filter { viewOf(it) != null }.minByOrNull { it.top } ?: return null
        val distance = text.top - topOf(viewOf(text)!!)
        return distance - distance.coerceIn(0, room)
    }

    /**
     * A list does not tell why it moves, so all that it does without a finger on a text counts.
     *
     * A scroll up ends the following in any case.
     */
    override fun isFling(distance: Int, time: Long, isTouched: Boolean): Boolean =
        distance > 0 && !isTouched
}

/**
 * The content of a layout of Compose, which has its own place for each text.
 *
 * Such a layout gives its content new heights while the window draws, and what it scrolls before
 * shows in the same drawing.
 */
@OptIn(InternalMarkdownApi::class)
internal class LayoutContent(private val layout: ScrolledLayout) : ScrolledContent() {
    override val view: View?
        get() = layout.view

    override val size: ContentSize
        get() =
            ContentSize(layout.width, layout.height, layout.topPadding, layout.bottomPadding)

    override var distance = 0
        private set

    override var isExact = true
        private set

    override val isList: Boolean
        get() = !layout.isWhole

    override val rowCount: Int?
        get() = layout.itemCount

    override val fits: Boolean
        get() = layout.fits

    override val keepsPlace: Boolean
        get() = true

    override val canScrollDown: Boolean
        get() = layout.distanceToEnd > 0 || !layout.isDistanceExact

    override val isDragged: Boolean
        get() = layout.isDragged

    override val changesInDrawing: Boolean
        get() = true

    override fun findEnd() {
        distance = layout.distanceToEnd
        isExact = layout.isDistanceExact
    }

    override fun scrollBy(distance: Int) = layout.scrollBy(distance)

    override fun holds(text: MarkdownView): Boolean {
        val place = text.scrollingLayout?.takeIf { text.isAttachedToWindow } ?: return false
        return place.content === layout && place.isShown
    }

    override fun topOf(text: MarkdownView): Int = text.topInLayout()

    override fun notePlace() = layout.notePlace()

    override fun move(texts: List<ShownText>): Int = layout.scrolledDistance()

    /** The app and a fling scroll in the same way, so all that no finger does counts. */
    override fun isFling(distance: Int, time: Long, isTouched: Boolean): Boolean =
        distance > 0 && !isTouched
}
