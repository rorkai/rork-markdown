package com.rork.markdown

import android.annotation.TargetApi
import android.app.Activity
import android.content.Context
import android.content.ContextWrapper
import android.content.res.Configuration
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Rect
import android.graphics.RectF
import android.os.Build
import android.util.AttributeSet
import android.view.View
import android.view.ViewGroup
import android.view.ViewTreeObserver
import com.rork.markdown.core.CoreDocument
import com.rork.markdown.core.checkMainThread
import com.rork.markdown.drawing.DocumentColors
import com.rork.markdown.drawing.DocumentRenderer
import com.rork.markdown.drawing.Heights
import com.rork.markdown.frames.FirstLayoutTime
import com.rork.markdown.frames.ScrollAnchor
import com.rork.markdown.frames.SkippedFrames
import com.rork.markdown.text.DocumentStyle
import com.rork.markdown.text.FontState
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min

/**
 * A view that shows the Markdown text of a [document].
 *
 * The view fills the width that its parent gives it and is as high as its text. It does not
 * scroll, so an app puts a long text into a scrolling view. It follows the text while pieces
 * arrive.
 *
 * The view lays out the text on the screen before it draws, and other threads lay out the rest. A
 * paragraph that is too long for one frame shows once they are done with it. Until then, the height
 * of the view is an estimate. When text above the screen gets another height, the view moves the
 * scrolling view around it by the same distance, so that the reader keeps their place. This works
 * in a `ScrollView`, a `NestedScrollView`, a `RecyclerView` and a `ListView`. In a scrolling layout
 * of Jetpack Compose it does not work yet, so the text can jump there. The view never does it for
 * text that arrives at the end, nor for a reader at the very top, and an app that scrolls at the
 * same time wins.
 *
 * When the screen turns, Android replaces the activity. If the app gives the same document to a view
 * in the next one, a `ScrollView` or a `NestedScrollView` around it starts at the line that the
 * reader saw. With several texts, the topmost one on the screen decides. A document that comes when
 * the reader can already scroll other content there leaves it in its place. A list brings its rows
 * back itself, at the distance in pixels that it had before.
 *
 * Text can also show under a bar at the top, such as the status bar. The scrolling view then has
 * padding there and `clipToPadding` is `false`. The reader reads from the lower edge of the padding,
 * so the first line below it is the one that keeps its place.
 *
 * In a window, the view draws only the text on the screen and near it. A picture of the whole text
 * needs a canvas without hardware acceleration, such as that of a bitmap.
 *
 * The colors come from the Android theme of the view's context, in which `textColorPrimary` colors
 * the text, `textColorSecondary` quotes and the markers of lists, and `textColorLink` links. The
 * body text has 16 sp and follows the text size and the bold text that the reader chose in the
 * settings.
 *
 * Formulas show their TeX source and images their alternative text so far. TalkBack cannot read the
 * text yet, and a reader can neither select it nor open its links.
 *
 * On Android 10 and 11 the view does not draw its text yet. It takes the room that the text needs
 * and stays empty there. The view draws single glyphs, which Android allows from version 12 on.
 */
