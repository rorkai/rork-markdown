package com.rork.markdown.compose

import android.view.View
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.gestures.ScrollableState
import androidx.compose.foundation.interaction.DragInteraction
import androidx.compose.foundation.interaction.Interaction
import androidx.compose.foundation.interaction.InteractionSource
import androidx.compose.foundation.lazy.LazyListItemInfo
import androidx.compose.foundation.lazy.LazyListLayoutInfo
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.snapshots.Snapshot
import com.rork.markdown.InternalMarkdownApi
import com.rork.markdown.frames.ScrolledLayout
import java.lang.ref.WeakReference
import java.util.WeakHashMap
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * What a scrolling layout of Compose shows, which all texts in it share.
 *
 * It stays as long as the app keeps the [state] of the layout. An app can keep that longer than a
 * window, so this holds neither the window nor the state.
 */
@OptIn(InternalMarkdownApi::class)
internal abstract class SharedContent<State : ScrollableState>(state: State) : ScrolledLayout {
    private val stateReference = WeakReference(state)
    private var viewReference = WeakReference<View>(null)

    /** The state of the layout, which each text in it keeps. */
    protected val state: State
        get() = checkNotNull(stateReference.get()) { "The layout is gone." }

    /** The view that draws the layout, or `null` for one that no follower can scroll. */
    final override var view: View?
        get() = viewReference.get()?.takeIf { stateReference.get() != null }
        set(value) {
            if (viewReference.get() !== value) viewReference = WeakReference(value)
        }

    final override val fits: Boolean
        get() = !state.canScrollForward && !state.canScrollBackward

    /** What the texts asked the layout to scroll. */
    val moves = OwnMoves()

    final override var follower: ScrolledLayout.Follower? = null

    protected abstract val interactions: InteractionSource

    /** Whether the latest drag that the layout told of has not ended yet. */
    private var isInDrag = false

    /** The number of texts that follow the finger, without which no text hears of the end of a drag. */
    private var observers = 0

    final override val isDragged: Boolean
        get() = isInDrag && state.isScrollInProgress

    /** Follows the finger that scrolls the layout, until the caller leaves the composition. */
    suspend fun followDrags() {
        observers++
        try {
            interactions.interactions.collect(::noteInteraction)
        } finally {
            if (--observers == 0) isInDrag = false
        }
    }

    private fun noteInteraction(interaction: Interaction) {
        when (interaction) {
            is DragInteraction.Start -> isInDrag = true
            is DragInteraction.Stop,
            is DragInteraction.Cancel -> {
                isInDrag = false
                follower?.onDragEnd()
            }
        }
    }

    /** Whether the state counts from the lower edge of the layout upward. */
    abstract val isReversed: Boolean

    /** The direction in which the state counts, which is 1 for down and -1 for up. */
    protected val direction: Int
        get() = if (isReversed) -1 else 1

    final override fun scrollBy(distance: Int) = moveNow {
        val moved = state.dispatchRawDelta((direction * distance).toFloat()).roundToInt()
        moves.add(moved, state.isScrollInProgress)
    }

    companion object {
        private val all = WeakHashMap<ScrollableState, SharedContent<*>>()

        fun of(state: LazyListState): LazyListContent =
            all.getOrPut(state) { LazyListContent(state) } as LazyListContent

        fun of(state: ScrollState): ColumnContent =
            all.getOrPut(state) { ColumnContent(state) } as ColumnContent
    }
}

/**
 * Gives a state another offset, and tells Compose of it at once.
 *
 * Compose hears of a new state only after the frame otherwise. The views already give their texts
 * another place in this frame, and the two have to move together.
 */
internal fun moveNow(change: () -> Unit) {
    change()
    Snapshot.sendApplyNotifications()
}

/**
 * The items of a `LazyColumn`, which lays out only those on the screen.
 *
 * With `reverseLayout`, the list counts its items and all distances from its lower edge upward.
 */
@OptIn(InternalMarkdownApi::class)
internal class LazyListContent(state: LazyListState) : SharedContent<LazyListState>(state) {
    /** Which item of the list it was, and how far below the start of the list it began. */
    private class ItemPlace(val index: Int, val top: Int)

    /** The items at the latest [notePlace] by their keys, and the first visible one of them. */
    private var places = emptyMap<Any, ItemPlace>()
    private var firstKey: Any? = null
    private var first = ItemPlace(0, 0)

    /** What the texts had asked for at that time. */
    private var notedMoves = 0

    /** What the texts asked for since the list laid out its items, and that layout. */
    private var requested = 0
    private var requestedIn = WeakReference<LazyListLayoutInfo>(null)

    private val layout: LazyListLayoutInfo
        get() = state.layoutInfo

    override val isReversed: Boolean
        get() = layout.reverseLayout

    override val interactions: InteractionSource
        get() = state.interactionSource

    override val width: Int
        get() = layout.viewportSize.width

