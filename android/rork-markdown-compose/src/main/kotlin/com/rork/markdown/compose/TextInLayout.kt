package com.rork.markdown.compose

import android.view.View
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
import com.rork.markdown.frames.ScrolledLayout
import com.rork.markdown.frames.ScrollingLayout
import kotlin.math.max
import kotlin.math.roundToInt
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.filterNot
import kotlinx.coroutines.launch

/**
 * A text in a scrolling layout of Compose, which finds that layout around itself.
 *
 * The state of the layout tells neither where it is in the window nor which of its items holds the
 * text. The places of the layouts around the text do.
 */
@OptIn(InternalMarkdownApi::class)
internal abstract class TextInLayout(
    final override val id: ScrollableState,
    private val view: View,
) : ScrollingLayout {
    /** Where the text is, or `null` before its first layout. */
    protected var coordinates: LayoutCoordinates? = null
        private set

    /** The layout that shows a part of its content, or `null` while the text is in none. */
    protected var viewport: LayoutCoordinates? = null
        private set
        get() = field?.takeIf { it.isAttached }

    /** What this text and the others in the layout share. */
    protected abstract val shared: SharedContent<*>

    /** What this text and the others asked the layout to scroll. */
    protected val moves: OwnMoves
        get() = shared.moves

    /** Whether the layout has shown the text. */
    private var isInContent = false

    /**
     * The view asks for this once more when it leaves the window, and Compose has already let go of
     * the layouts then. So this does not look at them.
     */
    override val content: ScrolledLayout?
        get() = shared.takeIf { isInContent && !it.startsAtEnd }

    override val isPlaced: Boolean
        get() = coordinates?.isAttached == true

    override val isAtStart: Boolean
        get() = !id.canScrollBackward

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
        shared.view = view
        moves.endPass()
        Snapshot.withoutReadObservation {
            val isReversed = isReversed()
            shared.startsAtEnd = isReversed || keepsLowerEdge
            if (isReversed) viewport = null else parents().find(::shows)?.let(::notePlace)
            isInContent = viewport != null
        }
    }

    /** Notes the scrolling layout with the part of its content that holds the text. */
    protected open fun notePlace(content: LayoutPair) {
        viewport = content.outer
    }

    /** Returns whether the layout counts its offset from its end, which the view cannot follow. */
    protected abstract fun isReversed(): Boolean

    override fun readerTop(): Int? = viewport?.let { it.topInWindow() + padding }

    /** Follows the scrolls of the layout until the text leaves the composition. */
    open suspend fun followScrolls(): Unit = shared.followDrags()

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

    protected fun LayoutCoordinates.topInWindow(): Int = positionInWindow().y.roundToInt()

    internal companion object {
        /**
         * Returns the text in the layout of a state, or `null` for a state of another kind.
         *
         * @param view The view that draws the layout.
         */
        fun of(state: ScrollableState?, view: View): TextInLayout? =
            when (state) {
                is LazyListState -> TextInList(state, view)
                is ScrollState -> TextInColumn(state, view)
                else -> null
            }
    }
}

/** The distances that the texts in one layout asked it to scroll. */
internal class OwnMoves {
    /** The sum of all of them. */
    var total = 0
        private set

    /** The sum since the start of a scroll that still goes on. */
    var duringScroll = 0
        private set

    /** The part that the layout has not moved its content by yet, and the place that it still has. */
    private var unplaced = 0
    private var place: Int? = null

    fun add(distance: Int, isDuringScroll: Boolean) {
        total += distance
        if (isDuringScroll) duringScroll += distance
    }

    /** Notes a distance that the layout has not moved its content by yet. */
    fun addUnplaced(distance: Int, place: Int) {
        unplaced = distance + unplacedAt(place)
        this.place = place
    }

    /** Returns the distances that the layout has not moved its content by, which is at a place. */
    fun unplacedAt(place: Int): Int {
        if (place != this.place) endPass()
        return unplaced
    }

    /** Forgets those distances once the layout has placed its content with them. */
    fun endPass() {
        unplaced = 0
        place = null
    }

    fun endScroll() {
        duringScroll = 0
    }
}

/** An offset in an item of a list. */
private data class ItemPlace(val index: Int, val offset: Int)

/** A text in an item of a `LazyColumn`. */
@OptIn(InternalMarkdownApi::class)
private class TextInList(private val state: LazyListState, view: View) : TextInLayout(state, view) {
    override val shared = SharedContent.of(state)

    override val hasContent: Boolean
        get() = state.layoutInfo.visibleItemsInfo.isNotEmpty()

    override val isShown: Boolean
        get() = findItem() != null

    override val height: Int
        get() = state.layoutInfo.viewportSize.height

    override val keepsLowerEdge: Boolean
        get() = state.layoutInfo.reverseLayout

    override val padding: Int
        get() = state.layoutInfo.run {
            if (reverseLayout) afterContentPadding else beforeContentPadding
        }

    /** The items tell where the list goes, and those above the reader do not move it. */
    override val pendingScroll: Int
        get() = 0

    /** The places of the items show the direction, and [itemOf] follows it. */
    override fun isReversed(): Boolean = false

    /**
     * Returns whether a layout is as large as the list and shows one of its items.
     *
     * The layouts around the list and the content of an item can be as large as the list, and then
     * they match only when they are at its place as well.
     */
    override fun shows(pair: LayoutPair): Boolean =
        pair.outer.size == state.layoutInfo.viewportSize && itemOf(pair) != null

