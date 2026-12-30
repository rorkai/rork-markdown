package com.rork.markdown.compose

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.gestures.ScrollableState
import androidx.compose.foundation.lazy.LazyListItemInfo
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.layout.LayoutCoordinates
import androidx.compose.ui.layout.positionInWindow
import com.rork.markdown.InternalMarkdownApi
import com.rork.markdown.frames.ScrollingLayout
import java.util.WeakHashMap
import kotlin.math.roundToInt
import kotlinx.coroutines.flow.filterNot

/**
 * A text in a scrolling layout of Compose, which finds that layout around itself.
 *
 * The state of the layout tells neither where it is in the window nor which of its items holds the
 * text. The places of the layouts around the text do.
 */
@OptIn(InternalMarkdownApi::class)
internal abstract class TextInLayout(final override val id: ScrollableState) : ScrollingLayout {
    /** Where the text is, or `null` before its first layout. */
    protected var coordinates: LayoutCoordinates? = null
        private set

    /** The layout that shows a part of its content, or `null` while the text is in none. */
    private var viewport: LayoutCoordinates? = null
        get() = field?.takeIf { it.isAttached }

    /** What this text and the others asked the layout to scroll. */
    protected val moves: OwnMoves = OwnMoves.of(id)

    override val isPlaced: Boolean
        get() = coordinates?.isAttached == true

    override val canScrollUp: Boolean
        get() = id.canScrollBackward

    override val isAtExactPlace: Boolean
        get() = !id.isScrollInProgress && !id.canScrollBackward

    override fun isMovedFrom(earlier: Any): Boolean {
        val isCutOff = !id.canScrollForward && isBefore(earlier)
        return position != earlier && !isCutOff
    }

    /** Returns whether the layout is farther up than at an earlier [position]. */
    protected abstract fun isBefore(earlier: Any): Boolean

    /**
     * Notes where Compose places the text, and finds the scrolling layout around it.
     *
     * This is the time to look for it. Later the state can already have another offset, while the
     * content moves only in the next pass, and the two do not fit together. The offset is read
     * without telling Compose, which would otherwise place the text again for every new one.
     */
    fun onPlaced(coordinates: LayoutCoordinates) {
        this.coordinates = coordinates
        viewport = Snapshot.withoutReadObservation {
            if (isReversed()) null else parents().find(::shows)?.outer ?: viewport
        }
    }

    /** Returns whether the layout counts its offset from its end, which the view cannot follow. */
    protected abstract fun isReversed(): Boolean

    override fun readerTop(): Int? = viewport?.let { it.topInWindow() + padding }

    /** Follows the scrolls of the layout until the text leaves the composition. */
    open suspend fun followScrolls() {}

    /** The height at the start of the layout that the app keeps free, which its content can cover. */
    protected abstract val padding: Int

    /** Returns whether the outer layout of a pair is the scrolling one. */
    protected abstract fun shows(pair: LayoutPair): Boolean

    /** Returns the layouts around the text from the inside out, each with the one inside it. */
    protected fun parents(): Sequence<LayoutPair> =
        generateSequence(coordinates?.takeIf { it.isAttached }) { it.parentCoordinates }
            .zipWithNext(::LayoutPair)

    /** A layout around the text, and the next one inside it that holds the text. */
    protected class LayoutPair(val inner: LayoutCoordinates, val outer: LayoutCoordinates) {
        /** How far below the top of the outer layout the inner one starts. */
        val top: Int
            get() = outer.localPositionOf(inner, Offset.Zero).y.roundToInt()

        val bottom: Int
            get() = top + inner.size.height
    }

    /**
     * Gives the state another offset, and tells Compose of it at once.
     *
     * Compose hears of a new state only after the frame otherwise. The view already gives its text
     * another place in this frame, and the two have to move together.
     */
    protected fun moveNow(change: () -> Unit) {
        change()
        Snapshot.sendApplyNotifications()
    }

    protected fun LayoutCoordinates.topInWindow(): Int = positionInWindow().y.roundToInt()

    internal companion object {
        /** Returns the text in the layout of a state, or `null` for a state of another kind. */
        fun of(state: ScrollableState?): TextInLayout? =
            when (state) {
                is LazyListState -> TextInList(state)
                is ScrollState -> TextInColumn(state)
                else -> null
            }
    }
}

/** The distances that the texts in one layout asked it to scroll. */
internal class OwnMoves private constructor() {
    /** The sum of all of them. */
    var total = 0
        private set

    /** The sum since the start of a scroll that still goes on. */
    var duringScroll = 0
        private set

    fun add(distance: Int, isDuringScroll: Boolean) {
        total += distance
        if (isDuringScroll) duringScroll += distance
    }

    fun endScroll() {
        duringScroll = 0
    }

    companion object {
        private val all = WeakHashMap<ScrollableState, OwnMoves>()

        fun of(state: ScrollableState): OwnMoves = all.getOrPut(state, ::OwnMoves)
    }
}

/** An offset in an item of a list. */
private data class ItemPlace(val index: Int, val offset: Int)

/** A text in an item of a `LazyColumn`, which starts at its top. */
@OptIn(InternalMarkdownApi::class)
private class TextInList(private val state: LazyListState) : TextInLayout(state) {
    override val hasContent: Boolean
        get() = state.layoutInfo.visibleItemsInfo.isNotEmpty()

