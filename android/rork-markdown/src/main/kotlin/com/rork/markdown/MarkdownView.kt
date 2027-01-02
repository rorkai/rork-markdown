package com.rork.markdown

import android.content.Context
import android.content.res.Configuration
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Rect
import android.graphics.RectF
import android.net.Uri
import android.os.Parcelable
import android.os.SystemClock
import android.util.AttributeSet
import android.util.SparseArray
import android.util.Size
import android.view.ActionMode
import android.view.ContextMenu
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.PointerIcon
import android.view.View
import android.view.ViewGroup
import android.view.ViewTreeObserver
import android.view.accessibility.AccessibilityNodeProvider
import android.widget.FrameLayout
import com.rork.markdown.accessibility.TextNodes
import com.rork.markdown.core.CoreDocument
import com.rork.markdown.core.checkMainThread
import com.rork.markdown.drawing.ContentFades
import com.rork.markdown.drawing.ContrastSetting
import com.rork.markdown.drawing.DocumentColors
import com.rork.markdown.drawing.DocumentPlaces
import com.rork.markdown.drawing.DocumentRenderer
import com.rork.markdown.drawing.FadingFrame
import com.rork.markdown.drawing.Heights
import com.rork.markdown.frames.EndScroller
import com.rork.markdown.frames.FirstLayoutTime
import com.rork.markdown.frames.FrameRate
import com.rork.markdown.frames.ListRows
import com.rork.markdown.frames.Motion
import com.rork.markdown.frames.ReaderPlace
import com.rork.markdown.frames.ScrollAnchor
import com.rork.markdown.frames.ScrollingLayout
import com.rork.markdown.frames.ScrollEvent
import com.rork.markdown.frames.SkippedFrames
import com.rork.markdown.frames.stopScrolling
import com.rork.markdown.images.DocumentImages
import com.rork.markdown.images.LoadedImage
import com.rork.markdown.images.PlacedImage
import com.rork.markdown.selection.CopyFormat
import com.rork.markdown.selection.TextSelection
import com.rork.markdown.selection.scrolledCards
import com.rork.markdown.text.DocumentStyle
import com.rork.markdown.text.FontState
import com.rork.markdown.text.MathFont
import com.rork.markdown.touch.CardScroll
import com.rork.markdown.touch.KeyboardFocus
import com.rork.markdown.touch.LinkMenu
import com.rork.markdown.touch.TextTaps
import com.rork.markdown.touch.activity
import com.rork.markdown.views.CodeViews
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * A view that shows the Markdown text of a [document].
 *
 * The view fills the width that its parent gives it and is as high as its text. It does not
 * scroll, so an app puts a long text into a scrolling view. It follows the text while pieces
 * arrive.
 *
 * A table, code or a formula that is wider than the view scrolls sideways under a finger or a wheel.
 * The row above some code stays in its place then. What scrolled keeps its place while the text grows
 * and when another view shows the document. It shows a scroll bar while it moves. From Android 12 on
 * it stretches at its ends. Like the scrolling views of Android, it does not stretch when
 * [getOverScrollMode] is [OVER_SCROLL_NEVER], when the device has its animations turned off, or when
 * the view draws without hardware acceleration.
 *
 * The view lays out the text on the screen before it draws, and other threads lay out the rest. A
 * paragraph that is too long for one frame shows once they are done with it. Until then, the height
 * of the view is an estimate.
 *
 * When text gets another height, the view moves the scrolling view around it, so that the line at
 * the top of the screen keeps its place. This works in a `ScrollView`, a `NestedScrollView`, a
 * `ListView`, and a `RecyclerView` with a `LinearLayoutManager`. A reader at the very top stays
 * there, and an app that scrolls at the same time wins. A scrolling layout of Jetpack Compose is no
 * view, so there only the composable of this library does the same, with the state of the layout. It
 * follows the end there in the same way, too.
 *
 * A reader at the end of the scrolling view follows the text while it grows. The content glides to its
 * new end, so the text does not jump by a line, and stops as soon as a finger touches it. A reader
 * above the end keeps their line. An app that follows the end itself, or wants neither, sets
 * [scrollAdjustment].
 *
 * A `RecyclerView` does not tell the view of a row that begins below the screen. An app that adds a
 * long row and one with an open text below it therefore scrolls to them, and the view then follows
 * that text. In a list with `stackFromEnd` or `reverseLayout`, the glide begins once the rows no
 * longer fit on the screen. Until then, nothing can scroll, and the rows go up line by line.
 *
 * The view follows its document by itself, so an app does not tell the adapter of a list that the
 * text changed. A `RecyclerView` would then show the row in another view and fade to it, and the text
 * would blink.
 *
 * When the screen turns, Android replaces the activity. If the app gives the same document to a view
 * in the next one, the scrolling view around it starts at the line that the reader saw. With several
 * texts, the topmost one on the screen decides. A document that comes when the reader can already
 * scroll other content there leaves it in its place. A list first brings back its rows itself. For
 * that it needs an ID, and its adapter needs the rows before the first layout.
 *
 * Text can also show under a bar at the top, such as the status bar. The scrolling view then has
 * padding there and `clipToPadding` is `false`. The reader reads from the lower edge of the padding,
 * so the first line below it is the one that keeps its place.
 *
 * Some letters reach a little past the left or right edge of the text, such as an italic j at the
 * start of a line. The view draws them whole in its padding. What reaches past the view itself is
 * cut off by its parent, unless `clipChildren` is `false` there. If the text starts at the edge of
 * the view, give the view some padding, such as 8 dp, and take as much from the margin around it.
 * Then the text stays in its place.
 *
 * In a window, the view draws only the text on the screen and near it. A picture of the whole text
 * needs a canvas without hardware acceleration, such as that of a bitmap.
 *
 * The colors come from the Android theme of the view's context, in which `textColorPrimary` colors
 * the text, `textColorSecondary` quotes, the markers of lists and the row above code, and
 * `textColorLink` links. Links are also underlined, as in a `TextView`, because many themes give
 * them a color close to that of the text. The body text has 16 sp and follows the text size and the
 * bold text that the reader chose in the settings. An app sets colors, sizes and spacing of its own
 * with a [style].
 *
 * A tap on a link opens its address, and [setOnLinkClickListener] lets an app do something else. The
 * boxes of tasks such as `- [ ] Buy milk` react to a tap once the app sets a listener with
 * [setOnTaskClickListener], and images without a link with [setOnImageClickListener].
 *
 * A long press or a right click on a link opens the context menu of the view. It shows the address and
 * has entries that open, copy and share it, and one that selects the text of the link if the reader
 * can select text. An app adds entries as in any other view, and [LinkContextMenuInfo] tells it the
 * link. In a `ListView`, the listener for long clicks on the rows comes before this menu.
 *
 * The row above a block of code names its language, such as "JavaScript" for `js`, and has a button
 * that copies the code. After a tap, the button shows a check mark for a while. A style leaves the
 * row out when [MarkdownStyle.CodeBlockStyle.isHeaderVisible] is `false` in it. The code has one
 * color until the app sets a [codeHighlighter].
 *
 * An app can show a block of code in a view of its own, such as a chart that the block describes. The
 * [codeBlockRenderers] make these views, and [MarkdownCodeBlockRenderer] tells how they lie in the
 * text. Such a view is a child of this one. An app cannot add any other child.
 *
 * While a text grows, its new words appear at once or fade in, as [contentTransition] says.
 *
 * A reader selects text with a long press or a double tap and copies it with its formatting, as in
 * a `TextView`. An app turns that off with [isTextSelectable].
 *
 * An image shows its alternative text unless the app sets an [imageLoader]. The view asks the loader
 * for a picture when the image comes near the window, and lets go of it when the image is far away
 * again.
 *
 * A keyboard reaches all that reacts to a tap, such as a link or the button above code. Tab and the
 * arrow keys go from one to the next, and it has the color of selected text behind it. Enter and
 * Space do what a tap does, and holding one of them opens the menu of a link. An app turns this off
 * when it sets [isFocusable] to `false`. A tap never gives the view the focus.
 *
 * TalkBack reads the text part by part, such as a paragraph, an item of a list, a cell of a table, a
 * link or a formula. A double tap on a link, a task, an image or the button above code does what a
 * tap does without TalkBack, and a double tap that holds opens the menu of a link. Every part with a
 * text of its own has the action "Copy" while the reader can select text. The words "Link",
 * "Blockquote" and "Copied" come from the string resources `markdown_link`, `markdown_blockquote` and
 * `markdown_copied`, which an app can replace. The entries for a link are `markdown_open_link`,
 * `markdown_copy_link` and `markdown_share_link`. A formula reads in Russian beside Russian text and
 * in English beside any other.
 */
