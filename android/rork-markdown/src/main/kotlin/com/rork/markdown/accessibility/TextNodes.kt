package com.rork.markdown.accessibility

import android.content.Context
import android.graphics.Rect
import android.os.Build
import android.os.Bundle
import android.text.SpannableString
import android.text.Spanned
import android.text.TextUtils
import android.text.style.ClickableSpan
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityManager
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityNodeInfo.AccessibilityAction
import android.view.accessibility.AccessibilityNodeInfo.CollectionItemInfo
import android.view.accessibility.AccessibilityNodeProvider
import android.widget.CheckBox
import com.rork.markdown.MarkdownSelection
import com.rork.markdown.MarkdownView
import com.rork.markdown.R
import com.rork.markdown.core.CoreDocument
import com.rork.markdown.core.CoreLibrary
import com.rork.markdown.drawing.DocumentPlaces
import com.rork.markdown.frames.bringIntoSight
import com.rork.markdown.selection.CopyFormat
import com.rork.markdown.selection.LONGEST_SHARED_TEXT
import com.rork.markdown.selection.SelectionUnit
import com.rork.markdown.selection.copyText
import com.rork.markdown.selection.frameOnScreen
import com.rork.markdown.touch.LinkPress
import com.rork.markdown.touch.TextTaps
import com.rork.markdown.touch.shareText
import kotlin.math.max

/**
 * Tells a screen reader such as TalkBack what a view shows, with a node for each stop of the text
 * and one for each list and table around them.
 *
 * The core cuts the text into stops and numbers them, so the focus stays on its text while more
 * arrives. Without a screen reader nobody asks for a node, and nothing runs.
 */