    /** Returns the item that the inner layout belongs to, which can hold several layouts. */
    private fun itemOf(pair: LayoutPair): LazyListItemInfo? {
        val offset = pair.offset
        return state.layoutInfo.visibleItemsInfo.find {
            offset >= it.offset && offset + pair.inner.size.height <= it.offset + it.size
        }
    }

    /** How far the inner layout is from the edge where the list starts, as items count it. */
    private val LayoutPair.offset: Int
        get() {
            val distance = if (keepsLowerEdge) outer.size.height - bottom else top
            return distance - state.layoutInfo.beforeContentPadding
        }

    override val position: ItemPlace
        get() =
            ItemPlace(
                index = state.firstVisibleItemIndex,
                offset = state.firstVisibleItemScrollOffset - moves.total,
            )

    /**
     * The first item of a list that starts at its lower edge is the lowest one. The reader's line is
     * often in another item there, also under a finger, so only a list at rest shows what the app
     * chose.
     */
    override val isAtExactPlace: Boolean
        get() {
            if (state.firstVisibleItemScrollOffset == 0) return true
            if (keepsLowerEdge && state.isScrollInProgress) return false
            return findItem()?.index != state.firstVisibleItemIndex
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

    override fun scrollTo(height: Int, viewHeight: Int) {
        val item = findItem() ?: return
        val text = coordinates ?: return
        val distance = text.topInWindow() + height - (readerTop() ?: return)
        val growth = viewHeight - text.size.height
        val offset = if (keepsLowerEdge) growth - distance else distance
        request(item.index, offset - item.offset)
    }

    /** The offset of a list counts in the item at the edge where the list starts. */
    override fun heightToKeep(start: Int, viewHeight: Int): Int {
        if (!keepsLowerEdge) return max(1 - start, 0)
        val lowerEdge = height - state.layoutInfo.beforeContentPadding
        val isCutOff = padding + start + viewHeight > lowerEdge
        return if (isCutOff) state.firstVisibleItemScrollOffset + 1 else 0
    }

    private fun request(index: Int, offset: Int) = moveNow {
        val item = state.layoutInfo.visibleItemsInfo.find { it.index == index }
        val isFirst = item == null || index == state.firstVisibleItemIndex
        val earlier = if (isFirst) -state.firstVisibleItemScrollOffset else item.offset
        shared.noteRequest(offset + earlier)
        state.requestScrollToItem(index, offset)
    }

    /** The key of the item that holds the text, or `null` before its first layout. */
    private var itemKey: Any? = null

    override fun notePlace(content: LayoutPair) {
        super.notePlace(content)
        itemKey = itemOf(content)?.key
    }

    /**
     * Returns the item that holds the text, or `null` when the list no longer shows it.
     *
     * The place of the text does not tell it. The list knows its new items before the pass places
     * them, and the text of an item that went away is still where another one goes.
     */
    private fun findItem(): LazyListItemInfo? =
        state.layoutInfo.visibleItemsInfo.find { it.key == itemKey }
}

/** A text in a layout with the modifier `verticalScroll`. */
@OptIn(InternalMarkdownApi::class)
private class TextInColumn(private val state: ScrollState, view: View) : TextInLayout(state, view) {
    override val shared = SharedContent.of(state)

    override val hasContent: Boolean
        get() = state.viewportSize > 0

    override val isShown: Boolean
        get() = true

    override val height: Int
        get() = state.viewportSize

    override val keepsLowerEdge: Boolean
        get() = false

    override val isAtExactPlace: Boolean
        get() = isAtStart

    override val padding: Int
        get() = 0

    override fun shows(pair: LayoutPair): Boolean = pair.isScrolled && pair.top == -state.value

    override fun notePlace(content: LayoutPair) {
        super.notePlace(content)
        shared.width = content.outer.size.width
    }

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

    /** How far below the top of the layout its content starts in the latest pass. */
    private fun contentTop(): Int? = parents().find { it.outer == viewport }?.top

    override val pendingScroll: Int
        get() {
            val place = contentTop() ?: return 0
            return state.value + place - moves.unplacedAt(place)
        }

    override fun scrollBy(distance: Int) {
        moves.add(distance, state.isScrollInProgress)
        val earlier = state.value
        moveNow { state.dispatchRawDelta(distance.toFloat()) }
        contentTop()?.let { moves.addUnplaced(state.value - earlier, it) }
    }

    /**
     * Brings a scroll to the start of the content if it would have ended there without the texts.
     *
     * An app that scrolls to the start with an animation gives a distance, and the content above the
     * reader can grow meanwhile.
     */
    override suspend fun followScrolls() = coroutineScope {
        launch { super.followScrolls() }
        snapshotFlow { state.isScrollInProgress }.filterNot { it }.collect {
            val distance = moves.duringScroll
            moves.endScroll()
            if (distance > 0 && state.value == distance) {
                state.dispatchRawDelta(-distance.toFloat())
            }
        }
    }

    override fun scrollTo(height: Int, viewHeight: Int) {
        val top = coordinates?.topInWindow() ?: return
        val readerTop = readerTop() ?: return
        scrollBy(top + height - readerTop)
    }

    override fun heightToKeep(start: Int, viewHeight: Int): Int = max(1 - start, 0)
}
