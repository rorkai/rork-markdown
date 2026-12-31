package com.rork.markdown.views

import android.view.View
import android.view.ViewGroup
import android.view.animation.AnimationUtils
import com.rork.markdown.InternalMarkdownApi
import com.rork.markdown.MarkdownCode
import com.rork.markdown.MarkdownCodeBlockRenderer
import com.rork.markdown.MarkdownStreamingCodeBlockRenderer
import com.rork.markdown.MarkdownView
import com.rork.markdown.core.CoreDocument
import com.rork.markdown.drawing.Heights
import kotlin.math.max

/**
 * The views of the app that show code in place of the built-in blocks.
 *
 * The core knows which blocks they are and where they lie, and keeps the height of each at every
 * width that it had. Without a renderer, nothing here runs.
 */
internal class CodeViews(private val view: MarkdownView) {
    /**
     * A block with its view.
     *
     * @property place The place of the block in the text, as the core told it last.
     */
    private class Host(
        val renderer: MarkdownCodeBlockRenderer<View>,
        val view: View,
        code: MarkdownCode,
        var place: CodeViewPlace,
    ) {
        private var language = code.language

        /** All code that the view got, which grows in place where a string would be copied. */
        private var text: CharSequence = code.text

        /** The width that the view was measured at, or -1 before that. */
        var width = -1

        /**
         * The width and the height that the core got from this view last.
         *
         * The core can have another height for an earlier width, from before the content changed.
         */
        var reported: Pair<Int, Int>? = null

        /** How often the view was laid out since the last call of [measureAgain]. */
        var layoutCount = 0

        /** Whether the core got another height from the view since then. */
        var hasMoved = false

        /** When the view got code last, as the time of the frame. */
        var codeTime = AnimationUtils.currentAnimationTimeMillis()

        /** Whether more code arrived in that frame, which the view gets in the next one. */
        var lacksCode = false

        /** Whether the view asked for a layout, unless that has to wait for the next frame. */
        val needsLayout: Boolean
            get() = view.isLayoutRequested && layoutCount < MOST_LAYOUTS

        val block: Long
            get() = place.id.block

        /** Whether the view has to stay, because the reader is in it or because it asks for that. */
        val isHeld: Boolean
            get() = view.hasFocus() || view.hasTransientState() || view.isRead()

        fun add(code: String) {
            val all = text as? StringBuilder ?: StringBuilder(text).also { text = it }
            all.append(code)
        }

        fun replace(code: MarkdownCode) {
            language = code.language
            text = code.text
        }

        fun shows(code: MarkdownCode): Boolean =
            language == code.language && code.text.contentEquals(text)
    }

    /** The blocks with a view, by their ids. */
    private val hosts = LinkedHashMap<Long, Host>()

    /** The views whose blocks are gone, which can take other code until the frame draws. */
    private val leftOver = ArrayList<Host>()

    /** The views without a block, which wait for the next one of their renderer. */
    private val spares = HashMap<MarkdownCodeBlockRenderer<*>, ArrayList<View>>()

    /**
     * Whether the views that left their blocks had something that takes the focus of a keyboard, by
     * the serial numbers of the blocks.
     */
    private val focusables = HashMap<Long, Boolean>()

    private val layoutAgain = Runnable(view::requestLayout)

    private val isUsed: Boolean
        get() = view.codeBlockRenderers.isNotEmpty() || hosts.isNotEmpty()

    /** Returns the view of a block, or `null` without one. */
    fun viewOf(block: Long): View? = hosts[block]?.view

    /** Returns the block that one of the views shows, or `null` for any other view. */
    fun blockOf(shown: View): Long? = hosts.values.find { it.view === shown }?.block

    /** Returns whether a point of the [MarkdownView] is on one of the views. */
    fun isAt(x: Float, y: Float): Boolean {
        val (left, top) = (x + view.scrollX).toInt() to (y + view.scrollY).toInt()
        return hosts.values.any { host ->
            val child = host.view
            left in child.left until child.right && top in child.top until child.bottom
        }
    }