    override val height: Int
        get() = max(layout.viewportSize.height - topPadding - bottomPadding, 0)

    override val topPadding: Int
        get() = layout.run { if (reverseLayout) afterContentPadding else beforeContentPadding }

    override val bottomPadding: Int
        get() = layout.run { if (reverseLayout) beforeContentPadding else afterContentPadding }

    override val distanceToEnd: Int
        get() {
            if (layout.reverseLayout) return state.firstVisibleItemScrollOffset
            val last = layout.visibleItemsInfo.maxByOrNull { it.index } ?: return 0
            if (!state.canScrollForward) return 0
            val lowerEdge = layout.viewportEndOffset - bottomPadding
            return max(last.offset + last.size - lowerEdge, 0)
        }

    override val isDistanceExact: Boolean
        get() {
            if (layout.reverseLayout) return state.firstVisibleItemIndex == 0
            if (!state.canScrollForward) return true
            val last = layout.visibleItemsInfo.maxOfOrNull { it.index }
            return last == layout.totalItemsCount - 1 && distanceToEnd > 0
        }

    override val itemCount: Int
        get() = layout.totalItemsCount

    override val isWhole: Boolean
        get() = false

    /** Notes a distance that the list scrolls once it lays out its items. */
    fun noteRequest(distance: Int) {
        requested = distance + if (requestedIn.get() === layout) requested else 0
        requestedIn = WeakReference(layout)
        moves.add(distance, isDuringScroll = false)
    }

    /** Returns where an item begins once the list has moved by all that the texts asked for. */
    private fun topOf(item: LazyListItemInfo): Int =
        item.offset - if (requestedIn.get() === layout) requested else 0

    /**
     * Returns the first visible item, or `null` before the list lays out the one that the app asked
     * for.
     */
    private fun firstItem(): LazyListItemInfo? =
        layout.visibleItemsInfo.find { it.index == state.firstVisibleItemIndex }

    /** Where the first visible item begins. Compose shows a sticky header elsewhere. */
    private val firstTop: Int
        get() = -state.firstVisibleItemScrollOffset

    override fun notePlace() {
        val item = firstItem() ?: return
        firstKey = item.key
        first = ItemPlace(item.index, firstTop)
        places = layout.visibleItemsInfo.associate { it.key to ItemPlace(it.index, topOf(it)) }
        notedMoves = moves.total
    }

    override fun scrolledDistance(): Int = direction * scrolledForward()

    /**
     * Returns how far the list scrolled away from the edge where it starts.
     *
     * A list keeps the first visible item in its place while others change their heights, so that one
     * tells it. The app can also show another item in its place, above others that stay.
     *
     * If the list begins with another item now, a text above it can have grown in the same frame. The
     * order of the two then gives the direction.
     */
    private fun scrolledForward(): Int {
        val item = firstItem() ?: return 0
        val own = moves.total - notedMoves
        if (item.key == firstKey || isInPlaceOfFirst(item)) return first.top - firstTop - own
        val earlier = places[item.key]
        val isLower = (earlier?.index ?: item.index) > first.index
        val scrolled =
            if (isLower) {
                earlier?.let { it.top - firstTop } ?: height
            } else {
                val later = layout.visibleItemsInfo.find { it.key == firstKey }
                later?.let { first.top - topOf(it) } ?: -height
            }
        return if (isLower) max(scrolled - own, 0) else min(scrolled - own, 0)
    }

    /** Returns whether an item is new in the place of the first one, above another one that stayed. */
    private fun isInPlaceOfFirst(item: LazyListItemInfo): Boolean =
        item.index == first.index &&
            item.key !in places &&
            layout.visibleItemsInfo.any { places[it.key]?.index == it.index }
}

/** The content of a layout with the modifier `verticalScroll`, which is laid out as a whole. */
@OptIn(InternalMarkdownApi::class)
internal class ColumnContent(state: ScrollState) : SharedContent<ScrollState>(state) {
    /** The state does not tell it, so each text notes it. */
    override var width = 0

    /**
     * The state does not tell this either, and each text notes it from the place of the content.
     *
     * No place shows it before the content is higher than the layout.
     */
    override var isReversed = false

    private var notedPlace = 0

    private val place: Int
        get() = state.value - moves.total

    override val interactions: InteractionSource
        get() = state.interactionSource

    override val height: Int
        get() = state.viewportSize

    /** The padding of such a layout is a part of its content. */
    override val topPadding: Int
        get() = 0

    override val bottomPadding: Int
        get() = 0

    override val distanceToEnd: Int
        get() = if (isReversed) state.value else max(state.maxValue - state.value, 0)

    override val isDistanceExact: Boolean
        get() = true

    override val itemCount: Int?
        get() = null

    override val isWhole: Boolean
        get() = true

    override fun notePlace() {
        notedPlace = place
    }

    override fun scrolledDistance(): Int = direction * (place - notedPlace)
}