    override val height: Int
        get() = state.layoutInfo.viewportSize.height

    override val padding: Int
        get() = state.layoutInfo.beforeContentPadding

    override fun isReversed(): Boolean = state.layoutInfo.reverseLayout

    /**
     * Returns whether a layout is as large as the list and shows one of its items.
     *
     * The layouts around the list and the content of an item can be as large as the list, and then
     * they match only when they are at its place as well.
     */
    override fun shows(pair: LayoutPair): Boolean =
        pair.outer.size == state.layoutInfo.viewportSize && itemOf(pair) != null

    /** Returns the item that the inner layout belongs to, which can hold several layouts. */
    private fun itemOf(pair: LayoutPair): LazyListItemInfo? =
        state.layoutInfo.visibleItemsInfo.find {
            val top = it.offset + padding
            pair.top >= top && pair.bottom <= top + it.size
        }

    override val position: ItemPlace
        get() =
            ItemPlace(
                index = state.firstVisibleItemIndex,
                offset = state.firstVisibleItemScrollOffset - moves.total,
            )

    override val isAtExactPlace: Boolean
        get() {
            if (state.isScrollInProgress) return false
            val isInItem = findItem()?.index == state.firstVisibleItemIndex
            return !isInItem || state.firstVisibleItemScrollOffset == 0
        }

    override fun isBefore(earlier: Any): Boolean =
        earlier is ItemPlace &&
            compareValuesBy(position, earlier, ItemPlace::index, ItemPlace::offset) < 0

    /** A list that moves already takes no distance beyond its end. Any other can still get longer. */
    override fun roomFor(distance: Int): Int {
        val canMove = if (distance > 0) state.canScrollForward else state.canScrollBackward
        return if (canMove || !state.isScrollInProgress) distance else 0
    }

    /**
     * Scrolls by the growth of this text, unless the list keeps its place by itself.
     *
     * It does that for an item above its first visible one, which can still show under a bar. A
     * request for a place would stop a fling, so a list that moves already moves by the distance.
     */
    override fun scrollBy(distance: Int) {
        val index = findItem()?.index ?: state.firstVisibleItemIndex
        if (index < state.firstVisibleItemIndex) return
        if (state.isScrollInProgress) {
            moves.add(distance, isDuringScroll = true)
            state.dispatchRawDelta(distance.toFloat())
        } else {
            request(state.firstVisibleItemIndex, state.firstVisibleItemScrollOffset + distance)
        }
    }

    override fun scrollTo(height: Int) {
        val item = findItem() ?: return
        val top = coordinates?.topInWindow() ?: return
        val itemTop = (readerTop() ?: return) + item.offset
        request(item.index, top - itemTop + height)
    }

    private fun request(index: Int, offset: Int) = moveNow {
        moves.add(offset - state.firstVisibleItemScrollOffset, isDuringScroll = false)
        state.requestScrollToItem(index, offset)
    }

    private fun findItem(): LazyListItemInfo? = parents().find(::shows)?.let(::itemOf)
}

/** A text in a layout with the modifier `verticalScroll`. */
@OptIn(InternalMarkdownApi::class)
private class TextInColumn(private val state: ScrollState) : TextInLayout(state) {
    override val hasContent: Boolean
        get() = state.viewportSize > 0

    override val height: Int
        get() = state.viewportSize

    override val padding: Int
        get() = 0

    override fun shows(pair: LayoutPair): Boolean = pair.isScrolled && pair.top == -state.value

    /** Whether the outer layout shows a part of the inner one, going by their heights. */
    private val LayoutPair.isScrolled: Boolean
        get() =
            outer.size.height == state.viewportSize &&
                inner.size.height == state.viewportSize + state.maxValue

    private var countsFromEnd = false

    /**
     * Returns whether the content is as far up as its end is below, which the state does not tell.
     *
     * In the middle of the content, both ways of counting give the same place, so the earlier answer
     * stays there.
     */
    override fun isReversed(): Boolean {
        val top = state.value - state.maxValue
        if (top != -state.value) {
            countsFromEnd = parents().any { it.isScrolled && it.top == top }
        }
        return countsFromEnd
    }

    override val position: Int
        get() = state.value - moves.total

    override fun isBefore(earlier: Any): Boolean = earlier is Int && position < earlier

    /** The state goes no farther than the end that the content had in the latest pass. */
    override fun roomFor(distance: Int): Int =
        (state.value + distance).coerceIn(0, state.maxValue) - state.value

    override fun scrollBy(distance: Int) {
        moves.add(distance, state.isScrollInProgress)
        moveNow { state.dispatchRawDelta(distance.toFloat()) }
    }

    /**
     * Brings a scroll to the start of the content if it would have ended there without the texts.
     *
     * An app that scrolls to the start with an animation gives a distance, and the content above the
     * reader can grow meanwhile.
     */
    override suspend fun followScrolls() =
        snapshotFlow { state.isScrollInProgress }.filterNot { it }.collect {
            val distance = moves.duringScroll
            moves.endScroll()
            if (distance > 0 && state.value == distance) {
                state.dispatchRawDelta(-distance.toFloat())
            }
        }

    override fun scrollTo(height: Int) {
        val top = coordinates?.topInWindow() ?: return
        val readerTop = readerTop() ?: return
        scrollBy(top + height - readerTop)
    }
}