    /**
     * Returns whether the views of the blocks take the focus of a keyboard, by the ids of the blocks.
     *
     * Only a view can tell, so the blocks that never had one are left out. So are those whose view
     * had nothing to focus before their code changed.
     */
    fun focusables(core: CoreDocument): Map<Long, Boolean> {
        val known = HashMap<Long, Boolean>()
        for (place in core.codeViews(0, Int.MAX_VALUE)) {
            val block = place.id.block
            val takesFocus = hosts[block]?.view?.hasFocusable() ?: focusables[place.serial]
            if (takesFocus != null && (takesFocus || !place.needsHeight)) known[block] = takesFocus
        }
        return known
    }

    /**
     * Returns whether the view of a block takes the focus of a keyboard, and has that view ready if so.
     *
     * A block without a view gets one, wherever it is in the text, and a view gets the code that it
     * lacks.
     */
    fun prepareFocus(core: CoreDocument, block: Long): Boolean {
        val place = core.codeView(block) ?: return false
        val hadView = block in hosts
        if (!isShown(place)) {
            if (show(core, listOf(place))) view.onLayoutChanged()
            place(core)
        }
        val host = hosts[block] ?: return false
        if (host.view.hasFocusable()) return true
        if (!hadView) {
            hosts -= block
            recycle(host)
        }
        return false
    }

    /**
     * Gives the blocks on the screen their views, whatever that takes, and returns whether the text
     * moved because of their heights.
     *
     * Another block can be on the screen then. A caller can repeat this until nothing moves, because
     * a view that goes on asking for layouts waits for the next frame after its second one.
     */
    fun showOnScreen(core: CoreDocument): Boolean =
        isUsed && show(core, core.codeViewsOnScreen())

    /**
     * Measures the views at the start of a text that no frame showed yet while the frame has time for
     * that, and returns whether the text moved.
     *
     * A short text has its exact height in its first frame thanks to that.
     */
    fun showFirst(core: CoreDocument, height: Int): Boolean =
        isUsed && showInTime(core, core.codeViews(0, height).filter { it.needsHeight })

    /** Gives the blocks in some heights their views, and returns whether the text moved. */
    fun showIn(core: CoreDocument, heights: Heights): Boolean =
        isUsed && show(core, core.codeViews(heights.top, heights.bottom))

    /**
     * Gives the blocks close to the screen their views while the frame has time for that, and returns
     * whether the text moved.
     *
     * The next frame goes on with the rest. The views that the reader left far behind go.
     *
     * @param window The heights of the text that the window covers.
     */
    fun showAhead(core: CoreDocument, window: Heights): Boolean {
        if (!isUsed) return false
        val reach = (window.bottom - window.top) / 2
        val places = core.codeViews(window.top - reach, window.bottom + reach)
        val waiting = places.filterNot(::isShown).sortedBy { window.distanceTo(it) }
        val isMoved = showInTime(core, waiting)
        val far = hosts.values.filter { window.distanceTo(it.place) > 2 * reach && !it.isHeld }
        for (host in far) hosts.remove(host.block)?.let(leftOver::add)
        return isMoved
    }

    /**
     * Measures the views that asked for another layout, and returns whether the text moved because
     * one of them has another height.
     *
     * This starts a layout of the text, in which each view can ask again. In a text that lost its
     * window, the views that need one go before they are measured.
     */
    fun measureAgain(core: CoreDocument): Boolean {
        if (!view.isAttachedToWindow) onNoWindow(core)
        for (host in hosts.values) {
            host.layoutCount = 0
            host.hasMoved = false
        }
        if (hosts.values.none { it.view.isLayoutRequested }) return false
        view.beforeLayoutChange()
        followBlocks(core)
        return show(core, hosts.values.filter { it.view.isLayoutRequested }.map(Host::place))
    }