public class MarkdownView @JvmOverloads constructor(
    context: Context,
    attrs: AttributeSet? = null,
    defStyleAttr: Int = 0,
    defStyleRes: Int = 0,
) : View(context, attrs, defStyleAttr, defStyleRes) {
    /** The settings of the reader that the style, the fonts and the colors come from. */
    private var settings = Configuration(resources.configuration)
    private var style = DocumentStyle(resources)
    internal var renderer: DocumentRenderer? = null
        private set

    /**
     * The fonts that the text is laid out in, which the renderer needs to find its glyphs.
     *
     * The view keeps them, because [FontState.shared] forgets them once another view asks for the
     * fonts of other languages.
     */
    private var fonts: FontState? = null

    private val scrollAnchor = ScrollAnchor(this)
    private val afterLayout = ViewTreeObserver.OnGlobalLayoutListener(::returnToReader)
    private val beforeDrawing = ViewTreeObserver.OnPreDrawListener(::prepareFrame)

    /** Whether the document has the fonts, the style and the width of this view. */
    private var isMeasured = false

    /** The width and the height that the view reported for its text last. */
    private var textWidth = 0
    private var textHeight = 0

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
            field?.leave(this)
            field = value
            value?.moveTo(this)
            findStart()
            measureAgain()
        }

    /** Lays out new text, on another thread unless nothing shows yet. */
    internal fun onTextChanged() {
        val core = document?.core ?: return
        if (!isAttachedToWindow) isMeasured = false
        if (!isAttachedToWindow || core.needsFirstLayout) requestLayout()
        onLayoutChanged()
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
        textHeight = measureText(textWidth) - scrollAnchor.onMeasure()
        val height = textHeight + paddingTop + paddingBottom
        setMeasuredDimension(
            width,
            resolveSize(max(height, suggestedMinimumHeight), heightMeasureSpec),
        )
    }

    /** Gives the text the width of the view, which its parent can have measured at others too. */
    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        val core = document?.core ?: return
        val width = contentWidth(right - left)
        if (width <= 0) return
        if (isAttachedToWindow) {
            val revision = core.revision
            core.setWidth(width)
            if (core.revision != revision) scrollAnchor.onNewWidth()
        } else {
            measureText(width)
        }
        followReader(core)
        if (width != textWidth) {
            textWidth = width
            textHeight = core.height - scrollAnchor.shift
        }
    }

    /**
     * Prepares the text on the screen for the frame that is about to be drawn.
     *
     * A hidden view does nothing here, because its parent can leave out its layout. The scrolling
     * views call listeners of the app, which can close the document.
     *
     * @return Whether the window draws the frame. It leaves out one frame when the end of the text
     *   shows and the view first needs another height for it.
     */
    internal fun prepareFrame(): Boolean {
        if (document == null || !isShown || contentWidth(width) <= 0) return true
        scrollAnchor.onPreDraw()
        scrollAnchor.finishScroll()
        val document = document ?: return true
        if (!isShown) return true
        if (document.startBeforeTurn != null && SkippedFrames.skip(this)) return false
        document.startBeforeTurn = null
        val core = document.core
        val fits = layoutVisibleText(core)
        drawChanges(core)
        followWindow(core)
        core.startJob()
        return fits || !SkippedFrames.skip(this)
    }

    override fun onDraw(canvas: Canvas) {
        val core = document?.core ?: return
        val width = contentWidth(width)
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S || width <= 0) return
        val picture = if (canvas.isHardwareAccelerated) null else layoutPicture(core, canvas)
        if (!isMeasured) layoutVisibleText(core)
        val renderer = renderer()
        val save = canvas.save()
        canvas.translate(paddingLeft.toFloat(), textTop.toFloat())
        if (picture != null) {
            renderer.drawGlyphs(core, picture, canvas)
        } else {
            renderer.follow(windowHeights(), core.height)
            if (renderer.draw(core, width, canvas)) postInvalidateOnAnimation()
        }
        canvas.restoreToCount(save)
    }

    /** Reads the settings again if they changed while the view was in no window. */
    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        viewTreeObserver.addOnGlobalLayoutListener(afterLayout)
        viewTreeObserver.addOnPreDrawListener(beforeDrawing)
        findStart()
        if (resources.configuration.diff(settings) != 0) readSettings()
    }

    /**
     * Forgets the drawing and an estimated height, because a view without a window has the height of
     * its text.
     *
     * When the system replaces the activity, the document takes the place of the reader along.
     */
    override fun onDetachedFromWindow() {
        viewTreeObserver.removeOnGlobalLayoutListener(afterLayout)
        viewTreeObserver.removeOnPreDrawListener(beforeDrawing)
        document?.apply {
            startBeforeTurn =
                if (isActivityReplaced()) {
                    startBeforeTurn ?: scrollAnchor.startInScrollView()
                } else {
                    null
                }
        }
        scrollAnchor.reset()
        renderer = null
        isMeasured = false
        forceLayout()
        super.onDetachedFromWindow()
    }

    override fun onConfigurationChanged(newConfig: Configuration?) {
        super.onConfigurationChanged(newConfig)
        readSettings()
    }

    private fun readSettings() {
        if (resources.configuration.locales != settings.locales) fonts = null
        settings = Configuration(resources.configuration)
        style = DocumentStyle(resources)
        measureAgain()
    }

    /**
     * Forgets what a reader saw of the document in another view or window.
     *
     * The exception is a view that takes the place of one in an activity that the system replaced.
     * A scrolling view that already has other content to scroll keeps its place, though.
     */
    private fun findStart() {
        scrollAnchor.reset()
        val document = document ?: return
        if (isAttachedToWindow && scrollAnchor.scrollView() != null) document.startBeforeTurn = null
        if (document.startBeforeTurn != null) return
        document.core.setVisibleArea(0, 0)
        document.core.takeShift()
    }

    /** Returns whether the system replaces the activity of the view, as after a turn. */
    private fun isActivityReplaced(): Boolean =
        generateSequence(context) { (it as? ContextWrapper)?.baseContext }
            .any { it is Activity && it.isChangingConfigurations }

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
     */
    private fun measureText(width: Int): Int {
        val core = document?.core ?: return 0
        if (width <= 0) return 0
        val height =
            if (isAttachedToWindow) {
                FirstLayoutTime.use { core.measure(fonts(), style, width, it) }
            } else {
                core.layout(fonts(), style, width)
            }
        isMeasured = true
        followReader(core)
        return height
    }

    /**
     * Scrolls to the line that the reader saw before the system replaced the activity.
     *
     * This happens before any view in the window prepares the frame, because each of them lays out
     * what shows of it then. The distance counts from where the scrolling view is now, because
     * Android can have put it back to the offset that it had at the earlier width.
     *
     * A line near the end can need more text below it first. The next layout then tries again.
     *
     * Of several texts in one scrolling view, only the topmost one from before the turn that still
     * shows does this. The heights of all of them can change, so they cannot all come back to their
     * places.
     */
    private fun returnToReader() {
        val document = document ?: return
        val start = document.startBeforeTurn ?: return
        if (!isShown || contentWidth(width) <= 0) return
        val parent = scrollAnchor.scrollView()
        val waiting = parent?.let(::markdownViews).orEmpty().filter { it.waitsIn(parent) }
        val topmost = waiting.filter { it.isShown }.minByOrNull { it.document?.startBeforeTurn!! }
        for (other in waiting) if (other !== topmost) other.document?.startBeforeTurn = null
        if (document.startBeforeTurn == null) return
        val core = document.core
        measureNewDocument(core)
        core.setVisibleArea(core.readerTop, rootView.height)
        FirstLayoutTime.use(core::layoutVisible)
        followHeight(core)
        val height = if (start < 0) core.readerTop + textTop else -start
        if (scrollAnchor.scrollTo(height)) document.startBeforeTurn = null
    }

    /** Returns whether the view waits to move a scrolling view, and not another one inside it. */
    private fun waitsIn(parent: ViewGroup?): Boolean =
        document?.startBeforeTurn != null && scrollAnchor.scrollView() === parent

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
        if (!getLocalVisibleRect(visible)) {
            val isAbove = scrollAnchor.isAboveScreen()
            if (!isAbove) scrollAnchor.dropShift()
            core.setVisibleArea(if (isAbove) core.height else 0, rootView.height)
            followHeight(core)
            return true
        }
        val readerTop = scrollAnchor.readerTop(visible.top)
        scrollAnchor.follow(readerTop - paddingTop)
        core.setVisibleArea(visible.top - textTop, visible.height(), readerTop - textTop)
        FirstLayoutTime.use(core::layoutVisible)
        followHeight(core)
        val nextHeight = core.height - scrollAnchor.shift + paddingTop + paddingBottom
        return visible.bottom < min(height, nextHeight) || !isLayoutRequested
    }

    /**
     * Lays out all of the text that a canvas without render nodes shows, such as that of a bitmap,
     * and returns the heights of this text.
     */
    private fun layoutPicture(core: CoreDocument, canvas: Canvas): Heights {
        measureNewDocument(core)
        canvas.getClipBounds(visible)
        do {
            val revision = core.revision
            core.layoutArea(visible.top - textTop, visible.bottom - textTop)
            followHeight(core)
            val isWhole = !core.needsLayout(visible.top - textTop, visible.bottom - textTop)
        } while (!isWhole && core.revision != revision)
        return Heights(visible.top - textTop, visible.bottom - textTop)
    }

    /** Measures a document that the view got after its layout and shows before the next one. */
    private fun measureNewDocument(core: CoreDocument) {
        if (isMeasured) return
        val width = contentWidth(width)
        measureText(width)
        core.setWidth(width)
    }

    /** Keeps the text of the reader in its place, unless the view still has to scroll to it. */
    private fun followReader(core: CoreDocument) {
        val shift = core.takeShift()
        if (document?.startBeforeTurn == null) scrollAnchor.add(shift)
    }

    /** Keeps the reader's place and asks for a layout if the text has another height now. */
    private fun followHeight(core: CoreDocument) {
        followReader(core)
        if (core.height - scrollAnchor.shift != textHeight) requestLayout()
    }

    /** Draws the view again if the text changed or moved in it. */
    private fun drawChanges(core: CoreDocument) {
        if (core.revision == shownRevision && textTop == shownTop) return
        shownRevision = core.revision
        shownTop = textTop
        invalidate()
    }

    /** Draws the next part of the text if the window comes close to the end of the part before. */
    private fun followWindow(core: CoreDocument) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S || !isHardwareAccelerated) return
        if (renderer().follow(windowHeights(), core.height)) invalidate()
    }

    /**
     * Returns the heights of the text that the window covers.
     *
     * The view can be scaled, turned or scrolled itself, so its place in the window alone does not
     * tell them. For a view without a window, the outermost view around it counts as one.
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
        return Heights(top + scrollY - textTop, bottom + scrollY - textTop)
    }

    /** Returns what draws the text, which only a view in a window keeps for its next frames. */
    @TargetApi(Build.VERSION_CODES.S)
    private fun renderer(): DocumentRenderer =
        renderer
            ?: DocumentRenderer(fonts(), DocumentColors(context)).also {
                if (isAttachedToWindow) renderer = it
            }

    private fun contentWidth(viewWidth: Int): Int = viewWidth - paddingLeft - paddingRight

    private fun fonts(): FontState =
        fonts ?: FontState.shared(settings.locales).also { fonts = it }

    private companion object {
        /** A distance in pixels beyond any text, which leaves room to add others to it. */
        const val FARTHEST = 1 shl 28
    }
}