internal class TextNodes(private val view: MarkdownView, private val taps: TextTaps) :
    AccessibilityNodeProvider() {
    private val manager = view.context.getSystemService(AccessibilityManager::class.java)
    private val waitingReport = Runnable(::report)
    private var isReportWaiting = false

    /** The stops of the text, or `null` when nobody asked for them since the last change. */
    private var stops: DocumentStops? = null

    /** Whether the core followed the text since the last change. */
    private var isCurrent = false

    /**
     * The id of the node whose stop has the number 0, and how far the id of a section lies below its
     * number.
     *
     * It grows with each document, so the node of an earlier one that a screen reader still holds
     * finds nothing and opens nothing.
     */
    private var firstId = 0

    /** The largest number that the document gave a stop, a list or a table so far, or -1. */
    private var lastNumber = -1

    /** The number of the stop with the focus of the screen reader, or `null` without one. */
    private var focused: Int? = null

    /** The number of the stop that the screen reader knows to have the focus. */
    private var reportedFocus: Int? = null

    /** Whether the table of the cell with the focus still has to scroll to it. */
    private var isScrollWaiting = false

    /** The room for the text at the latest look for a hidden cell, which less room can hide again. */
    private var seenWidth = 0

    private val actionIds = ActionIds()

    /** Whether the reader can copy text and use it in the actions of the app. */
    private val canSelect: Boolean
        get() = view.isEnabled && view.isTextSelectable

    private val textWidth: Int
        get() = view.width - view.paddingLeft - view.paddingRight

    /** The number of the stop under the finger of a reader who explores the screen. */
    private var hovered: Int? = null

    /** The [mark] of the stop with the focus, as the screen reader knows it. */
    private var reportedMark: Boolean? = null

    /** The place of a reader who goes through a stop by letters or words. */
    private var cursor: Cursor? = null

    /**
     * The links that a screen reader found, by the number of their stop.
     *
     * TalkBack opens a link from its list of links by the span that it got with the node, so a node
     * has the same span as long as its link has the same address.
     */
    private val links = HashMap<Int, Link>()

    /** The indexes of the cells in the headers of the tables, by the number of the table. */
    private val headers = HashMap<Int, List<Int>>()

    private val core: CoreDocument?
        get() = view.document?.core?.takeIf { view.drawsText }

    init {
        taps.codeButtons.onChange = ::onChanged
    }

    /** Whether the screen reader reads a part of the text. */
    val hasFocus: Boolean
        get() = focused != null

    /** Forgets the nodes, because the view shows another document from now on. */
    fun leave() {
        firstId += lastNumber + 1
        lastNumber = -1
        links.clear()
        hovered = null
        forgetFocus()
        onChanged()
    }

    /** Forgets the focus and what waits, because the view leaves its window. */
    fun onDetachedFromWindow() {
        view.removeCallbacks(waitingReport)
        isReportWaiting = false
        stops = null
        isCurrent = false
        hovered = null
        forgetFocus()
    }

    /** Notes that another text takes the place of this one, with its tables at their starts. */
    fun startOver() {
        isScrollWaiting = true
    }

    /** Follows the actions that the app adds to selected text. */
    fun onActionsChanged() {
        if (actionIds.follow(view.selectionActions)) onChanged()
    }

    /**
     * Tells the screen reader that the text changed or moved, that it reacts to other clicks or that
     * a button above code shows a check mark or lost it.
     *
     * The box of a task and an image can change in the layout some time after the text did, so the
     * stops can change with the layout alone.
     *
     * Text can arrive many times in a second, and a screen reader reads its nodes again each time.
     * It hears of all changes within [REPORT_DELAY] at once, as Android does for its own views.
     */
    fun onChanged() {
        stops = null
        isCurrent = false
        if (isReportWaiting || !manager.isEnabled || !view.isAttachedToWindow) return
        isReportWaiting = true
        view.postDelayed(waitingReport, REPORT_DELAY)
    }

    /**
     * Follows the finger of a reader who explores the screen, and returns whether it is on a stop.
     *
     * A mouse without a screen reader sends the same events, which belong to the view then. The view
     * can be higher than its text, and no stop is above or below that. A view of the app that a screen
     * reader can read tells about the finger itself.
     */
    fun onHoverEvent(event: MotionEvent): Boolean {
        if (!manager.isEnabled || !manager.isTouchExplorationEnabled) return false
        val (x, y) = view.textX(event.x) to view.textY(event.y)
        val isOnText = y >= 0 && y < (core?.height ?: 0)
        val hasLeft = event.actionMasked == MotionEvent.ACTION_HOVER_EXIT || !isOnText
        val stops = if (hasLeft) null else stops()
        val index = stops?.let { core?.stopAt(x, y, view.scrolledCards()) }
        val found = index?.let { stops.number(it) }?.takeIf { number ->
            stops.codeViews[number]?.let(::viewsIn).isNullOrEmpty()
        }
        val earlier = hovered
        if (found != earlier) {
            hovered = found
            if (found != null) send(found, AccessibilityEvent.TYPE_VIEW_HOVER_ENTER)
            if (earlier != null) send(earlier, AccessibilityEvent.TYPE_VIEW_HOVER_EXIT)
        }
        return found != null || earlier != null
    }

    override fun createAccessibilityNodeInfo(id: Int): AccessibilityNodeInfo? {
        val stops = stops()
        if (id == HOST_VIEW_ID) {
            val node = newNode(view)
            view.onInitializeAccessibilityNodeInfo(node)
            if (!view.isClickable) {
                node.isFocusable = false
                node.removeAction(AccessibilityAction.ACTION_FOCUS)
            }
            if (stops != null) node.addChildren(stops.roots, stops)
            return node
        }
        val number = numberOf(id)?.let(::described) ?: return null
        val node = newNode(view, id)
        node.packageName = view.context.packageName
        node.isEnabled = view.isEnabled
        node.isImportantForAccessibility = true
        if (stops == null) return node.takeIf { it.describeWaiting(number) }
        val group = stops.group(number)
        if (group == null && stops.index(number) == null) return null
        val parent = stops.parent(number)
        if (parent == null) node.setParent(view) else node.setParent(view, idOf(parent))
        val isDescribed =
            if (group != null) node.describe(group, stops) else node.describe(number, stops)
        return node.takeIf { isDescribed }
    }

    /**
     * Adds the nodes with some numbers.
     *
     * Where a view of the app shows some code and has something to say, that view takes the place of
     * the stop.
     */
    private fun AccessibilityNodeInfo.addChildren(numbers: List<Int>, stops: DocumentStops) {
        for (number in numbers) {
            val shown = stops.codeViews[number]?.let(::viewsIn).orEmpty()
            if (shown.isEmpty()) addChild(view, idOf(number)) else shown.forEach(::addChild)
        }
    }

    /**
     * Returns the views that a screen reader finds in the view of the app for a block of code, or none
     * when there is nothing to read or to click.
     *
     * TalkBack gives a text without a click to the closest container that it stops at. In a
     * `ScrollView` that is the whole content, whose charts it would read one after another before the
     * first line of the text (TalkBack 14.2, 2026-12-31). Each of these views is therefore a stop.
     */
    private fun viewsIn(block: Long): List<View> {
        val shown = view.codeViews.viewOf(block)?.takeIf { it.isReadable } ?: return emptyList()
        val found = ArrayList<View>()
        if (shown.isImportantForAccessibility) found += shown
        else shown.addChildrenForAccessibility(found)
        for (view in found) if (view.isReadable) view.isScreenReaderFocusable = true
        return found
    }

    /**
     * Whether a view has words or something to click, in itself or in a view inside it.
     *
     * A view that draws its content can have its words only in its node.
     */
    private val View.isReadable: Boolean
        get() {
            if (visibility != View.VISIBLE) return false
            if (importantForAccessibility == View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS) {
                return false
            }
            val node = createAccessibilityNodeInfo()
            val hasWords = !node.contentDescription.isNullOrEmpty() || !node.text.isNullOrEmpty()
            val isControl = isClickable || isLongClickable || isFocusable
            return hasWords || isControl || accessibilityNodeProvider != null ||
                this is ViewGroup && (0 until childCount).any { getChildAt(it).isReadable }
        }

    /** The ids of the blocks of code that views of the app show, by the numbers of their stops. */
    val codeViews: Map<Int, Long>
        get() = stops()?.codeViews.orEmpty()

    /** Returns the block of code that a view of the app shows at a stop, or `null` for any other. */
    fun codeViewAt(number: Int): Long? = codeViews[number]

    /** Returns the number of the stop of a block of code that a view of the app shows. */
    fun stopOf(block: Long): Int? =
        codeViews.entries.find { it.value == block }?.key

    /** Returns the id of the node with a number, which is negative for a section. */
    private fun idOf(number: Int): Int = if (number < 0) number - firstId else number + firstId

    /** Returns the number of the node with an id, or `null` for one of an earlier document. */
    private fun numberOf(id: Int): Int? =
        if (id < 0) (id + firstId).takeIf { it < HOST_VIEW_ID }
        else (id - firstId).takeIf { it >= 0 }

    /**
     * Returns the number of the stop or the group that the node with a number describes.
     *
     * When the stop with the focus is gone, its node describes the one in its place until [report]
     * tells of the move. Android looks for the node with the focus each time something in the window
     * changed, and takes the focus away if there is none.
     */
    private fun described(number: Int): Int? = if (number == reportedFocus) focused else number

    /**
     * Describes the stop with the focus while another thread reads a long text, and returns whether
     * it is that stop.
     *
     * The node says nothing and takes no room, as the view shows nothing then. Without a node the
     * focus would be gone before the text is there.
     */
    private fun AccessibilityNodeInfo.describeWaiting(number: Int): Boolean {
        if (core == null || number != focused) return false
        setParent(view)
        isAccessibilityFocused = true
        return true
    }

    override fun findFocus(focus: Int): AccessibilityNodeInfo? {
        follow()
        val isKeyboard = focus == AccessibilityNodeInfo.FOCUS_INPUT
        val number = if (isKeyboard) view.keyboardFocus.focused?.stop else focused
        return number?.takeIf { core != null }?.let { createAccessibilityNodeInfo(idOf(it)) }
    }

    override fun performAction(id: Int, action: Int, arguments: Bundle?): Boolean {
        if (id == HOST_VIEW_ID) return view.performAccessibilityAction(action, arguments)
        val number = numberOf(id) ?: return false
        if (action == AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS) {
            return clearFocus(number)
        }
        if (stops()?.index(number) == null) return false
        return when (action) {
            AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS -> focus(number)
            AccessibilityNodeInfo.ACTION_CLICK -> click(number)
            AccessibilityNodeInfo.ACTION_LONG_CLICK -> openLinkMenu(number)
            AccessibilityNodeInfo.ACTION_NEXT_AT_MOVEMENT_GRANULARITY ->
                step(number, action, arguments, isForward = true)
            AccessibilityNodeInfo.ACTION_PREVIOUS_AT_MOVEMENT_GRANULARITY ->
                step(number, action, arguments, isForward = false)
            android.R.id.accessibilityActionShowOnScreen -> show(number)
            R.id.markdown_copy -> copy(number)
            android.R.id.shareText -> share(number)
            else -> runAction(action, number)
        }
    }

    /** Lets the core follow the text, where a focus moves on if its stop is gone. */
    fun follow() {
        val core = core ?: return
        if (isCurrent) return
        isCurrent = true
        val keyboard = view.keyboardFocus
        val (tasks, images) = (taps.taskListener != null) to (taps.imageListener != null)
        val (reader, next) = core.followStops(focused, keyboard.focused, tasks, images)
        focused = reader
        keyboard.focused = next
    }

    /**
     * Returns the stops of the text, where the focus moves on if its stop is gone, or `null` without
     * a text and while another thread reads a long one.
     */
    private fun stops(): DocumentStops? {
        val core = core ?: return null
        follow()
        stops?.let { return it }
        val found = core.stops() ?: return null
        stops = found
        lastNumber = max(lastNumber, found.last)
        links.keys.removeAll { found.index(it) == null }
        headers.clear()
        return found
    }

    private fun stop(number: Int): TextStop? =
        stops()?.index(number)?.let { core?.stop(it) }

    /**
     * Whether the task of a stop is done or its button shows a check mark, or `null` for a stop with
     * neither.
     */
    private val TextStop.mark: Boolean?
        get() = isChecked ?: button?.let(taps.codeButtons::isCopied)

    /** Whether the button of some code shows a check mark, because it has just copied the code. */
    private val TextStop.isCopied: Boolean
        get() = button?.let(taps.codeButtons::isCopied) == true

    private fun stopPlace(number: Int): StopPlace? =
        stops()?.index(number)?.let { core?.stopPlace(it) }

    /**
     * Sends what waits, unless the reader turned the screen reader off in the meantime, because
     * Android throws for an event that nobody asked for.
     *
     * If the stop with the focus waits for a long text, the report comes with that text.
     */
    private fun report() {
        isReportWaiting = false
        if (!manager.isEnabled) return
        if (focused != null && core != null && stops() == null) return
        moveIntoCodeView()
        val focused = focused
        val stop = focused?.let(::stop)
        val mark = stop?.mark
        if (focused != reportedFocus || textWidth != seenWidth) isScrollWaiting = true
        if (focused != null && isScrollWaiting) isScrollWaiting = !scrollTable(focused)
        seenWidth = textWidth
        val (earlierFocus, earlierMark) = reportedFocus to reportedMark
        reportedFocus = focused
        reportedMark = mark
        if (focused != null && focused != earlierFocus) {
            sendFocus(focused, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED)
        } else if (focused != null && mark != earlierMark) {
            send(focused, AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED) {
                it.contentChangeTypes = STATE_CHANGE
                val hasState = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R
                if (!hasState && stop?.isCopied == true) {
                    it.contentDescription = view.context.getString(R.string.markdown_copied)
                }
            }
        }
        val event = newEvent(AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED)
        event.contentChangeTypes = AccessibilityEvent.CONTENT_CHANGE_TYPE_SUBTREE
        view.sendAccessibilityEventUnchecked(event)
    }

    /**
     * Moves the focus from a stop to the view of the app that took its place.
     *
     * The reader heard the code of a block until then, for example because they jumped to it.
     */
    private fun moveIntoCodeView() {
        val block = focused?.let(::codeViewAt) ?: return
        val shown = viewsIn(block).find { it.isReadable } ?: return
        shown.performAccessibilityAction(AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS, null)
    }

    private fun forgetFocus() {
        focused = null
        reportedFocus = null
        reportedMark = null
        cursor = null
    }

    /**
     * Describes a list, a table or a section, which goes from the start of the text of its first stop
     * to the end of that of its last one.
     *
     * A section can start with a link in a cell, and the cells after it start above that link.
     */
    private fun AccessibilityNodeInfo.describe(
        group: DocumentStops.Group,
        stops: DocumentStops,
    ): Boolean {
        addChildren(group.children, stops)
        when (group) {
            is DocumentStops.TextList -> {
                className = LIST
                collectionInfo = newCollection(group.itemCount, 1, isHierarchical = true)
            }
            is DocumentStops.Table -> {
                className = TABLE
                collectionInfo =
                    newCollection(group.rowCount, group.columnCount, isHierarchical = false)
            }
            is DocumentStops.Section -> className = SECTION
        }
        fun end(group: DocumentStops.Group, child: (List<Int>) -> Int): Int {
            val number = child(group.children)
            return stops.group(number)?.let { end(it, child) } ?: number
        }
        val first = stopPlace(end(group, List<Int>::first)) ?: return false
        val last = stopPlace(end(group, List<Int>::last)) ?: return false
        val (top, bottom) = first.textTop to max(first.textBottom, last.textBottom)
        val right = view.width - view.paddingRight
        setPlace(Rect(view.viewX(0), view.viewY(top), right, view.viewY(bottom)))
        return true
    }

    private fun AccessibilityNodeInfo.describe(number: Int, stops: DocumentStops): Boolean {
        val stop = stop(number) ?: return false
        val place = place(number) ?: return false
        val words = stop.words.trimToParcel()
        val hasKey = number == view.keyboardFocus.focused?.stop
        if (stop.isSilent && !hasKey && number != focused) {
            className = IMAGE
            isImportantForAccessibility = false
            setPlace(place.frame)
            return true
        }
        className = TEXT
        text = words
        isHeading = stop.isHeading
        isScreenReaderFocusable = true
        setPlace(place.frame)
        when (val group = stops.groupAround(number)) {
            is DocumentStops.TextList ->
                if (stop.index != null) {
                    collectionItemInfo = newItem(stop.index, 0, isHeading = false)
                }
            is DocumentStops.Table ->
                if (stop.index != null && stop.column != null) {
                    collectionItemInfo = cellInfo(number, stop.index, stop.column, stops)
                }
            is DocumentStops.Section, null -> {}
        }
        if (stop.button != null) {
            className = BUTTON
            text = null
            contentDescription = view.context.getString(android.R.string.copy)
        }
        val isImage = stop.kind == TextStop.Kind.IMAGE || stop.kind == TextStop.Kind.IMAGE_CELL
        if (isImage && words.isNotEmpty()) {
            className = IMAGE
            text = null
            contentDescription = words
        }
        if (stop.isChecked != null) {
            className = CHECK_BOX
            isCheckable = true
            @Suppress("DEPRECATION")
            isChecked = stop.isChecked
        }
        if (stop.destination != null) {
            text = words.asLink(number, stop.destination)
            extras.putCharSequence(ROLE, view.context.getString(R.string.markdown_link))
        }
        state(stop)?.let { describeState(it) }
        if (clickOn(stop, place) != null) {
            isClickable = true
            addAction(AccessibilityAction.ACTION_CLICK)
        }
        if (stop.destination != null && view.isEnabled) {
            isLongClickable = true
            addAction(AccessibilityAction.ACTION_LONG_CLICK)
        }
        if (stop.canCopy && canSelect) {
            val label = view.context.getString(android.R.string.copy)
            addAction(AccessibilityAction(R.id.markdown_copy, label))
            if (stop.words.length <= LONGEST_SHARED_TEXT) {
                val share = view.context.getString(R.string.markdown_share)
                addAction(AccessibilityAction(android.R.id.shareText, share))
            }
            for ((id, title) in actionIds.ids.zip(actionIds.titles)) {
                addAction(AccessibilityAction(id, title))
            }
        }
        if (words.isNotEmpty()) {
            movementGranularities = units.keys.reduce(Int::or)
            addAction(AccessibilityAction.ACTION_NEXT_AT_MOVEMENT_GRANULARITY)
            addAction(AccessibilityAction.ACTION_PREVIOUS_AT_MOVEMENT_GRANULARITY)
        }
        addAction(AccessibilityAction.ACTION_SHOW_ON_SCREEN)
        if (hasKey) {
            isFocusable = true
            isFocused = true
        }
        isAccessibilityFocused = number == focused
        addAction(
            if (number == focused) {
                AccessibilityAction.ACTION_CLEAR_ACCESSIBILITY_FOCUS
            } else {
                AccessibilityAction.ACTION_ACCESSIBILITY_FOCUS
            },
        )
        return true
    }

    /** Tells the state of a stop, which goes after its words on Android 10. */
    private fun AccessibilityNodeInfo.describeState(state: String) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            stateDescription = state
        } else if (text == null) {
            contentDescription = "$contentDescription, $state"
        } else {
            text = TextUtils.concat(text, ", ", state)
        }
    }

    /** Returns the place of a cell in its table, with the text of its header from Android 13 on. */
    private fun cellInfo(
        number: Int,
        row: Int,
        column: Int,
        stops: DocumentStops,
    ): CollectionItemInfo {
        val isHeading = row == 0
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
            return newItem(row, column, isHeading)
        }
        val header = if (isHeading) null else header(number, column, stops)
        return CollectionItemInfo.Builder()
            .setRowIndex(row)
            .setRowSpan(1)
            .setColumnIndex(column)
            .setColumnSpan(1)
            .setHeading(isHeading)
            .setColumnTitle(header?.words?.trimToParcel()?.toString())
            .build()
    }

    /**
     * Returns the state of a stop that starts a quote or whose button shows a check mark, or `null`
     * for any other stop.
     *
     * TalkBack leaves out its own words for a box when a node describes its state, so in a quote they
     * come from a check box of Android here. On Android 10 a node has no state, and TalkBack always
     * says its own words.
     */
    private fun state(stop: TextStop): String? {
        val context = view.context
        val states = ArrayList<CharSequence?>()
        val hasState = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R
        if (hasState && stop.startsQuote && stop.isChecked != null) {
            val box = CheckBox(context)
            box.isChecked = stop.isChecked
            states += box.stateDescription
        }
        if (stop.isCopied) states += context.getString(R.string.markdown_copied)
        if (stop.startsQuote) states += context.getString(R.string.markdown_blockquote)
        return states.filterNotNull().joinToString().ifEmpty { null }
    }

    /**
     * Returns the cell at the head of a column of the table that has a cell.
     *
     * The first stops of a table are the cells of its header, each with the links in it.
     */
    private fun header(cell: Int, column: Int, stops: DocumentStops): TextStop? {
        var table = cell
        while (stops.group(table) !is DocumentStops.Table) table = stops.parent(table) ?: return null
        val cells =
            headers.getOrPut(table) {
                var first = table
                while (true) first = stops.group(first)?.children?.first() ?: break
                generateSequence(stops.index(first)) { it + 1 }
                    .map { it to core?.stop(it) }
                    .takeWhile { (_, stop) -> stop != null && stop.index != 1 }
                    .mapNotNull { (index, stop) -> index.takeIf { stop?.column != null } }
                    .toList()
            }
        return cells.getOrNull(column)?.let { core?.stop(it) }
    }

    /**
     * Sets the bounds of a node, and whether the reader sees it.
     *
     * A cell that its table scrolled away counts as seen too, because a screen reader leaves out
     * what nobody sees. It comes into view once it gets the focus.
     */
    private fun AccessibilityNodeInfo.setPlace(frame: Rect) {
        val visible = Rect()
        val isShown =
            view.isShown && view.windowVisibility == View.VISIBLE &&
                view.getLocalVisibleRect(visible)
        visible.offset(-view.scrollX, -view.scrollY)
        isVisibleToUser = isShown && frame.top < visible.bottom && visible.top < frame.bottom
        val shown = Rect(visible)
        if (!isVisibleToUser || !shown.intersect(frame)) shown.set(frame)
        setBoundsInScreen(view.frameOnScreen(shown))
    }

    /**
     * Where a stop lies in the view, and the card of the table that has it.
     *
     * The frame ends at the edges of the card. A cell that the card hides has a narrow frame at the
     * edge past which it lies, because Android counts what lies outside of the window as not seen.
     * The name of a language has a narrow frame too where a card has no room for it.
     *
     * @property isHidden Whether the stop lies past an edge of its card.
     */
    private class Place(
        val frame: Rect,
        val card: DocumentPlaces.Card?,
        val isLaidOut: Boolean,
        val isHidden: Boolean,
    )

    private fun place(number: Int): Place? {
        val core = core ?: return null
        val place = stopPlace(number) ?: return null
        val frame = place.frame
        val card = place.table?.let { table ->
            val cards = core.places(frame.top, frame.bottom).cards
            cards.find { it.id.block == table && it.id.formula < 0 }
        }
        var isHidden = false
        if (card != null) {
            frame.offset(-view.offset(card), 0)
            val left = card.frame.left.toInt()
            val right = max(card.frame.right.toInt(), left + 1)
            isHidden = frame.right <= left || frame.left >= right
            frame.left = frame.left.coerceIn(left, right - 1)
            frame.right = frame.right.coerceIn(frame.left + 1, right)
        }
        frame.right = max(frame.right, frame.left + 1)
        frame.offset(view.viewX(0), view.viewY(0))
        return Place(frame, card, place.isLaidOut, isHidden)
    }

    private fun focus(number: Int): Boolean {
        if (number == focused) return false
        focused?.let(::clearFocus)
        focused = number
        reportedFocus = number
        reportedMark = stop(number)?.mark
        isScrollWaiting = !scrollTable(number)
        seenWidth = textWidth
        sendFocus(number, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED)
        return true
    }

    /**
     * Takes the focus from a stop, or from the one in its place while the screen reader does not know
     * of that one yet.
     */
    private fun clearFocus(number: Int): Boolean {
        if (number != focused && number != reportedFocus) return false
        forgetFocus()
        sendFocus(number, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED)
        return true
    }

    /**
     * Returns what a click on a stop does, as a tap on its text would, or `null` for nothing.
     *
     * A task can have nothing but a link or an image. The click then checks the task, and TalkBack
     * opens the link from its list of links. A keyboard goes to each of them, and [isBox] tells which
     * one it is on.
     */
    private fun clickOn(
        stop: TextStop,
        place: Place,
        isBox: Boolean = stop.isChecked != null && taps.taskListener != null,
    ): (() -> Unit)? {
        if (!view.isEnabled) return null
        if (isBox) return stop.markerStart?.let { { taps.checkTask(it) } }
        if (stop.destination != null) return { taps.openLink(stop.destination) }
        if (stop.button != null) return { taps.codeButtons.copy(stop.button) }
        if (!place.isLaidOut || place.isHidden) return null
        val image =
            when (stop.kind) {
                TextStop.Kind.IMAGE -> taps.imageIn(place.frame)
                TextStop.Kind.IMAGE_CELL -> taps.imageInCell(place.frame)
                else -> null
            }
        return image?.let { { taps.openImage(it) } }
    }

    /** Does what a tap on the box of a task does, or on what else a stop has, and reports a click. */
    fun click(number: Int, isBox: Boolean) {
        val (stop, place) = (stop(number) ?: return) to (place(number) ?: return)
        click(number, clickOn(stop, place, isBox))
    }

    private fun click(number: Int): Boolean {
        val stop = stop(number) ?: return false
        val place = place(number) ?: return false
        return click(number, clickOn(stop, place))
    }

    private fun click(number: Int, click: (() -> Unit)?): Boolean {
        if (click == null) return false
        val document = view.document
        click()
        if (view.document === document) send(number, AccessibilityEvent.TYPE_VIEW_CLICKED)
        return true
    }

    /**
     * Returns the address of the link with the focus while a screen reader takes the touches, or
     * `null` for any other stop.
     *
     * A double tap that holds then reaches the view as a press on the middle of the stop. If the link
     * goes on in another line, that point can lie beside it.
     */
    fun focusedLink(): String? {
        if (!manager.isTouchExplorationEnabled || !view.isEnabled) return null
        return focused?.let(::stop)?.destination
    }

    /** Opens the menu of the link that a stop is, and returns whether it shows. */
    fun openLinkMenu(number: Int): Boolean {
        val destination = stop(number)?.destination?.takeIf { view.isEnabled } ?: return false
        if (!view.linkMenu.open(LinkPress(destination))) return false
        send(number, AccessibilityEvent.TYPE_VIEW_LONG_CLICKED)
        return true
    }

    private fun copy(number: Int): Boolean {
        val text = copied(number, CopyFormat.PLAIN_TEXT) ?: return false
        return view.context.copyText(text, copied(number, CopyFormat.HTML))
    }

    private fun share(number: Int): Boolean {
        val text = copied(number, CopyFormat.PLAIN_TEXT) ?: return false
        if (text.length > LONGEST_SHARED_TEXT) return false
        view.context.shareText(text)
        return true
    }

    /** Runs an action of the app with the text of a stop, as if the reader had selected it. */
    private fun runAction(id: Int, number: Int): Boolean {
        val action = view.selectionActions.getOrNull(actionIds.ids.indexOf(id)) ?: return false
        val text = copied(number, CopyFormat.PLAIN_TEXT) ?: return false
        action.onClick(MarkdownSelection(text, copied(number, CopyFormat.MARKDOWN).orEmpty()))
        return true
    }

    /** Returns the text of a stop in a format, or `null` when the reader has nothing to copy. */
    private fun copied(number: Int, format: CopyFormat): String? {
        val core = core?.takeIf { canSelect } ?: return null
        val index = stops()?.index(number) ?: return null
        return core.copiedStop(index, format).ifEmpty { null }
    }

    /** Scrolls the table of a cell and the views around this one until the reader sees the stop. */
    private fun show(number: Int): Boolean {
        scrollTable(number)
        val frame = frame(number) ?: return false
        frame.offset(view.scrollX, view.scrollY)
        view.bringIntoSight(frame)
        return true
    }

    /** Returns where a stop lies in the view, or `null` when the text no longer has it. */
    fun frame(number: Int): Rect? = place(number)?.frame

    /** Tells a screen reader that the focus of a keyboard is on a stop now. */
    fun onKeyboardFocus(number: Int) {
        send(number, AccessibilityEvent.TYPE_VIEW_FOCUSED)
    }

    /**
     * Scrolls the table of a cell as little as it takes to show the cell, and returns whether the
     * text of the stop has the layout that this needs.
     *
     * A cell can be wider than its table. The link with the focus of a keyboard then comes into sight
     * and not the start of the cell.
     */
    fun scrollTable(number: Int): Boolean {
        val place = place(number)?.takeIf { it.isLaidOut } ?: return false
        val card = place.card ?: return true
        val frame = stopPlace(number)?.frame ?: return false
        val link = view.keyboardFocus.columnsOf(number)
        if (link != null && frame.width() > card.frame.width()) {
            frame.left = link.first
            frame.right = link.last
        }
        val offset = view.offset(card)
        val atLeft = frame.left - card.frame.left.toInt()
        val atRight = frame.right - card.frame.right.toInt()
        val isRightToLeft = card.offsets.first < 0
        val shown =
            when {
                atRight <= atLeft -> offset.coerceIn(atRight, atLeft)
                isRightToLeft -> atRight
                else -> atLeft
            }
        if (shown != offset) view.scroll(card, shown.coerceIn(card.offsets))
        return true
    }

    /** A place in what a stop says, between the text before it and the text after it. */
    private class Cursor(val number: Int, val before: String, val after: String) {
        /**
         * Returns the offset of the place in the words that the stop says now.
         *
         * If they changed before the place, it moves to the change that the reader comes to first,
         * so that the reader misses nothing.
         */
        fun placeIn(words: String, isForward: Boolean): Int =
            if (isForward || words.startsWith(before)) before.commonPrefixWith(words).length
            else words.length - after.commonSuffixWith(words).length
    }

    /** Goes to the next or the previous letter, word or paragraph of a stop, and has it read. */
    private fun step(number: Int, action: Int, arguments: Bundle?, isForward: Boolean): Boolean {
        val key = AccessibilityNodeInfo.ACTION_ARGUMENT_MOVEMENT_GRANULARITY_INT
        val granularity = arguments?.getInt(key) ?: return false
        val unit = units[granularity] ?: return false
        val words = stop(number)?.words?.trimToParcel()?.toString() ?: return false
        val start = if (isForward) 0 else words.length
        val place = cursor?.takeIf { it.number == number }?.placeIn(words, isForward) ?: start
        val found =
            CoreLibrary.textBeside(words.encodeToByteArray(), place, unit.ordinal, isForward)
        if (found < 0) return false
        val (from, to) = (found ushr Int.SIZE_BITS).toInt() to found.toInt()
        val reached = if (isForward) to else from
        cursor = Cursor(number, words.substring(0, reached), words.substring(reached))
        send(number, AccessibilityEvent.TYPE_VIEW_TEXT_TRAVERSED_AT_MOVEMENT_GRANULARITY) {
            it.fromIndex = from
            it.toIndex = to
            it.action = action
            it.movementGranularity = granularity
            it.text += words
        }
        return true
    }

    /**
     * Tells that a stop got the focus or lost it, and asks for a frame.
     *
     * Android draws a frame around the stop with the focus, but only when the window draws again.
     */
    private fun sendFocus(number: Int, type: Int) {
        send(number, type)
        view.invalidate()
    }

    private fun send(number: Int, type: Int, describe: (AccessibilityEvent) -> Unit = {}) {
        if (!manager.isEnabled) return
        val event = newEvent(type)
        view.onInitializeAccessibilityEvent(event)
        event.setSource(view, idOf(number))
        event.className = TEXT
        describe(event)
        view.parent?.requestSendAccessibilityEvent(view, event)
    }

    /** Marks a text as a link, so that a screen reader finds it when the reader looks for links. */
    private fun CharSequence.asLink(number: Int, destination: String): CharSequence {
        val text = SpannableString(this)
        val known = links[number]?.takeIf { it.destination == destination }
        val link = known ?: Link(destination).also { links[number] = it }
        text.setSpan(link, 0, text.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        return text
    }

    private inner class Link(val destination: String) : ClickableSpan() {
        override fun onClick(widget: View) {
            if (view.isEnabled) taps.openLink(destination)
        }
    }

    private companion object {
        const val TEXT = "android.widget.TextView"
        const val CHECK_BOX = "android.widget.CheckBox"
        const val IMAGE = "android.widget.ImageView"
        const val BUTTON = "android.widget.Button"
        const val LIST = "android.widget.ListView"
        const val TABLE = "android.widget.GridView"
        const val SECTION = "android.view.ViewGroup"

        /** The key for the word that a screen reader says for what a node is, as AndroidX has it. */
        const val ROLE = "AccessibilityNodeInfo.roleDescription"

        /**
         * How an event names another state, which is a part of the description on Android 10.
         *
         * TalkBack then reads what changed from the description of the event, not from the node
         * (TalkBack 14.2 on Android 10, 2026-12-30).
         */
        val STATE_CHANGE =
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                AccessibilityEvent.CONTENT_CHANGE_TYPE_STATE_DESCRIPTION
            } else {
                AccessibilityEvent.CONTENT_CHANGE_TYPE_CONTENT_DESCRIPTION
            }

        /** How long in milliseconds the changes of the text wait for each other. */
        const val REPORT_DELAY = 100L

        /** The most characters of a node, as in a `TextView`, because Android passes it on whole. */
        const val LONGEST_TEXT = 100_000

        /** The steps in a stop by the numbers that Android gives them. */
        val units =
            mapOf(
                AccessibilityNodeInfo.MOVEMENT_GRANULARITY_CHARACTER to SelectionUnit.CHARACTER,
                AccessibilityNodeInfo.MOVEMENT_GRANULARITY_WORD to SelectionUnit.WORD,
                AccessibilityNodeInfo.MOVEMENT_GRANULARITY_PARAGRAPH to SelectionUnit.PARAGRAPH,
            )

        fun CharSequence.trimToParcel(): CharSequence {
            if (length <= LONGEST_TEXT) return this
            val splitsPair = this[LONGEST_TEXT - 1].isHighSurrogate()
            return subSequence(0, if (splitsPair) LONGEST_TEXT - 1 else LONGEST_TEXT)
        }
    }
}