    /**
     * Measures every block that has no height yet for a text without a window, which has no later
     * frame for that, and returns whether the text moved.
     *
     * A long text can have many of them, so each view takes the next block right away.
     */
    fun measureAll(core: CoreDocument): Boolean {
        if (!isUsed) return false
        var isMoved = false
        for (place in core.codeViews(0, Int.MAX_VALUE)) {
            if (!place.needsHeight) continue
            isMoved = show(core, listOf(place)) || isMoved
            hosts.remove(place.id.block)?.let(::recycle)
        }
        return isMoved
    }

    /** Puts the views where their blocks are now, and lets go of those without a block. */
    fun place(core: CoreDocument) {
        followBlocks(core)
        for (host in leftOver) recycle(host)
        leftOver.clear()
        for (host in hosts.values) {
            val (child, frame) = host.view to host.place.frame
            child.offsetLeftAndRight(view.paddingLeft + frame.left - child.left)
            child.offsetTopAndBottom(view.textTop + frame.top - child.top)
        }
    }

    /** Takes the views from all blocks, because the view shows another document from now on. */
    fun clear() {
        for (host in hosts.values + leftOver) recycle(host)
        hosts.clear()
        leftOver.clear()
        focusables.clear()
    }

    /**
     * Leaves the code to the built-in blocks where a renderer needs a window, for a text that is
     * measured or drawn without one, and returns whether the text needs another layout for that.
     */
    @OptIn(InternalMarkdownApi::class)
    fun onNoWindow(core: CoreDocument): Boolean {
        val renderers = view.codeBlockRenderers
        if (renderers.none { it is WindowRenderer }) return false
        return core.setCodeBlockRenderers(renderers, hasWindow = false)
    }

    /** Uses all renderers again, and returns whether the text needs another layout for that. */
    fun onWindow(core: CoreDocument): Boolean = core.setCodeBlockRenderers(view.codeBlockRenderers)

    /** Lets go of the views that no renderer of the app uses any more. */
    fun onRenderersChanged() {
        spares.keys.retainAll(view.codeBlockRenderers.toSet())
    }

    /** Gives some blocks their views while there is time, and asks for a frame for the others. */
    private fun showInTime(core: CoreDocument, places: List<CodeViewPlace>): Boolean {
        var isMoved = false
        for (place in places) {
            if (!CodeViewTime.isLeft(view)) {
                view.postInvalidateOnAnimation()
                break
            }
            isMoved = show(core, listOf(place)) || isMoved
        }
        return isMoved
    }

    private fun isShown(place: CodeViewPlace): Boolean {
        val host = hosts[place.id.block] ?: return false
        val hasLayout = host.place.serial == place.serial && host.isMeasured(place)
        return hasLayout && !place.needsHeight && !host.lacksCode
    }

    /** Gives some blocks their views, and tells the core the heights that it does not know. */
    private fun show(core: CoreDocument, places: List<CodeViewPlace>): Boolean {
        if (places.isEmpty()) return false
        followBlocks(core)
        val heights = ArrayList<Pair<Long, Int>>()
        for (place in places) {
            val host = CodeViewTime.spend { host(core, place) } ?: continue
            val size = host.width to host.view.measuredHeight
            if (place.needsHeight || host.reported != size) {
                host.reported = size
                host.hasMoved = true
                heights += host.block to size.second
            }
        }
        if (hosts.values.any { it.view.isLayoutRequested && it.hasMoved }) layoutInNextFrame()
        if (heights.isEmpty()) return false
        core.setViewHeights(heights)
        return true
    }

    /** Returns the view of a block at its width, or `null` when no renderer draws the block. */
    private fun host(core: CoreDocument, place: CodeViewPlace): Host? {
        val shown = hosts[place.id.block]
        if (shown != null && (place.needsHeight || shown.lacksCode)) showNewCode(core, shown)
        val host = shown ?: newHost(core, place) ?: return null
        hosts[host.block] = host
        host.place = place
        if (!host.isMeasured(place)) {
            host.width = place.frame.width()
            view.layoutCodeView(host.view, host.width)
            host.layoutCount++
        }
        return host
    }

    /** Goes on with the layouts in the next frame, for a view whose height still changes. */
    private fun layoutInNextFrame() {
        view.removeCallbacks(layoutAgain)
        view.postOnAnimation(layoutAgain)
    }