public class MarkdownView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
    defStyleAttr: Int = 0,
    defStyleRes: Int = 0,
) : ViewGroup(context, attrs, defStyleAttr, defStyleRes) {
    /** The settings of the reader that the sizes, the fonts and the colors depend on. */
    private var settings = Configuration(resources.configuration)
    private var sizes = DocumentStyle(resources, MarkdownStyle.DEFAULT, isRightToLeft = false)
    internal var renderer: DocumentRenderer? = null
        private set

    /**
     * The fonts that the text is laid out in, which the renderer needs to find its glyphs.
     *
     * The view keeps them, because the [SharedFonts][com.rork.markdown.text.SharedFonts] forget them
     * once another view asks for the fonts of other languages, or once there are too many.
     */
    private var fonts: FontState? = null

    init {
        MathFont.assets = context.assets
        if (focusable == FOCUSABLE_AUTO) focusable = FOCUSABLE
        setWillNotDraw(false)
        isTransitionGroup = true
    }

    private val scrollAnchor = ScrollAnchor(this)
    private val cardScroll = CardScroll(this)
    internal val textTaps = TextTaps(this)
    internal val linkMenu = LinkMenu(this, textTaps)
    internal val keyboardFocus = KeyboardFocus(this, textTaps)
    private val documentImages = DocumentImages(ImageEvents())
    internal val codeViews = CodeViews(this)

    /** Whether [withoutLayout] works on a view for a block of code. */
    private var laysOutCodeView = false

    /** The rate of frames that the view asks for while it fades something in or glides. */
    internal val frameRate = FrameRate(this)
    internal val contentFades = ContentFades(this, frameRate)

    /** How much of the new content shows in the latest drawing, or `null` when all of it does. */
    private var fades: FadingFrame? = null
    internal val textSelection = TextSelection(this)
    private val contrast = ContrastSetting(context, ::followStyle)

    /** What a screen reader reads. */
    internal val textNodes = TextNodes(this, textTaps)
    private val afterLayout = ViewTreeObserver.OnGlobalLayoutListener(::finishLayout)
    private val beforeDrawing = ViewTreeObserver.OnPreDrawListener(::prepareFrame)

    /**
     * Whether the window leaves out the next frame, because the scrolling view cannot show the line
     * of the reader before another layout.
     *
     * No text in the scrolling view prepares that frame, because it would note a wrong place of the
     * reader.
     */
    private var skipsFrame = false

    /** Whether the document has the fonts, the style and the width of this view. */
    private var isMeasured = false

    /** The width and the height that the view reported for its text last. */
    private var textWidth = 0
    private var textHeight = 0

    /** What the parent asked of the height in the latest measurement, such as a limit. */
    private var heightSpec = MeasureSpec.UNSPECIFIED

    /** The width of the text in the latest layout. */
    private var laidOutWidth = 0

    /**
     * Where the reader was before the layout that gives the text another width, or before the next
     * one when that could not bring them back.
     *
     * A parent can measure the view at another width and then lay it out at the one that it had.
     */
    private var placeBeforeLayout: ReaderPlace? = null

    /** How many frames in a row asked a layout of Compose to scroll to the line of the reader. */
    private var framesToReader = 0

    /** The scrolling views whose content a finger on the view holds. */
    private var heldScrollers = emptyList<EndScroller>()

    /** The [CoreDocument.updateCount] at the latest look, which grows with the text. */
    private var seenUpdateCount = 0L

    /** The revision of the layout and the top of the text that the view last asked to draw. */
    private var shownRevision = -1L
    private var shownTop = 0

    private val visible = Rect()
    private val window = RectF()
    private val toView = Matrix()

    /**
     * Where the text starts below the top of the view, in pixels.
     *
     * Everything that turns a place in the view into one in the text, or the other way, starts from
     * here. The text can lie elsewhere than below the padding, as [ScrollAnchor] explains.
     */
    internal val textTop: Int
        get() = paddingTop - scrollAnchor.shift

    /**
     * The document that the view shows, or `null` for an empty view.
     *
     * A document shows in one view at a time. A view that gets the document of another one takes
     * it over, and the other view becomes empty.
     *
     * @throws IllegalStateException The document that the view gets is closed, or the call runs on
     *   another thread than the main one.
     */
    public var document: MarkdownDocument? = null
        get() {
            checkMainThread()
            return field
        }
        set(value) {
            checkMainThread()
            if (value === field) return
            value?.core?.requireOpen()
            if (isAttachedToWindow) {
                field?.earlierStart = null
                if (isActivityReplaced()) field?.noteStartInLayout()
            }
            if (scrollAnchor.layoutId == null) field?.let(::tellReplaced)
            frameRate.follow(Motion.GLIDE, isMoving = false)
            cardScroll.reset()
            textTaps.leave()
            textTaps.startOver()
            documentImages.clear()
            contentFades.forget()
            textSelection.leave()
            textSelection.clear()
            codeViews.clear()
            field?.leave(this)
            field = value
            textNodes.leave()
            keyboardFocus.leave()
            value?.moveTo(this)
            seenUpdateCount = document?.core?.updateCount ?: 0
            findStart()
            measureAgain()
        }

    /**
     * The typefaces, sizes, weights, colors and spacing of the text.
     *
     * At first it sets nothing, and the view has the look that this class describes. A style that
     * equals the one before changes nothing. Another one keeps the line at the top of the screen in
     * its place. When both styles set the same colors and only their values differ, the view draws
     * the text on the screen again. Otherwise it lays the text out again, first what the screen
     * shows.
     *
     * @throws IllegalStateException The call runs on another thread than the main one.
     */
    public var style: MarkdownStyle = MarkdownStyle.DEFAULT
        get() {
            checkMainThread()
            return field
        }
        set(value) {
            checkMainThread()
            if (value == field) return
            field = value
            followStyle()
        }

    /**
     * Loads the images of the text, or `null` to show their alternative texts, as at first.
     *
     * Images load only while the view is in a window. A loader that equals the one before changes
     * nothing. With another one, the document sizes its images again and forgets which of them
     * failed.
     */
    public var imageLoader: MarkdownImageLoader? = null
        get() {
            checkMainThread()
            return field
        }
        set(value) {
            checkMainThread()
            if (value == field) return
            field = value
            documentImages.clear()
            if (document?.core?.setImageLoader(field) == true) onTextChanged()
            invalidate()
        }

    /**
     * Colors the blocks of code by their syntax, or `null` to show them in the color of the [style],
     * as at first.
     *
     * The colors come a moment after the code, because the highlighter runs on another thread. A
     * highlighter that equals the one before changes nothing. With another one, the code keeps its
     * colors until the new ones are there. The document keeps them for the next view that has an equal
     * highlighter.
     */
    public var codeHighlighter: MarkdownCodeHighlighter? = null
        get() {
            checkMainThread()
            return field
        }
        set(value) {
            checkMainThread()
            if (value == field) return
            field = value
            if (document?.core?.highlighting?.setHighlighter(field) == true) onTextChanged()
        }

    /**
     * Draws blocks of code in views of the app, or in the built-in blocks for an empty list, as at
     * first.
     *
     * The first renderer that [draws the language][MarkdownCodeBlockRenderer.drawsBlocks] of a block
     * gets it. A list that equals the one before changes nothing, so an app can set it each time it
     * binds a row of a list. A renderer that does not override `equals` has to be the same object
     * each time, or the view makes all of its views again.
     *
     * ```kotlin
     * markdownView.codeBlockRenderers = listOf(ChartRenderer, DiagramRenderer)
     * ```
     */
    public var codeBlockRenderers: List<MarkdownCodeBlockRenderer<*>> = emptyList()
        get() {
            checkMainThread()
            return field
        }
        set(value) {
            checkMainThread()
            if (value == field) return
            beforeLayoutChange()
            field = value.toList()
            codeViews.onRenderersChanged()
            if (document?.core?.setCodeBlockRenderers(field) == true) onTextChanged()
            invalidate()
        }

    /**
     * How the content that the text gains shows, which is at once at first.
     *
     * An app that shows a text while it arrives can let the new words fade in.
     *
     * ```kotlin
     * markdownView.contentTransition = MarkdownContentTransition.FADE_IN
     * ```
     */
    public var contentTransition: MarkdownContentTransition = MarkdownContentTransition.NONE
        get() {
            checkMainThread()
            return field
        }
        set(value) {
            checkMainThread()
            if (value == field) return
            field = value
            contentFades.isOn = value == MarkdownContentTransition.FADE_IN
            invalidate()
        }

    /**
     * How the view moves the scrolling view around it when texts change.
     *
     * With another value, the view keeps the place that the reader has now.
     */
    public var scrollAdjustment: MarkdownScrollAdjustment = MarkdownScrollAdjustment.AUTOMATIC
        get() {
            checkMainThread()
            return field
        }
        set(value) {
            checkMainThread()
            if (value == field) return
            leaveEndScrollers()
            field = value
            scrollAnchor.keepsReader = value != MarkdownScrollAdjustment.NEVER
            if (!scrollAnchor.keepsReader) {
                document?.earlierStart = null
                placeBeforeLayout = null
            }
            requestLayout()
        }

    /**
     * Loads the images again that failed, for example when the network is back.
     *
     * Those are the images for which [MarkdownImageTarget.showAlternativeText] was called and those
     * that Android could not draw. They get their boxes back first.
     */
    public fun retryFailedImages() {
        checkMainThread()
        documentImages.forgetFailures()
        document?.core?.retryImages()
        onTextChanged()
        invalidate()
    }

    /**
     * Sets what a tap on a link does, or `null` to let the view open every link.
     *
     * The call belongs on the main thread.
     */
    public fun setOnLinkClickListener(listener: OnLinkClickListener?) {
        checkMainThread()
        textTaps.linkListener = listener
    }

    /**
     * Opens the links that the listener of the app did not handle, or `null` to open them in the app
     * that the reader uses for them.
     *
     * It gets only addresses that the view would open, so none that is relative or that starts with
     * `file:` or `content:`.
     */
    @InternalMarkdownApi
    @get:JvmSynthetic
    @set:JvmSynthetic
    public var linkOpener: ((Uri) -> Unit)?
        get() = textTaps.linkOpener
        set(value) {
            checkMainThread()
            textTaps.linkOpener = value
        }

    /**
     * The scrolling layout around the view when that is no view itself, or `null` otherwise.
     *
     * The view keeps the text on the screen in its place with it, as with a view that scrolls.
     */
    @InternalMarkdownApi
    @get:JvmSynthetic
    @set:JvmSynthetic
    public var scrollingLayout: ScrollingLayout?
        get() = scrollAnchor.layout
        set(value) {
            checkMainThread()
            if (value === scrollAnchor.layout) return
            if (value?.id !== scrollAnchor.layoutId) leaveEndScrollers()
            scrollAnchor.reset()
            scrollAnchor.layout = value
            requestLayout()
        }

    /**
     * Scrolls a layout of Compose until the reader sees a frame of the view, or `null` for a view in
     * other views.
     *
     * The view asks the views around it first. Compose 1.12.1 hears that, but 1.7.0 does not
     * (2026-12-31).
     */
    @InternalMarkdownApi
    @get:JvmSynthetic
    @set:JvmSynthetic
    public var frameScroller: ((Rect) -> Unit)? = null
        set(value) {
            checkMainThread()
            field = value
        }

    /**
     * Sets what a tap on the box of a task does, or `null` for boxes that only show whether a task
     * is done.
     *
     * The area of a box that reacts ends where the text of the item starts, and it is at least 48 dp
     * wide. It cannot reach past the edge of the view, so it is narrower in a view without padding.
     * It is also at least 48 dp high where no text and no other box is closer.
     *
     * The call belongs on the main thread.
     */
    public fun setOnTaskClickListener(listener: OnTaskClickListener?) {
        checkMainThread()
        textTaps.taskListener = listener
        textNodes.onChanged()
    }

    /**
     * Sets what a tap on an image does, or `null` to do nothing, as at first.
     *
     * An image in a link opens the link instead. One that shows its alternative text is text and
     * does not react.
     *
     * The call belongs on the main thread.
     */
    public fun setOnImageClickListener(listener: OnImageClickListener?) {
        checkMainThread()
        textTaps.imageListener = listener
        textNodes.onChanged()
    }

    /**
     * Whether the reader can select text and copy the selection, which is `true` at first.
     *
     * The view then takes every touch on the text to wait for a long press, so a click listener on
     * a view around it does not run. With `false`, only touches on links, on the buttons above code
     * and on the images and the boxes of tasks that have a listener stay in the view. The buttons
     * copy code either way.
     */
    public var isTextSelectable: Boolean
        get() = textSelection.isEnabled
        set(value) {
            checkMainThread()
            textSelection.isEnabled = value
            textNodes.onChanged()
        }

    /** The selected text as Markdown, or `null` without a selection. */
    public val selectedMarkdown: String?
        get() {
            checkMainThread()
            return textSelection.text(CopyFormat.MARKDOWN)
        }

    /** The selected text as a copy without formatting has it, or `null` without a selection. */
    public val selectedText: String?
        get() {
            checkMainThread()
            return textSelection.text(CopyFormat.PLAIN_TEXT)
        }

    /** Returns whether the reader has selected text. */
    public fun hasSelection(): Boolean {
        checkMainThread()
        return textSelection.hasText
    }

    /** Ends the selection, or does nothing without one. */
    public fun clearSelection() {
        checkMainThread()
        if (textSelection.hasText) textSelection.clear()
    }

    /**
     * The entries that the app adds to the menu of selected text, which are none at first.
     *
     * They come after "Copy", "Share" and "Select all", in the toolbar of a selection and in the menu
     * of a right click. Choosing one ends the selection and runs the action with the text that was
     * selected. A selection without text, such as a thematic break alone, offers only "Select all".
     *
     * Below them are other apps that take selected text, such as a translator. Since Android 11, the
     * manifest of your app has to ask for them with a `<queries>` element for the action
     * `android.intent.action.PROCESS_TEXT` and the type `text/plain`. They and "Share" are left out for
     * more than 100,000 characters, because Android limits what one app can pass on to another.
     *
     * ```kotlin
     * val quote = MarkdownSelectionAction(context.getString(R.string.quote)) { selection ->
     *     notes.quote(selection.markdown)
     * }
     * markdownView.selectionActions = listOf(quote)
     * ```
     *
     * The view copies the list. An open menu runs the actions of the newest list, and it changes only
     * when a title does. Android then lays the toolbar out again, which closes the list of entries that
     * had no room in it.
     *
     * TalkBack cannot select text in the view. It offers the first 16 entries in its menu of actions
     * instead, for each part that has the actions "Copy" and "Share". The action then gets the text of
     * that part.
     */
    public var selectionActions: List<MarkdownSelectionAction>
        get() {
            checkMainThread()
            return textSelection.actions
        }
        set(value) {
            checkMainThread()
            textSelection.actions = value
            textNodes.onActionsChanged()
        }

    /**
     * Sets what changes the floating toolbar of a selection, or `null` for the usual commands.
     *
     * An app that only adds entries sets [selectionActions] instead. The callback can also remove
     * and reorder them, and it works as that of a `TextView`. When it gets the menu, the menu already
     * holds "Copy" with the id `android.R.id.copy`, "Share" with `android.R.id.shareText`, "Select all"
     * with `android.R.id.selectAll`, the entries of [selectionActions] and those of other apps. If the
     * callback handles an item, the view does nothing for it. Finishing the mode ends the selection.
     *
     * A selection with a mouse has no toolbar on Android 14 and later. A right click opens a menu
     * instead, to which an [OnCreateContextMenuListener][setOnCreateContextMenuListener] can add
     * commands.
     *
     * ```kotlin
     * markdownView.setCustomSelectionActionModeCallback(object : ActionMode.Callback {
     *     override fun onCreateActionMode(mode: ActionMode, menu: Menu): Boolean {
     *         menu.removeItem(android.R.id.selectAll)
     *         return true
     *     }
     *
     *     override fun onPrepareActionMode(mode: ActionMode, menu: Menu) = false
     *
     *     override fun onActionItemClicked(mode: ActionMode, item: MenuItem) = false
     *
     *     override fun onDestroyActionMode(mode: ActionMode) {}
     * })
     * ```
     */
    public fun setCustomSelectionActionModeCallback(callback: ActionMode.Callback?) {
        checkMainThread()
        textSelection.toolbar.callback = callback
    }

    /** Handles the taps on the links of a [MarkdownView]. */
    public fun interface OnLinkClickListener {
        /**
         * Runs on the main thread when the reader taps a link or opens it from its menu.
         *
         * The [uri] is what the text has, so it can be relative, such as `notes/today.md`, and a
         * text from someone else can hold any address.
         *
         * If the result is `false`, the view opens the address in the app that the reader uses for
         * it, such as the browser. It opens only what a web page could, so nothing happens for a
         * relative address and for one that starts with `file:` or `content:`. Nothing happens
         * either when no app on the device takes the address, or when it is too long for Android to
         * pass on.
         *
         * @return Whether the app handled the link.
         */
        public fun onLinkClick(view: MarkdownView, uri: Uri): Boolean
    }

    /**
     * Tells the listener of a context menu that the menu belongs to a link of a [MarkdownView].
     *
     * The view opens the menu for other places too, such as a right click on text, and the listener
     * then gets no info of this type.
     *
     * ```kotlin
     * markdownView.setOnCreateContextMenuListener { menu, _, info ->
     *     if (info !is MarkdownView.LinkContextMenuInfo) return@setOnCreateContextMenuListener
     *     menu.add("Save for later").setOnMenuItemClickListener {
     *         savedLinks.add(info.uri)
     *         true
     *     }
     * }
     * ```
     */
    public class LinkContextMenuInfo
    internal constructor(
        /**
         * The address of the link as the text has it, so it can be relative, and a text from someone
         * else can hold any address.
         */
        public val uri: Uri,
    ) : ContextMenu.ContextMenuInfo

    /**
     * Handles the taps on the images of a [MarkdownView] that are in no link.
     *
     * ```kotlin
     * markdownView.setOnImageClickListener { _, image ->
     *     startActivity(PhotoActivity.intent(this, image.source, image.alternativeText))
     * }
     * ```
     */
    public fun interface OnImageClickListener {
        /**
         * Runs on the main thread when the reader taps an image, also while its picture still loads.
         *
         * The [image] is the one that the finger landed on, also if the text changed before the
         * finger lifted. A text from someone else can hold any address.
         */
        public fun onImageClick(view: MarkdownView, image: MarkdownImage)
    }

    /**
     * Handles the taps on the boxes of the tasks in a [MarkdownView].
     *
     * The view does not change the box itself. It shows what the text says, so an app changes the
     * text.
     *
     * ```kotlin
     * markdownView.setOnTaskClickListener { _, task ->
     *     val wasFinished = document.isFinished
     *     document.text = task.toggleIn(document.text)
     *     if (wasFinished) document.finish()
     * }
     * ```
     */
    public fun interface OnTaskClickListener {
        /**
         * Runs on the main thread when the reader taps the box of a task or beside it.
         *
         * The [task] is the one that the finger landed on, also if the text grew before the finger
         * lifted. The call does not come if the text that was there at the touch changed in the
         * meantime. Only a `[ ]`, `[x]` or `[X]` after the task can have become another one of these.
         */
        public fun onTaskClick(view: MarkdownView, task: MarkdownTask)
    }

    /** Whether the reader selects text, has selected some, or hears a line of it. */
    internal val isTextHeld: Boolean
        get() = textSelection.isSelecting || textSelection.hasText || textNodes?.hasFocus == true

    /** Returns the top of the view in a scrolling view around it. */
    internal fun topIn(parent: ViewGroup): Int = scrollAnchor.topIn(parent)

    /** Returns how far the view is below where the reader reads from in its [scrollingLayout]. */
    internal fun topInLayout(): Int = scrollAnchor.topInLayout()

    /**
     * Returns what follows the end in the views around this one, or in its [scrollingLayout], or
     * nothing if the app does.
     */
    @OptIn(InternalMarkdownApi::class)
    private fun endScrollers(): Sequence<EndScroller> {
        if (scrollAdjustment != MarkdownScrollAdjustment.AUTOMATIC) return emptySequence()
        val layout = scrollAnchor.layout
        if (layout == null) return scrollAnchor.scrollingViews().map(EndScroller::sharedBy)
        val content = layout.content ?: return emptySequence()
        return sequenceOf(EndScroller.sharedBy(content, this))
    }

    /** Follows the end no longer in the views around this one, or in its [scrollingLayout]. */
    private fun leaveEndScrollers() {
        letContentGo()
        for (scroller in endScrollers()) scroller.leave(this)
    }

    /** Whether the reader follows the end, which counts more than the line at the top. */
    private val followsEnd: Boolean
        get() = endScrollers().any(EndScroller::followsEnd)

    private fun tell(event: ScrollEvent) {
        for (scroller in endScrollers()) scroller.handle(event)
    }

    /**
     * Tells what follows the end that the view shows another text in place of a document.
     *
     * A view in a layout of Compose also loses its text when that scrolls away. What follows the end
     * there finds out itself whether the app replaced the text.
     */
    private fun tellReplaced(document: MarkdownDocument) {
        for (scroller in endScrollers()) scroller.replace(document)
    }

    /** Lays out new text, on another thread unless nothing shows yet. */
    internal fun onTextChanged() {
        val document = document ?: return
        val core = document.core
        if (core.updateCount != seenUpdateCount) {
            seenUpdateCount = core.updateCount
            val isFinished = document.isFinished
            tell(if (isFinished) ScrollEvent.TEXT_FINISHED else ScrollEvent.TEXT_GREW)
        }
        if (!isAttachedToWindow) isMeasured = false
        if (!isAttachedToWindow || core.needsFirstLayout) requestLayout()
        onLayoutChanged()
    }

    /**
     * Tells the core what the reader sees now, before the text gets another height or other text.
     *
     * The view can have moved since it prepared the latest frame, because the app scrolled, or
     * because Compose moves its content only while the window draws. The core would otherwise keep a
     * line in its place that the reader has already left.
     *
     * A text that still has to get back to its line keeps the one that it has. A reader below the end
     * of a new, shorter text has no line until the view takes its height. They would otherwise count
     * as below all that follows.
     */
    internal fun beforeLayoutChange() {
        val document = document ?: return
        val core = document.core
        if (document.earlierStart != null || !isShown) return
        if (!scrollAnchor.isPlaced || contentWidth(width) <= 0) return
        if (!scrollAnchor.findVisiblePart(visible)) {
            hideText(core)
            return
        }
        val readerTop = scrollAnchor.readerTop(visible.top) - paddingTop
        val movedDown = scrollAnchor.move?.let { it > 0 } != false
        when {
            readerTop < textHeight && readerTop + scrollAnchor.shift >= core.height ->
                core.setVisibleArea(0, 0)
            movedDown && comesFromAbove(core) -> showNewEnd(core)
            else -> showVisiblePart(core)
        }
    }

    /**
     * Throws an [UnsupportedOperationException], because the view decides itself what it shows.
     *
     * A layout file that has another view inside the tag of this one ends up here too.
     */
    override fun addView(child: View?, index: Int, params: LayoutParams?) {
        throw UnsupportedOperationException(
            "A MarkdownView takes no other views, also not from its tag in a layout file."
        )
    }

    /** Throws an [UnsupportedOperationException], because the view takes no views from outside. */
    override fun removeView(view: View?) {
        throw UnsupportedOperationException("A MarkdownView has no views that an app can remove.")
    }

    /** Throws an [UnsupportedOperationException], because the view takes no views from outside. */
    override fun removeViewAt(index: Int) {
        throw UnsupportedOperationException("A MarkdownView has no views that an app can remove.")
    }

    /** Throws an [UnsupportedOperationException], because the view takes no views from outside. */
    override fun removeAllViews() {
        throw UnsupportedOperationException("A MarkdownView has no views that an app can remove.")
    }

    /** Adds a view of the app for a block of code, which [layoutCodeView] then gives its size. */
    internal fun addCodeView(child: View) {
        withoutLayout {
            addViewInLayout(child, -1, child.layoutParams ?: generateDefaultLayoutParams(), true)
        }
    }

    internal fun removeCodeView(child: View) = removeViewInLayout(child)

    /** Measures a view for a block of code at the width of the block and gives it its size. */
    internal fun layoutCodeView(child: View, width: Int) {
        val height = child.layoutParams.height
        val heightSpec =
            if (height >= 0) MeasureSpec.makeMeasureSpec(height, MeasureSpec.EXACTLY)
            else MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED)
        withoutLayout {
            child.measure(MeasureSpec.makeMeasureSpec(width, MeasureSpec.EXACTLY), heightSpec)
            val (right, bottom) = child.left + width to child.top + child.measuredHeight
            child.layout(child.left, child.top, right, bottom)
        }
    }

    /**
     * Runs some work on a view for a block of code that gets its layout right away.
     *
     * The view can ask for that layout in the meantime, for example once it is in the window. All
     * views around this one would then take another turn for nothing.
     */
    private inline fun withoutLayout(work: () -> Unit) {
        laysOutCodeView = true
        try {
            work()
        } finally {
            laysOutCodeView = false
        }
    }

    /** Asks for another layout, unless a view of the app only asks for the one that it just gets. */
    override fun requestLayout() {
        if (!laysOutCodeView) super.requestLayout()
    }

    /** Shows what changed in the layout of the document, in the next frame. */
    internal fun onLayoutChanged() {
        val core = document?.core ?: return
        followHeight(core)
        drawChanges(core)
        if (isAttachedToWindow && !core.needsFirstLayout) core.startJob()
    }

    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val width =
            if (MeasureSpec.getMode(widthMeasureSpec) == MeasureSpec.UNSPECIFIED) {
                resources.displayMetrics.widthPixels
            } else {
                MeasureSpec.getSize(widthMeasureSpec)
            }
        textWidth = contentWidth(width)
        val hasNewWidth = isAttachedToWindow && textWidth != laidOutWidth
        if (hasNewWidth && document?.earlierStart == null) {
            if (scrollAnchor.isInLayout) {
                if (!followsEnd) document?.noteStartInLayout()
            } else {
                placeBeforeLayout = scrollAnchor.scrollingParent()?.let(::readerPlace)
            }
        }
        document?.core?.let(codeViews::measureAgain)
        val isReturning = hasNewWidth && placeBeforeLayout != null
        textHeight = measureText(textWidth) - if (isReturning) 0 else scrollAnchor.onMeasure()
        textHeight = max(textHeight, heightToKeep())
        if (heightMeasureSpec != heightSpec) {
            heightSpec = heightMeasureSpec
            scrollAnchor.forgetHeight()
        }
        setMeasuredDimension(width, heightFor(textHeight))
    }

    /** Returns the height that the view gets for a text, within the limits of the app. */
    private fun heightFor(textHeight: Int): Int =
        resolveSize(
            max(textHeight + paddingTop + paddingBottom, suggestedMinimumHeight),
            heightSpec,
        )

    /** Gives the text the width of the view, which its parent can have measured at others too. */
    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        val document = document ?: return
        val core = document.core
        val width = contentWidth(right - left)
        if (width <= 0) return
        laidOutWidth = width
        if (isAttachedToWindow) {
            val revision = core.revision
            core.setWidth(width)
            val place = placeBeforeLayout
            if (core.revision != revision && scrollAnchor.isInLayout) scrollAnchor.forgetHeight()
            if (core.revision != revision && place != null) {
                scrollAnchor.dropShift()
                document.earlierStart = place.start
                document.wasAtEnd = false
            }
            if (document.earlierStart == null) placeBeforeLayout = null
        } else {
            measureText(width)
        }
        followReader(core)
        if (width != textWidth) {
            textWidth = width
            textHeight = core.height - scrollAnchor.heldHeight
        }
        scrollAnchor.finishMove()
        if (document.earlierStart != null) scrollAnchor.acceptEnd()
        codeViews.place(core)
    }

    /**
     * Returns the height that keeps the view in a list of Compose until that scrolls to the line of
     * the reader, or 0 once the view asked for that.
     */
    private fun heightToKeep(): Int {
        val document = document?.takeIf { it.earlierStart != null } ?: return 0
        return if (scrollAnchor.layoutId == null || framesToReader > 0) 0 else document.heightToKeep
    }

    /** Notes where the reader is in a layout of Compose, for the time after a new width. */
    private fun MarkdownDocument.noteStartInLayout() {
        earlierStart = scrollAnchor.startInLayout()
        heightToKeep = earlierStart?.let(scrollAnchor::heightToKeep) ?: 0
    }

    /**
     * Prepares the text on the screen for the frame that is about to be drawn.
     *
     * A hidden view does nothing here, because its parent can leave out its layout. The scrolling
     * views call listeners of the app, which can close the document. So do an image that starts to
     * load and the selection when it ends, and nothing uses the document after that.
     *
     * @return Whether the window draws the frame. It leaves out one frame when the end of the text
     *   shows and the view first needs another height for it.
     */
    internal fun prepareFrame(): Boolean {
        val isLeftOut = skipsFrame
        skipsFrame = false
        if (document == null || !isShown || !scrollAnchor.isPlaced || contentWidth(width) <= 0) {
            if (contentWidth(width) <= 0) contentFades.forget()
            textSelection.follow(null)
            return true
        }
        scrollAnchor.finishScroll()
        if (document == null || !isShown) return true
        if (isLeftOut) return false
        document?.let(::returnToEnds)
        for (scroller in endScrollers()) scroller.prepareFrame(this)
        val document = document ?: return true
        if (!isShown) return true
        scrollAnchor.findLayout()
        if (scrollAnchor.isInLayout && !returnInLayout()) return true
        document.earlierStart = null
        placeBeforeLayout = null
        val core = document.core
        val fits = layoutVisibleText(core)
        if (codeViews.showAhead(core, windowHeights())) followHeight(core)
        scrollAnchor.moveLayout()
        codeViews.place(core)
        drawChanges(core)
        followWindow(core)
        core.startJob()
        if (drawsText) {
            if (isHardwareAccelerated) contentFades.follow(core)
            documentImages.follow(core, windowHeights())
        }
        if (this.document === document) textSelection.follow(drawnHeights())
        keyboardFocus.followFrame()
        return fits || scrollAnchor.isInLayout || !SkippedFrames.skip(this)
    }

    /**
     * Draws the text.
     *
     * If the app limits the height, the text ends at the lower edge of the view. A layout of Compose
     * does not cut off what a view draws below that, so the view does it itself.
     */
    override fun onDraw(canvas: Canvas) {
        val document = document ?: return
        val core = document.core
        val width = contentWidth(width)
        if (width <= 0) return
        if (!isAttachedToWindow && codeViews.onNoWindow(core)) isMeasured = false
        val picture = if (canvas.isHardwareAccelerated) null else layoutPicture(core, canvas)
        val isNew = !isMeasured
        if (isNew) layoutVisibleText(core)
        if (!isAttachedToWindow && picture == null) codeViews.showIn(core, windowHeights())
        if (isNew || !isAttachedToWindow || picture != null) codeViews.place(core)
        val renderer = renderer()
        val save = canvas.save()
        if (height < core.height + paddingTop + paddingBottom) {
            canvas.clipRect(scrollX, scrollY, scrollX + this.width, scrollY + height)
        }
        canvas.translate(paddingLeft.toFloat(), textTop.toFloat())
        val stretch = if (picture == null && cardScroll.hasMoved) cardScroll.stretch else null
        fades = null
        val hasHighlight =
            textSelection.hasHighlight || keyboardFocus.hasHighlight || textTaps.hasHighlight
        val drawHighlight = { target: Canvas ->
            textSelection.draw(target)
            keyboardFocus.draw(picture ?: renderer.recorded, target)
            textTaps.draw(picture ?: renderer.recorded, target)
        }.takeIf { hasHighlight }
        val images = documentImages.byCard(core)
        val drawImages = { card: DocumentPlaces.Card?, target: Canvas ->
            for (image in images[card?.id].orEmpty()) {
                val place = image.place
                val mark = textTaps.markOf(place, card) ?: keyboardFocus.markOf(place, card)
                image.draw(target, mark, fades?.opacityOf(place.id) ?: 1f)
            }
        }
        if (picture != null) {
            val offsets = document.cardOffsets
            renderer.drawGlyphs(core, offsets, picture, canvas, drawHighlight, drawImages)
            cardScroll.endStretch()
        } else {
            renderer.follow(windowHeights(), core.height)
            val offsets = document.cardOffsets
            fades = contentFades.frame(core, renderer.recorded)
            val isUnfinished =
                renderer.draw(
                    core,
                    offsets,
                    stretch,
                    fades,
                    width,
                    canvas,
                    drawHighlight,
                    drawImages,
                )
            if (isUnfinished) postInvalidateOnAnimation()
            if (renderer.lacksFormulas) MathFont.openGlyphs(::invalidate)
            cardScroll.drawBar(offsets, core.height, canvas)
        }
        textTaps.codeButtons.draw(picture ?: renderer.recorded, renderer.player, fades, canvas)
        drawImages(null, canvas)
        canvas.restoreToCount(save)
    }

    /**
     * Draws the views of the app for blocks of code.
     *
     * They end at the lower edge of the view like the text, if the app limits its height.
     */
    override fun dispatchDraw(canvas: Canvas) {
        val textHeight = document?.core?.height ?: 0
        val save = canvas.save()
        if (childCount > 0 && height < textHeight + paddingTop + paddingBottom) {
            canvas.clipRect(scrollX, scrollY, scrollX + width, scrollY + height)
        }
        super.dispatchDraw(canvas)
        canvas.restoreToCount(save)
    }

    /** Lets a view of the app for a block of code fade in with the text around it. */
    override fun drawChild(canvas: Canvas, child: View, drawingTime: Long): Boolean {
        val opacity = codeViews.blockOf(child)?.let { fades?.opacityOfCard(it) } ?: 1f
        val save = canvas.save()
        if (opacity < 1f) {
            val (left, top) = child.left.toFloat() to child.top.toFloat()
            val (right, bottom) = child.right.toFloat() to child.bottom.toFloat()
            canvas.saveLayerAlpha(left, top, right, bottom, (opacity * 255).roundToInt())
        }
        val isMoving = super.drawChild(canvas, child, drawingTime)
        canvas.restoreToCount(save)
        return isMoving
    }

    /**
     * Saves the state of this view alone.
     *
     * The views for blocks of code can all have the same ids, and another one can show a block when
     * the state comes back.
     */
    override fun dispatchSaveInstanceState(container: SparseArray<Parcelable>) {
        dispatchFreezeSelfOnly(container)
    }

    override fun dispatchRestoreInstanceState(container: SparseArray<Parcelable>) {
        dispatchThawSelfOnly(container)
    }

    /** Lets a view for a block of code show at once that a finger is on it. */
    override fun shouldDelayChildPressedState(): Boolean = false

    /**
     * Holds the content while a finger is on the view.
     *
     * Android tells a view that does not take a touch nothing about its end.
     */
    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
        val isTaken = super.dispatchTouchEvent(event)
        when (event.actionMasked) {
            MotionEvent.ACTION_DOWN ->
                if (isTaken) {
                    letContentGo()
                    heldScrollers = endScrollers().toList()
                    for (scroller in heldScrollers) scroller.handle(ScrollEvent.TOUCHED)
                }
            MotionEvent.ACTION_UP, MotionEvent.ACTION_CANCEL -> letContentGo()
        }
        return isTaken
    }

    private fun letContentGo() {
        val scrollers = heldScrollers
        heldScrollers = emptyList()
        for (scroller in scrollers) scroller.handle(ScrollEvent.LET_GO)
    }

    /**
     * Passes a touch on to the card, the link, the image or the task under it and to what the app
     * wants from a tap on the view.
     *
     * A touch that moves on a card or stops one is no tap, so it ends for the app. So does a tap on
     * a link, an image or a task, and a touch that moves away from one. A long press there still
     * reaches the app. A touch that selects text goes to nobody else, apart from the clicks of a
     * double tap.
     */
    override fun onTouchEvent(event: MotionEvent): Boolean {
        val isSelecting = textSelection.hasTouch
        val isMouseDrag =
            textSelection.waitsForMouse && event.actionMasked == MotionEvent.ACTION_MOVE
        val isOnCard = !isSelecting && !isMouseDrag && cardScroll.onTouchEvent(event)
        val isTextTap = !isSelecting && textTaps.onTouchEvent(event, cardScroll.canBeTap)
        val isOnTarget = textTaps.isPressed
        val link = textTaps.pressedLink ?: textTaps.rightClickedLink(event)
        if (textSelection.onTouchEvent(event, cardScroll.canBeTap, isOnTarget, link)) return true
        if (cardScroll.canBeTap && textTaps.canBeClick && !isTextTap) {
            val isTaken = isOnCard || textTaps.isPressed || textSelection.waitsForTouch
            return super.onTouchEvent(event) || isTaken
        }
        val cancellation = MotionEvent.obtain(event).apply { action = MotionEvent.ACTION_CANCEL }
        super.onTouchEvent(cancellation)
        cancellation.recycle()
        if (isTextTap) textTaps.tap()
        return true
    }

    /**
     * Runs the long press of the app, after which lifting the finger is no tap on a link.
     *
     * The reader selects text only if the app does nothing.
     */
    override fun performLongClick(): Boolean =
        super.performLongClick().also {
            textSelection.onLongClick(it)
            if (it) textTaps.cancel()
        }

    /** Runs the right click of the app, which ends a touch on a link as a long press does. */
    override fun performContextClick(): Boolean =
        super.performContextClick().also { if (it) textTaps.cancel() }

    /** Ends a touch on a link and the like when the app disables the view or opens a screen. */
    override fun onCancelPendingInputEvents() {
        super.onCancelPendingInputEvents()
        textTaps.cancel()
        textSelection.forgetTouch()
    }

    /** Leaves the rest of a touch to the selection, and nothing of it to anybody else. */
    internal fun takeTouch() {
        cardScroll.stop()
        textTaps.leave()
        val time = SystemClock.uptimeMillis()
        val cancellation = MotionEvent.obtain(time, time, MotionEvent.ACTION_CANCEL, 0f, 0f, 0)
        super.onTouchEvent(cancellation)
        cancellation.recycle()
        parent?.requestDisallowInterceptTouchEvent(true)
    }

    /** Returns the closest view around this one that scrolls it up and down. */
    internal fun scrollingParent(): ViewGroup? = scrollAnchor.scrollingParent()

    /**
     * Gives the focus of a keyboard to a link or something else that reacts to a tap, and ends the
     * selection when another view gets the focus.
     *
     * The default highlight of Android would cover the whole text, so the view leaves it out unless
     * the app made the view itself clickable. A `ListView` takes the focus from its rows for a moment
     * while it lays them out.
     */
    override fun onFocusChanged(
        gainFocus: Boolean,
        direction: Int,
        previouslyFocusedRect: Rect?,
    ) {
        val showsHighlight = defaultFocusHighlightEnabled
        defaultFocusHighlightEnabled = showsHighlight && isClickable
        super.onFocusChanged(gainFocus, direction, previouslyFocusedRect)
        defaultFocusHighlightEnabled = showsHighlight
        keyboardFocus.onFocusChanged(gainFocus, direction)
        if (!gainFocus && !isTemporarilyDetached) textSelection.clear()
    }

    /** Ends the selection if a `ListView` did not give the focus back after its layout. */
    override fun onFinishTemporaryDetach() {
        super.onFinishTemporaryDetach()
        if (isFocused) return
        keyboardFocus.leave()
        textSelection.clear()
    }

    /** The views of the app for blocks of code. */
    private val children: Sequence<View>
        get() = (0 until childCount).asSequence().map(::getChildAt)

    /**
     * Returns whether the view can take the focus of a keyboard, for which its text needs a link or
     * something else that reacts to a tap, or a view of the app that takes it.
     */
    override fun hasFocusable(): Boolean =
        children.any(View::hasFocusable) ||
            isEnabled && super.hasFocusable() && keyboardFocus.canTakeFocus(FOCUS_FORWARD)

    /**
     * Returns whether the view takes the focus as a whole or a view of the app in it does.
     *
     * A `ListView` leaves out the clicks on a row that holds such a view. It counts a view that is
     * only [isFocusable] as one, although a tap never gives this view the focus.
     */
    override fun hasExplicitFocusable(): Boolean =
        children.any(View::hasExplicitFocusable) ||
            isEnabled && super.hasExplicitFocusable() && (isFocusableInTouchMode || isClickable)

    /**
     * Offers the view to a keyboard unless its text has nothing in this direction to go to.
     *
     * A view that has the focus is always there, because the next view is the one after it.
     *
     * The views of the app are left out, because this one gives them the focus in the order of the
     * text. They are there while one of them has the focus, and for a finger, which gives a field the
     * focus and never this view. While one of them gets a key, only that one and this view are there.
     */
    override fun addFocusables(views: ArrayList<View>?, direction: Int, focusableMode: Int) {
        fun add(child: View) = child.addFocusables(views, direction, focusableMode)
        if (views != null && keyboardFocus.addOffered(views, direction, ::add)) return
        if (focusedChild != null || isInTouchMode) children.sortedBy(View::getTop).forEach(::add)
        if (focusedChild != null || !isFocused && !keyboardFocus.canTakeFocus(direction)) return
        val descendants = descendantFocusability
        descendantFocusability = FOCUS_BLOCK_DESCENDANTS
        super.addFocusables(views, direction, focusableMode)
        descendantFocusability = descendants
    }

    /**
     * Takes the focus if the text has something in this direction to go to.
     *
     * The views around this one must not scroll to its top now, because the text brings the link
     * with the focus into sight itself. A `ScrollView` respects the wish of the view, but a
     * `RecyclerView` starts to scroll and has to stop before its first frame.
     */
    override fun requestFocus(direction: Int, previouslyFocusedRect: Rect?): Boolean {
        if (keyboardFocus.takeOffered(direction)) return true
        if (!keyboardFocus.canTakeFocus(direction)) return false
        if (keyboardFocus.focusCodeView(direction, previouslyFocusedRect)) return true
        if (isClickable && !textSelection.isShown) {
            return super.requestFocus(direction, previouslyFocusedRect)
        }
        val reveals = revealOnFocusHint
        revealOnFocusHint = false
        val isFocused = super.requestFocus(direction, previouslyFocusedRect)
        revealOnFocusHint = reveals
        if (isFocused) stopScrolling()
        return isFocused
    }

    /** Tells where the link with the focus is, from which Android looks for the next view. */
    override fun getFocusedRect(frame: Rect) {
        super.getFocusedRect(frame)
        val link = keyboardFocus.offeredFrame() ?: keyboardFocus.frame() ?: return
        frame.set(link)
        frame.offset(scrollX, scrollY)
    }

    /** Adds the entries for a link, or "Copy" and "Select all" after a right click on other text. */
    override fun onCreateContextMenu(menu: ContextMenu) {
        super.onCreateContextMenu(menu)
        if (!linkMenu.addTo(menu)) textSelection.onCreateContextMenu(menu)
    }

    /** Returns a [LinkContextMenuInfo] for the menu of a link. */
    override fun getContextMenuInfo(): ContextMenu.ContextMenuInfo? = linkMenu.info

    /** Opens the menu of a link as a dialog, and any other at a point of the view. */
    override fun showContextMenu(x: Float, y: Float): Boolean =
        if (linkMenu.info != null) showContextMenu() else super.showContextMenu(x, y)

    /** Moves the focus on from a view of the app for a block of code to what follows in the text. */
    override fun dispatchKeyEvent(event: KeyEvent): Boolean =
        keyboardFocus.offerNext(event) { super.dispatchKeyEvent(event) } ||
            keyboardFocus.onKeyInCodeView(event)

    /** Copies the selected text with the Copy key, and goes through the links with a keyboard. */
    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean =
        textSelection.onKeyDown(keyCode, event) || keyboardFocus.onKeyDown(keyCode, event) ||
            super.onKeyDown(keyCode, event)

    /** Opens the menu of the link with the focus. */
    override fun onKeyLongPress(keyCode: Int, event: KeyEvent): Boolean =
        keyboardFocus.onKeyLongPress(keyCode) || super.onKeyLongPress(keyCode, event)

    /** Opens the link with the focus, or does what else a tap there does. */
    override fun onKeyUp(keyCode: Int, event: KeyEvent): Boolean =
        keyboardFocus.onKeyUp(keyCode, event) || super.onKeyUp(keyCode, event)

    /** Copies the selected text with Ctrl+C, and selects all of it with Ctrl+A. */
    override fun onKeyShortcut(keyCode: Int, event: KeyEvent): Boolean =
        textSelection.onKeyShortcut(keyCode, event) || super.onKeyShortcut(keyCode, event)

    /** Ends the selection with the back key or Escape, before the app sees it. */
    override fun onKeyPreIme(keyCode: Int, event: KeyEvent): Boolean =
        textSelection.onKeyPreIme(keyCode, event) || super.onKeyPreIme(keyCode, event)

    /**
     * Shows a hand while a mouse is over a link or the like that reacts, and a bar over other text.
     *
     * A view for a block of code has an icon of its own.
     */
    override fun onResolvePointerIcon(event: MotionEvent, pointerIndex: Int): PointerIcon? {
        val (x, y) = event.getX(pointerIndex) to event.getY(pointerIndex)
        val type =
            when {
                codeViews.isAt(x, y) -> return super.onResolvePointerIcon(event, pointerIndex)
                textTaps.reactsAt(x, y) -> PointerIcon.TYPE_HAND
                textSelection.canSelect -> PointerIcon.TYPE_TEXT
                else -> return super.onResolvePointerIcon(event, pointerIndex)
            }
        return PointerIcon.getSystemIcon(context, type)
    }

    /** Scrolls the card under the wheel of a mouse, and leaves other turns of it to the parents. */
    override fun onGenericMotionEvent(event: MotionEvent): Boolean =
        cardScroll.onWheel(event) || super.onGenericMotionEvent(event)

    /** Tells a screen reader which text a finger is on that explores the screen. */
    override fun onHoverEvent(event: MotionEvent): Boolean =
        textNodes.onHoverEvent(event) || super.onHoverEvent(event)

    /**
     * Returns the name of a plain view, because a screen reader finds the text in the view and no
     * other views.
     */
    override fun getAccessibilityClassName(): CharSequence = View::class.java.name

    /** Returns what tells a screen reader about the text, unless the app has a delegate for that. */
    override fun getAccessibilityNodeProvider(): AccessibilityNodeProvider? =
        super.getAccessibilityNodeProvider() ?: textNodes

    /** Moves the card that a fling scrolls, because the view itself never scrolls. */
    override fun computeScroll() {
        cardScroll.continueFling()
    }

    /** Stops the animations of images while the reader cannot see the view. */
    override fun onVisibilityAggregated(isVisible: Boolean) {
        super.onVisibilityAggregated(isVisible)
        documentImages.isVisible = isVisible
        if (!isVisible) contentFades.forget()
    }

    /** Whether the view shows its text, which takes room beside the padding. */
    internal val drawsText: Boolean
        get() = contentWidth(width) > 0

    /** The cards of the tables, the code and the wide formulas on the screen. */
    internal val cards: List<DocumentPlaces.Card>
        get() {
            val core = document?.core?.takeIf { drawsText } ?: return emptyList()
            val window = windowHeights()
            return core.places(window.top, window.bottom).cards
        }

    /** The images on the screen and near it that have a box, as the latest frame placed them. */
    internal val images: List<PlacedImage>
        get() = documentImages.places

    /**
     * Returns where the reader sees an image, in pixels from the top left corner of the text, or
     * `null` while its card hides it.
     *
     * @param card The card of the image, or `null` for one that lies on none.
     */
    internal fun shownFrame(image: PlacedImage, card: DocumentPlaces.Card?): Rect? {
        if (image.card == null) return image.frame
        if (card == null) return null
        val frame = Rect(image.frame).apply { offset(-offset(card), 0) }
        return frame.takeIf { it.intersect(Rect().also(card.frame::roundOut)) }
    }

    /** Returns the card at a place in the view, or `null` when there is none. */
    internal fun cardAt(x: Float, y: Float): DocumentPlaces.Card? =
        cards.find { it.frame.contains(textX(x), textY(y)) }

    /** Returns the distance of a place in the view from the left edge of the text. */
    internal fun textX(x: Float): Float = x + scrollX - paddingLeft

    /** Returns the distance of a place in the view from the top of the text. */
    internal fun textY(y: Float): Float = y + scrollY - textTop

    /** Returns the place in the view of a distance from the left edge of the text. */
    internal fun viewX(textX: Int): Int = textX - scrollX + paddingLeft

    /** Returns the place in the view of a distance from the top of the text. */
    internal fun viewY(textY: Int): Int = textY - scrollY + textTop

    /** Returns the cards in some heights that are not at their start, as the core reads them. */
    internal fun scrolledCards(heights: Heights): ByteArray {
        val core = document?.core?.takeIf { drawsText } ?: return ByteArray(0)
        val cards = core.places(heights.top, heights.bottom).cards
        return scrolledCards(cards.map { it.id to offset(it) })
    }

    /** Returns the cards on the screen that are not at their start, as the core reads them. */
    internal fun scrolledCards(): ByteArray = scrolledCards(windowHeights())

    /** Returns how far the content of a card moved to the left. */
    internal fun offset(card: DocumentPlaces.Card): Int = document?.cardOffsets?.get(card) ?: 0

    /** Returns how far the content of a card can move to the left, or to the right below zero. */
    internal fun offsets(card: DocumentPlaces.Card): IntRange =
        document?.cardOffsets?.range(card) ?: card.offsets

    /**
     * Stops the cards, forgets what a finger pressed and lets the pictures tell their sizes again,
     * because another text takes the place of this one.
     */
    internal fun startOver() {
        document?.let(::tellReplaced)
        cardScroll.reset()
        textTaps.startOver()
        textSelection.leave()
        textNodes.startOver()
        documentImages.startOver()
    }

    /** Moves the content of a card in the next frame. */
    internal fun scroll(card: DocumentPlaces.Card, offset: Int) {
        document?.cardOffsets?.set(card, offset)
        textNodes.onChanged()
        invalidate()
    }

    /** Reads the settings again if they changed while the view was in no window. */
    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        viewTreeObserver.addOnGlobalLayoutListener(afterLayout)
        viewTreeObserver.addOnPreDrawListener(beforeDrawing)
        findStart()
        if (document?.core?.let(codeViews::onWindow) == true) onTextChanged()
        contrast.follow(true)
        if (resources.configuration.diff(settings) != 0) readSettings()
    }

    /**
     * Forgets the drawing and an estimated height, because a view without a window has the height of
     * its text.
     *
     * When the system replaces the activity, the document takes the place of the reader along. So it
     * does when a list at another width has no room for the view, because the rows below it came
     * first. The list brings the view back once it moves to the line of the reader.
     */
    override fun onDetachedFromWindow() {
        viewTreeObserver.removeOnGlobalLayoutListener(afterLayout)
        viewTreeObserver.removeOnPreDrawListener(beforeDrawing)
        contrast.follow(false)
        textTaps.cancel()
        textSelection.clear()
        document?.apply {
            followedEnds =
                if (isActivityReplaced()) endScrollers().map { it.followsEnd }.toList() else emptyList()
            if (!isActivityReplaced()) {
                val isPushedOut = isInLayout && scrollAnchor.hasNewListWidth
                earlierStart = if (isPushedOut) scrollAnchor.latestStart() else null
                wasAtEnd = false
            } else if (earlierStart == null && scrollAnchor.isInLayout) {
                if (!followsEnd) noteStartInLayout()
                wasAtEnd = false
            } else if (earlierStart == null) {
                val place = scrollAnchor.scrollingParent()?.let(::readerPlace)
                earlierStart = place?.start
                wasAtEnd = place?.rows?.wasAtEnd == true
            }
        }
        placeBeforeLayout = null
        scrollAnchor.reset()
        scrollAnchor.forgetReader()
        letContentGo()
        frameRate.follow(Motion.GLIDE, isMoving = false)
        documentImages.clear()
        contentFades.forget()
        textNodes.onDetachedFromWindow()
        keyboardFocus.leave()
        renderer = null
        isMeasured = false
        forceLayout()
        super.onDetachedFromWindow()
    }

    /** Turns the rows above code around when the layout goes from right to left. */
    override fun onRtlPropertiesChanged(layoutDirection: Int) {
        super.onRtlPropertiesChanged(layoutDirection)
        if (sizes.isRightToLeft != (layoutDirection == LAYOUT_DIRECTION_RTL)) followStyle()
    }

    override fun onConfigurationChanged(newConfig: Configuration?) {
        super.onConfigurationChanged(newConfig)
        readSettings()
    }

    /** Lets the text follow its images. */
    private inner class ImageEvents : LoadedImage.Events {
        override fun onChanged() = invalidate()

        override fun onPicture(id: PlacedImage.Id, size: Size, room: Size): Boolean {
            val needsLayout = document?.core?.imageLoaded(id, size, room) == true
            if (needsLayout) onTextChanged()
            return needsLayout
        }

        override fun onFailed(image: MarkdownImage) {
            document?.core?.imageFailed(image.source)
            onTextChanged()
        }
    }

    private fun readSettings() {
        if (resources.configuration.locales != settings.locales) fonts = null
        settings = Configuration(resources.configuration)
        followStyle()
    }

    /** Shows the document in the colors of now, and lays it out again when its sizes changed. */
    private fun followStyle() {
        val shown = sizes
        val isRightToLeft = layoutDirection == LAYOUT_DIRECTION_RTL
        sizes = DocumentStyle(resources, style, isRightToLeft)
        if (fonts != null && sizes.numbers.contentEquals(shown.numbers)) {
            renderer = null
            invalidate()
        } else {
            if (fonts?.isFull == true || fonts?.shared !== sizes.fonts) fonts = null
            measureAgain()
        }
    }

    /**
     * Forgets what a reader saw of the document in another view or window.
     *
     * The exception is a view that takes the place of one in an activity that the system replaced.
     * A scrolling view that already has other content to scroll keeps its place, though. So does a
     * list that brings in the row of the text later.
     */
    private fun findStart() {
        scrollAnchor.reset()
        placeBeforeLayout = null
        val document = document ?: return
        if (isAttachedToWindow && scrollAnchor.layoutId == null) returnToEnds(document)
        val isElsewhere = !scrollAnchor.keepsReader || isAttachedToWindow && comesLater()
        if (document.earlierStart != null && isElsewhere) document.earlierStart = null
        if (document.earlierStart != null) return
        document.core.setVisibleArea(0, 0)
        document.core.takeShift()
    }

    /**
     * Takes the reader to the ends that they followed in the activity that this one replaces.
     *
     * A layout of Compose is not known before it gave the text a place, so the first frame does this.
     */
    private fun returnToEnds(document: MarkdownDocument) {
        if (document.followedEnds.isEmpty()) return
        for ((scroller, isFollowed) in endScrollers().zip(document.followedEnds.asSequence())) {
            if (isFollowed) scroller.returnToEnd()
        }
        document.followedEnds = emptyList()
    }

    /**
     * Returns whether the reader already read other content when the view came into its window.
     *
     * A list brings back its rows in its first layout, before it knows whether it can scroll. Later
     * rows come in because the reader or the app scrolls. The exception is a list that moves to
     * bring back a line, and then another text still waits for its place.
     */
    private fun comesLater(): Boolean {
        if (scrollAnchor.layoutId != null) {
            return scrollAnchor.hasEarlierContent &&
                viewsInLayout().none { it.document?.earlierStart != null }
        }
        if (scrollAnchor.scrollView() != null) return true
        val list = scrollAnchor.container() ?: return false
        if (list is FrameLayout || !list.isLaidOut) return false
        return markdownViews(list).none { it !== this && it.document?.earlierStart != null }
    }

    /** Returns whether the system replaces the activity of the view, as after a turn. */
    private fun isActivityReplaced(): Boolean =
        context.activity()?.isChangingConfigurations == true

    /** Starts over with another document or in another look. */
    private fun measureAgain() {
        renderer = null
        isMeasured = false
        shownRevision = -1
        requestLayout()
        invalidate()
    }

    /**
     * Returns the height of the text at a width.
     *
     * A view in a window lays out only what its first frame has time for. A view without one has no
     * later frames, so it lays out the whole text.
     *
     * At a new width, a text above the reader moves inside its view by the height that it gains, as
     * [ScrollAnchor] explains. The core tells this distance only once the text has the width. Until
     * then the text keeps its height, so that it does not push away what the reader sees.
     */
    private fun measureText(width: Int): Int {
        val core = document?.core ?: return 0
        if (width <= 0) return 0
        fun measure() = FirstLayoutTime.use { core.measure(fonts(), sizes, width, it) }
        fun layout() = core.layout(fonts(), sizes, width)
        val height =
            if (isAttachedToWindow) {
                val height = measure()
                if (showsCodeViews(core)) measure() else height
            } else {
                codeViews.onNoWindow(core)
                core.readNow()
                val height = layout()
                if (codeViews.measureAll(core)) layout() else height
            }
        isMeasured = true
        followReader(core)
        return if (core.readerTop < core.height) height else core.height
    }

    /**
     * Moves the scrolling view to where the reader reads on, after a layout.
     *
     * This happens before any view in the window prepares the frame, because each of them lays out
     * what shows of it then. The first view that has a reason moves the scrolling view for all texts
     * in it, because each of them pushes those below it.
     *
     * After a turn or at another width, a list that starts at its end can bring back only its lowest
     * rows. A text above them comes in once the list moves, and then decides in their place.
     *
     * A layout of Compose cannot move before the frame, so [returnInLayout] does this there.
     */
    private fun finishLayout() {
        if (scrollAnchor.layoutId != null && document?.earlierStart != null) return
        if (!scrollAnchor.hasNewHeight && document?.earlierStart == null) {
            scrollAnchor.finishLayout()
            return
        }
        val parent = scrollAnchor.scrollingParent()
        val views = parent?.let(::viewsScrolledBy) ?: listOf(this)
        for (view in views) view.checkPlace(parent)
        ScrollAnchor.takeHeights(parent, views.map { it.scrollAnchor })
        val waiting = views.filter { it.document?.earlierStart != null }
        val topmost =
            waiting
                .filter { it.isShown && it.contentWidth(it.width) > 0 }
                .minByOrNull { it.document?.earlierStart!! } ?: return
        for (other in waiting) if (other !== topmost) other.document?.earlierStart = null
        val isAtEnd = parent != null && !ScrollAnchor.canScroll(parent, 1)
        if (isAtEnd && topmost.document?.wasAtEnd == true) {
            topmost.document?.earlierStart = null
            return
        }
        val start = topmost.document?.earlierStart ?: return
        val others = views.filter { it !== topmost }
        val (above, below) = others.partition { it.scrollAnchor.isAbove(topmost.scrollAnchor) }
        val isThere = topmost.returnToReader()
        val upper = parent?.let { waitingAbove(it, start) }
        if (upper != null) {
            topmost.document?.earlierStart = null
            upper.finishLayout()
            return
        }
        if (!isThere) {
            if (parent != null && !ScrollAnchor.canScroll(parent, 1)) {
                for (view in below) view.layoutStart()
            }
            if (SkippedFrames.skip(this)) {
                for (view in views) view.skipsFrame = true
                return
            }
        }
        for (view in above) view.layoutEnd()
    }

    /**
     * Returns a text whose line the reader saw above one that started at a height, or `null` if the
     * list did not bring it back. Those below no longer decide.
     */
    private fun waitingAbove(parent: ViewGroup, start: Int): MarkdownView? {
        val waiting = viewsScrolledBy(parent).filter { it.document?.earlierStart != null }
        for (view in waiting) {
            val document = view.document ?: continue
            if (document.earlierStart!! > start) document.earlierStart = null
        }
        return waiting.find { view -> view.document?.earlierStart?.let { it < start } == true }
    }

    /**
     * Returns where the reader is in a scrolling view, or `null` when they do not need the text to
     * find the same line at another width.
     *
     * A text that ends above the reader does not count, although the padding below it can show.
     */
    private fun readerPlace(parent: ViewGroup): ReaderPlace? {
        val core = document?.core?.takeIf { scrollAnchor.keepsReader } ?: return null
        val start = scrollAnchor.startIn(parent) ?: return null
        val rows = scrollAnchor.rowsIn(parent)
        if (scrollAnchor.hasMoved && getLocalVisibleRect(visible)) noteReader(core)
        return if (core.readerTop < core.height) ReaderPlace(parent, start, rows) else null
    }

    /** Forgets the place of the reader when the layout showed that it no longer counts. */
    private fun checkPlace(parent: ViewGroup?) {
        val isIn = placeBeforeLayout?.isIn(parent) != false
        placeBeforeLayout = null
        if (!isIn) document?.earlierStart = null
    }

    /**
     * Lays out what the screen shows of a text above the one that the reader reads.
     *
     * Only its last lines can show, and they stay at the end of the view when they get their exact
     * heights.
     */
    private fun layoutEnd() {
        val core = document?.core ?: return
        if (!isShown || !getLocalVisibleRect(visible)) return
        measureNewDocument(core)
        core.setVisibleArea(visible.top - textTop, visible.height(), core.height)
        layoutVisible(core)
        followHeight(core)
    }

    /**
     * Lays out the start of a text below the one that the reader reads.
     *
     * The scrolling view goes no farther than the heights of the texts allow, and an estimated one
     * can be too low.
     */
    private fun layoutStart() {
        val core = document?.core ?: return
        if (!isShown || contentWidth(width) <= 0) return
        measureNewDocument(core)
        core.setVisibleArea(0, rootView.height)
        layoutVisible(core)
        followHeight(core)
    }

    /**
     * Scrolls to the line that the reader saw before the text got another width.
     *
     * The distance counts from where the scrolling view is now. It can have come to its new end, and
     * after a turn, Android can have put it back to the offset that it had at the earlier width.
     *
     * A line near the end can need more text below it first. The next layout then tries again,
     * unless the app scrolls before that.
     *
     * Of several texts in one scrolling view, only the topmost one that the reader saw does this.
     * The heights of all of them can change, so they cannot all come back to their places.
     *
     * @return Whether the line is at its place.
     */
    private fun returnToReader(): Boolean {
        val document = document ?: return true
        val start = document.earlierStart ?: return true
        val core = document.core
        measureNewDocument(core)
        core.setVisibleArea(core.readerTop, rootView.height)
        layoutVisible(core)
        followHeight(core)
        val height = if (start <= 0) core.readerTop + textTop else -start
        val list = scrollAnchor.scrollingParent()?.takeIf { it !is FrameLayout }
        var growth = 0
        var isThere = false
        for (pass in 1..MOST_LIST_PASSES) {
            val next = list?.let(::growthOfRows) ?: 0
            if (pass > 1 && next == growth) break
            growth = next
            val room = max((list?.height ?: 0) + height - 1, 0)
            isThere = scrollAnchor.scrollTo(height - growth.coerceIn(0, room))
        }
        if (isThere && growth == 0) {
            document.earlierStart = null
            return true
        }
        placeBeforeLayout =
            scrollAnchor.scrollingParent()?.let { ReaderPlace(it, start, ListRows.of(it)) }
        return false
    }

    /**
     * Asks a layout of Compose to scroll to the line that the reader saw at the earlier width.
     *
     * Compose lays out while it draws the frame, so only the next frame shows whether the line is at
     * its place. Until then the core keeps the character that the reader read from, because the
     * next turn starts from it. The text gets its exact heights around that line first, and the
     * frame is therefore right unless the layout ends before it.
     *
     * The topmost text that the reader saw decides, as in [finishLayout]. If the app or the reader
     * scrolls before the line is there, the text stays where they went.
     *
     * The layout can be at its end until it gets to the line. This reader does not follow the end,
     * because only the line of such a reader is noted, so that does not count.
     *
     * @return Whether the text shows from its place now.
     */
    private fun returnInLayout(): Boolean {
        val document = document ?: return true
        val start = document.earlierStart ?: return true
        val waiting =
            (viewsInLayout() + this).filter {
                it.document?.earlierStart != null && it.isShown && it.scrollAnchor.isPlaced
            }
        val topmost = waiting.minBy { it.document?.earlierStart!! }
        for (other in waiting) if (other !== topmost) other.document?.earlierStart = null
        if (topmost !== this) return true
        tell(ScrollEvent.DOCUMENT_REPLACED)
        val core = document.core
        measureNewDocument(core)
        if (scrollAnchor.isMovedAway) {
            framesToReader = 0
            return true
        }
        do {
            val revision = core.revision
            core.setVisibleArea(core.readerTop, rootView.height)
            layoutVisible(core)
            followReader(core)
        } while (core.revision != revision)
        val line = if (start <= 0) core.readerTop + textTop else -start
        val wholeHeight = heightFor(core.height)
        val isWhole = height == wholeHeight
        framesToReader += 1
        if (isWhole && scrollAnchor.isAt(line) || framesToReader > MOST_FRAMES_TO_READER) {
            framesToReader = 0
            return true
        }
        requestLayout()
        scrollAnchor.scrollLayoutTo(line, wholeHeight)
        codeViews.place(core)
        drawChanges(core)
        invalidate()
        return false
    }

    /** Returns the other views in the same scrolling layout of Compose. */
    private fun viewsInLayout(): List<MarkdownView> {
        val id = scrollAnchor.layoutId ?: return emptyList()
        val root = rootView as? ViewGroup ?: return emptyList()
        return markdownViews(root).filter { it !== this && it.scrollAnchor.layoutId === id }
    }

    /**
     * Returns how much higher the next layout makes this text and those below it in a list.
     *
     * A list that starts at its end keeps the lower edge of its rows, so that layout moves the text
     * up by this growth. The list would let go of a row that leaves the screen then. The text
     * therefore stays that much lower until the layout. Any other list has to move once more.
     */
    private fun growthOfRows(list: ViewGroup): Int {
        val below = viewsScrolledBy(list).filter { scrollAnchor.isAbove(it.scrollAnchor) }
        for (view in below) view.layoutStart()
        return (below + this).sumOf { view ->
            val text = view.document?.core?.height ?: 0
            text - view.scrollAnchor.shift - view.textHeight
        }
    }

    /** Returns the views in a scrolling view, without those in another scrolling view inside it. */
    private fun viewsScrolledBy(parent: ViewGroup): List<MarkdownView> =
        markdownViews(parent).filter { it.scrollAnchor.scrollingParent() === parent }

    private fun markdownViews(group: ViewGroup): List<MarkdownView> =
        (0 until group.childCount).map(group::getChildAt).flatMap { child ->
            when (child) {
                is MarkdownView -> listOf(child)
                is ViewGroup -> markdownViews(child)
                else -> emptyList()
            }
        }

    /**
     * Lays out the text that the screen shows, and returns whether the view has the right height
     * for the part on the screen.
     */
    private fun layoutVisibleText(core: CoreDocument): Boolean {
        measureNewDocument(core)
        if (!scrollAnchor.findVisiblePart(visible)) {
            if (!scrollAnchor.movesReader()) scrollAnchor.dropShift()
            scrollAnchor.noteHidden()
            hideText(core)
            followHeight(core)
            return true
        }
        scrollAnchor.noteList()
        val comesFromAbove = comesFromAbove(core)
        var meetsStart = meetStart()
        noteReader(core)
        if (comesFromAbove) {
            layoutNewEnd(core)
            meetsStart = meetStart()
            noteReader(core)
        } else {
            layoutVisible(core)
            followHeight(core)
        }
        if (meetsStart) requestLayout()
        val nextHeight = core.height - scrollAnchor.heldHeight + paddingTop + paddingBottom
        return !meetsStart && (visible.bottom < min(height, nextHeight) || !isLayoutRequested)
    }

    /**
     * Lays out the text of the visible area, with the views of the app there.
     *
     * The heights of the views can bring other text into the area.
     */
    private fun layoutVisible(core: CoreDocument) {
        do FirstLayoutTime.use(core::layoutVisible) while (codeViews.showOnScreen(core))
    }

    /**
     * Returns whether the text moved because views of the app got their heights, on the screen or at
     * the start of a new text.
     */
    private fun showsCodeViews(core: CoreDocument): Boolean =
        if (core.hasVisibleArea) codeViews.showOnScreen(core)
        else codeViews.showFirst(core, resources.displayMetrics.heightPixels)

    /**
     * Returns whether the view just came onto the screen with the end of its text, above what the
     * reader already saw.
     *
     * After a jump of a screen or more, the reader sees other text of the view, so it counts as new.
     * A text that shows as a whole can also come from below. Then no other text below it was on the
     * screen before. A view whose height the app limits keeps that height when the text gets
     * another one, so nothing below it can move.
     */
    private fun comesFromAbove(core: CoreDocument): Boolean {
        val followsText = height == textHeight + paddingTop + paddingBottom
        val isNew = !scrollAnchor.wasShown || scrollAnchor.hasJumped()
        if (!isNew || !followsText) return false
        if (visible.bottom < textTop + core.height) return false
        if (visible.top > textTop) return true
        val views =
            if (scrollAnchor.isInLayout) {
                viewsInLayout()
            } else {
                scrollAnchor.scrollingParent()?.let(::markdownViews).orEmpty()
            }
        return views.any { it.scrollAnchor.wasShown && scrollAnchor.isAbove(it.scrollAnchor) }
    }

    /**
     * Lays out the end of a text that comes into view from above, and keeps that end in its place.
     *
     * The reader has seen nothing of this text yet, but they read what is below it.
     */
    private fun layoutNewEnd(core: CoreDocument) {
        showNewEnd(core)
        layoutVisible(core)
        followHeight(core)
    }

    /**
     * Lays out all of the text that a canvas without render nodes shows, such as that of a bitmap,
     * and returns the heights of this text.
     *
     * A frame leaves some elements to the job, such as a table row that is too wide for the columns
     * of the rows before it. A picture has no later frame that shows them, so the whole text is
     * laid out then. A window without hardware acceleration draws its frames this way too, and there
     * they wait for the job.
     */
    private fun layoutPicture(core: CoreDocument, canvas: Canvas): Heights {
        if (isHardwareAccelerated) core.readNow()
        measureNewDocument(core)
        canvas.getClipBounds(visible)
        fun isWhole() = !core.needsLayout(visible.top - textTop, visible.bottom - textTop)
        do {
            val revision = core.revision
            core.layoutArea(visible.top - textTop, visible.bottom - textTop)
            val area = Heights(visible.top - textTop, visible.bottom - textTop)
            val isMoved = codeViews.showIn(core, area)
            followHeight(core)
        } while (isMoved || !isWhole() && core.revision != revision)
        if (isHardwareAccelerated && !isWhole()) {
            core.layout(fonts(), sizes, contentWidth(width))
            followHeight(core)
        }
        return Heights(visible.top - textTop, visible.bottom - textTop)
    }

    /** Measures a document that the view got after its layout and shows before the next one. */
    private fun measureNewDocument(core: CoreDocument) {
        if (isMeasured) return
        val width = contentWidth(width)
        measureText(width)
        core.setWidth(width)
    }

    /** Notes which text the reader sees, for the [visible] part of the view. */
    private fun noteReader(core: CoreDocument) {
        scrollAnchor.noteReader(scrollAnchor.readerTop(visible.top) - paddingTop)
        showVisiblePart(core)
    }

    /** Tells the core that the screen shows the [visible] part of the view. */
    private fun showVisiblePart(core: CoreDocument) {
        val readerTop = scrollAnchor.readerTop(visible.top)
        core.setVisibleArea(visible.top - textTop, visible.height(), readerTop - textTop)
    }

    /** Tells the core that the [visible] part comes into view, above what the reader already saw. */
    private fun showNewEnd(core: CoreDocument) {
        core.setVisibleArea(visible.top - textTop, visible.height(), core.height)
    }

    /** Tells the core that the screen shows nothing of the text, which is above or below it. */
    private fun hideText(core: CoreDocument) {
        val readerTop = if (scrollAnchor.isAboveScreen()) core.height else 0
        core.setVisibleArea(readerTop, rootView.height)
    }

    /** Returns whether the view needs another layout, because its [visible] part shows its start. */
    private fun meetStart(): Boolean =
        scrollAnchor.meetStart(scrollAnchor.readerTop(visible.top))

    /**
     * Keeps the text of the reader in its place, unless the view still has to scroll to it.
     *
     * If the app limits the height, the view can end above the line of the reader, before or after
     * the change. The text that it cuts off moves nothing on the screen then.
     */
    private fun followReader(core: CoreDocument) {
        val shift = core.takeShift()
        val height = heightFor(core.height)
        val isLimited = height < core.height + paddingTop + paddingBottom
        val lowestLine = paddingTop + max(core.readerTop, core.readerTop - shift)
        when {
            document?.earlierStart != null -> scrollAnchor.noteHeight(height)
            isLimited && lowestLine >= height -> scrollAnchor.addAbove(height)
            else -> scrollAnchor.add(shift, height)
        }
    }

    /** Keeps the reader's place and asks for a layout if the text has another height now. */
    private fun followHeight(core: CoreDocument) {
        followReader(core)
        if (core.height - scrollAnchor.heldHeight != textHeight) requestLayout()
    }

    /** Draws the view again if the text changed or moved in it. */
    private fun drawChanges(core: CoreDocument) {
        if (core.revision == shownRevision && textTop == shownTop) return
        shownRevision = core.revision
        shownTop = textTop
        textNodes.onChanged()
        invalidate()
    }

    /** Draws the next part of the text if the window comes close to the end of the part before. */
    private fun followWindow(core: CoreDocument) {
        if (!isHardwareAccelerated) return
        if (renderer().follow(windowHeights(), core.height)) invalidate()
    }

    /** Returns the heights of the text that the view draws, which reach past the window. */
    private fun drawnHeights(): Heights =
        if (isHardwareAccelerated) {
            renderer().recorded
        } else {
            windowHeights()
        }

    /**
     * Returns the heights of the text that the window covers.
     *
     * The view can be scaled, turned or scrolled itself, so its place in the window alone does not
     * tell them. For a view without a window, the outermost view around it counts as one. In a layout
     * of Compose they are those after its next pass, which comes before the window draws.
     */
    private fun windowHeights(): Heights {
        val root = rootView
        toView.reset()
        root.transformMatrixToGlobal(toView)
        transformMatrixToLocal(toView)
        window.set(0f, 0f, root.width.toFloat(), root.height.toFloat())
        toView.mapRect(window)
        val top = floor(window.top).toInt().coerceIn(-FARTHEST, FARTHEST)
        val bottom = ceil(window.bottom).toInt().coerceIn(top, FARTHEST)
        val start = scrollY + scrollAnchor.pendingScroll - textTop
        return Heights(top + start, bottom + start)
    }

    /** Returns what draws the text, which only a view in a window keeps for its next frames. */
    private fun renderer(): DocumentRenderer =
        renderer
            ?: DocumentRenderer(fonts(), documentColors()).also {
                if (isAttachedToWindow) renderer = it
            }

    private fun documentColors(): DocumentColors =
        DocumentColors(context, style, contrast.level, contrast.outlinesText)

    private fun contentWidth(viewWidth: Int): Int = viewWidth - paddingLeft - paddingRight

    private fun fonts(): FontState =
        fonts
            ?: sizes.fonts.state(settings.locales).also { fonts = it }

    private companion object {
        /** A distance in pixels beyond any text, which leaves room to add others to it. */
        const val FARTHEST = 1 shl 28

        /** The most times that a list moves in one layout, because each move can bring in rows. */
        const val MOST_LIST_PASSES = 4

        /** The most frames in a row that ask a layout of Compose to scroll to the reader's line. */
        const val MOST_FRAMES_TO_READER = 4
    }
}