    /**
     * Gives a view the code that arrived since it got some last, if its renderer wants that.
     *
     * An app can change the text between the layout and the drawing of a frame.
     */
    private fun showNewCode(core: CoreDocument, host: Host) {
        val renderer = host.renderer as? MarkdownStreamingCodeBlockRenderer ?: return
        val time = AnimationUtils.currentAnimationTimeMillis()
        host.lacksCode = host.codeTime == time && view.isAttachedToWindow
        if (host.lacksCode) return view.postInvalidateOnAnimation()
        host.codeTime = time
        val new = core.newCode(host.block, isNewView = false) ?: return
        if (new.isAdded) {
            host.add(new.text)
            renderer.onAppendCode(host.view, new.text)
        } else {
            val code = MarkdownCode(new.text, core.codeLanguage(host.block))
            host.replace(code)
            renderer.onBindView(host.view, code)
        }
        host.view.forceLayout()
        host.layoutCount = 0
    }

    private fun Host.isMeasured(place: CodeViewPlace): Boolean =
        width == place.frame.width() && !needsLayout

    /**
     * Gives a block a view, which is the one that showed the same code before, if there is one.
     *
     * When only the code of the block changed, its view stays too, with the focus that it can have.
     */
    private fun newHost(core: CoreDocument, place: CodeViewPlace): Host? {
        val language = core.codeLanguage(place.id.block)
        val renderer = view.codeBlockRenderers.find { it.drawsBlocks(language) } ?: return null
        @Suppress("UNCHECKED_CAST")
        renderer as MarkdownCodeBlockRenderer<View>
        val isStreaming = renderer is MarkdownStreamingCodeBlockRenderer<View>
        val arrived = if (isStreaming) core.newCode(place.id.block, isNewView = true) else null
        val code = MarkdownCode(arrived?.text ?: core.code(place.id), language)
        val known = leftOver.filter { it.renderer == renderer }
        val same = known.find { it.shows(code) }
        val earlier = same ?: known.find { it.block == place.id.block }
        if (earlier != null) {
            leftOver -= earlier
            if (same == null) {
                renderer.onBindView(earlier.view, code)
                earlier.view.forceLayout()
            }
            return Host(renderer, earlier.view, code, place)
        }
        val child = spares[renderer]?.removeLastOrNull() ?: renderer.onCreateView(view.context)
        renderer.onBindView(child, code)
        child.forceLayout()
        view.addCodeView(child)
        return Host(renderer, child, code, place)
    }

    /** Notes where the blocks are now, and takes the views from those that are gone. */
    private fun followBlocks(core: CoreDocument) {
        for (host in hosts.values.toList()) {
            val place = core.codeView(host.block)
            if (place?.serial == host.place.serial) {
                host.place = place
            } else {
                hosts -= host.block
                leftOver += host
            }
        }
    }

    private fun recycle(host: Host) {
        focusables[host.place.serial] = host.view.hasFocusable()
        view.removeCodeView(host.view)
        host.renderer.onViewRecycled(host.view)
        if (host.renderer !in view.codeBlockRenderers) return
        val waiting = spares.getOrPut(host.renderer, ::ArrayList)
        if (waiting.size < MOST_SPARES) waiting += host.view
    }

    private companion object {
        /** The most views of a renderer that wait for a block, as many as in a `RecyclerView`. */
        const val MOST_SPARES = 5

        /**
         * After how many layouts a view that asks for another one waits for the next frame.
         *
         * Android gives a view that asks during its layout a second one in the same frame too.
         */
        const val MOST_LAYOUTS = 2

        /** Returns how far a block is above or below some heights, or 0 when it is in them. */
        fun Heights.distanceTo(place: CodeViewPlace): Int =
            max(0, max(top - place.frame.bottom, place.frame.top - bottom))

        /** Returns whether a screen reader reads the view or one inside it. */
        fun View.isRead(): Boolean =
            isAccessibilityFocused ||
                this is ViewGroup && (0 until childCount).any { getChildAt(it).isRead() }
    }
}
