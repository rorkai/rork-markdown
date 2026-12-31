package com.rork.markdown

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.view.View
import com.rork.markdown.core.CoreDocument
import com.rork.markdown.core.LayoutState
import com.rork.markdown.core.checkMainThread
import com.rork.markdown.drawing.CardOffsets
import com.rork.markdown.text.DocumentStyle
import com.rork.markdown.text.FontState
import com.rork.markdown.text.MathFont
import java.lang.ref.WeakReference

/**
 * A Markdown text that a [MarkdownView] shows, with its layout.
 *
 * The text can arrive in pieces, and the view shows what is there so far. It stays open until
 * [finish], because the next piece can still change what the end of the text means.
 *
 * ```kotlin
 * val document = MarkdownDocument("# Trip to Kyoto\n")
 * markdownView.document = document
 * document.append("The train leaves at **9:40**.")
 * document.finish()
 * ```
 *
 * An app that lets the reader change the text, such as a note, sets the whole [text] instead.
 *
 * A text of 40 KB or more that is there at once, such as a saved note, is read on another thread.
 * Nothing shows until then, and the view has a height that is estimated from the text. All
 * properties and functions go on as if the text were read already. [prepareForDisplay] reads and
 * lays out a text of any length there, before a view shows it.
 *
 * A document holds no `Context`, so an app can keep it in a `ViewModel` while the screen turns, and
 * the next view can show the reader the same line, as [MarkdownView] explains. The width and the
 * look of the text come from the view, and one view at a time shows a document.
 *
 * Every call belongs on the main thread, and a call on another thread throws an
 * [IllegalStateException].
 *
 * @param text The start of the text, to which [append] adds more.
 * @param mathDelimiters The delimiters that the document reads as math as long as it lives. The
 *   empty set turns math off. The document copies the set, so a later change of it changes nothing.
 *   To read other delimiters, an app creates another document for the same text.
 */
public class MarkdownDocument @JvmOverloads constructor(
    text: String = "",
    mathDelimiters: Set<MarkdownMathDelimiter> = MarkdownMathDelimiter.ALL,
) : AutoCloseable {
    /** The text and its layout, which the view of the document uses. */
    internal val core: CoreDocument
    private val handler = Handler(Looper.getMainLooper())
    private val endOfWait = Runnable(::showWaitingText)

    /** The view that shows the document, which a document in a `ViewModel` can outlive. */
    private var view = WeakReference<MarkdownView>(null)

    /**
     * How many pixels the view started below where the reader reads from, before the text got
     * another width, or `null` when no reader waits to see the same line again.
     *
     * The reader reads from the top of the scrolling view, or from the lower edge of its padding.
     * The value is negative when they had scrolled into the text. The line is then the one at the
     * start of the visible area, which [core] keeps. When the screen turns, another view can show
     * the document at the new width.
     */
    internal var earlierStart: Int? = null

    /**
     * Whether [earlierStart] comes from a list that showed its end before a turn.
     *
     * If the list shows its end after the turn as well, it stays there.
     */
    internal var wasAtEnd = false

    /**
     * Whether the reader followed the end of each scrolling view around the view, from the innermost
     * one on, in an activity that the system replaces.
     */
    internal var followedEnds = emptyList<Boolean>()

    /**
     * The height that keeps the next view in a layout of Compose until that scrolls to the line of
     * the reader, or 0.
     *
     * It comes with [earlierStart], because a new layout does not know its direction before its
     * first pass.
     */
    internal var heightToKeep = 0

    /** What a scrolling view knows the document by, without keeping it in memory. */
    internal val reference = WeakReference(this)

    /** The view that shows the document, or `null` without any. */
    internal val shownBy: MarkdownView?
        get() = view.get()?.takeIf { it.document === this }

    /** How far the reader scrolled the cards sideways, also for the next view of the document. */
    internal val cardOffsets = CardOffsets()

    /** The first half of an emoji whose other half has not come yet, or an empty text. */
    private var firstHalf = ""

    /** The whole text, or `null` after it changed until the app reads it. */
    private var wholeText: String? = null

    /** The offset of the text that stays hidden for now, or -1 when no text waits. */
    private var waitingStart = -1

    /** Whether the end of the text is hidden for a moment, because it can still become a formula. */
    internal val hidesText: Boolean
        get() = handler.hasCallbacks(endOfWait)

    /** What [prepareForDisplay] waits for, or `null` when it waits for nothing. */
    private var preparation: Preparation? = null

    /**
     * Tells one caller that the text is ready, unless it changed after the last job.
     *
     * The caller can change it too, so the next one hears in a run of its own.
     */
    private val endOfPreparation = Runnable {
        val callbacks = preparation?.callbacks ?: return@Runnable
        if (!isPreparing) {
            val next = callbacks.removeFirstOrNull()
            if (callbacks.isEmpty()) preparation = null
            next?.run()
        }
        goOnPreparing()
    }

    /**
     * The end of a call of [prepareForDisplay].
     *
     * The document itself holds no strong reference to a loader, a highlighter or a renderer, because
     * it can outlive the screen that they belong to.
     */
    private class Preparation(
        val imageLoader: MarkdownImageLoader?,
        val codeHighlighter: MarkdownCodeHighlighter?,
        val codeBlockRenderers: List<MarkdownCodeBlockRenderer<*>>,
        val callbacks: ArrayDeque<Runnable>,
    )

    /** Whether [finish] ended the text, and no new [text] opened it again. */
    public var isFinished: Boolean = false
        get() {
            checkMainThread()
            return field
        }
        private set

    init {
        checkMainThread()
        core =
            CoreDocument(
                mathDelimiters,
                beforeLayoutChange = { view.get()?.beforeLayoutChange() },
                onLayoutChanged = {
                    view.get()?.onLayoutChanged()
                    goOnPreparing()
                },
                onTextRead = ::showText,
                onFirstTextRead = { holdBack(core.hiddenStart) },
                onHighlighted = ::goOnPreparing,
            )
        core.start(takeWholeEmoji(text))
    }

    /**
     * The height of the text in pixels at the latest width, without the padding of a view.
     *
     * It is 0 before a view measured the document or [prepareForDisplay] started to lay it out. Text
     * without a layout counts with an estimate, as [isHeightEstimated] tells. An app can compare the
     * height with a limit of its own, for example to offer a button that shows the rest of a note.
     *
     * The document tells nobody when the height changes. The view that shows it asks for another
     * layout by itself, which `View.addOnLayoutChangeListener` reports.
     *
     * @throws IllegalStateException The document is closed.
     */
    public val height: Int
        get() {
            checkMainThread()
            core.requireOpen()
            return core.height
        }

    /**
     * Whether [height] can still change without another text, width or look.
     *
     * That is so before the first layout and while other threads read or lay out some of the text. It
     * is also so as long as a [MarkdownCodeBlockRenderer] draws a block that has not come close to the
     * screen yet, because only its view knows its height. Text at the end that can still become a
     * formula is hidden for a moment, and the height leaves it out.
     *
     * @throws IllegalStateException The document is closed.
     */
    public val isHeightEstimated: Boolean
        get() {
            checkMainThread()
            core.requireOpen()
            return core.layoutState >= LayoutState.ESTIMATED || core.lacksViewHeights
        }

    /**
     * The whole text, with every piece that [append] added.
     *
     * A new text takes the place of all of it, also of those pieces. It is open until the next
     * [finish], so [isFinished] is `false` and [append] can add to it. What the view does depends on
     * the text before.
     *
     * - If that one was open and the new one starts with it, only what is new is read and laid out.
     *   The call still copies the whole text, so [append] suits pieces that arrive better.
     * - If that one was finished and the new one starts with it, the whole text is read again,
     *   because its end can mean something else now. The blocks above its last one keep their
     *   layout unless more text changes them, as the address of a link can. The reader keeps their
     *   place.
     * - If the new one only checks or unchecks tasks, such as `- [ ] Milk` that becomes
     *   `- [x] Milk`, all other blocks keep their layout, and the reader keeps their place. If the
     *   text was finished, its end still counts as final until more text follows. Any `[ ]`, `[x]`
     *   or `[X]` counts as a task here, also one inside code.
     * - Any other text is read from its start, and the old one goes at once. The reader stays at
     *   about the same distance from the top, or comes to the end of a shorter text. The distance is
     *   not exact in a long text, whose height is an estimate at first. A table, code or a formula
     *   that scrolled sideways starts at its beginning again.
     *
     * Another thread reads a text of 40 KB or more from its start. If only tasks changed, or if the
     * new text starts with the one from before, that one stays on the screen until then.
     *
     * The same text changes only [isFinished].
     *
     * Reading the property after the text changed makes a new string of the whole text. Half of an
     * emoji becomes a question mark, here and on the screen, once other text follows it.
     *
     * @throws IllegalStateException The document is closed.
     */
    public var text: String
        get() {
            checkMainThread()
            core.requireOpen()
            return wholeText ?: (core.text() + firstHalf).also { wholeText = it }
        }
        set(value) {
            checkMainThread()
            core.requireOpen()
            isFinished = false
            view.get()?.beforeLayoutChange()
            val startsOver = core.setText(takeWholeEmoji(value))
            wholeText = null
            showText(startsOver)
        }

    /**
     * Adds a piece to the end of the text.
     *
     * A piece can end anywhere, even between the two halves of an emoji. The call reads the piece,
     * and the view lays it out later, on another thread if a window already shows the text. When
     * the end of the text can still become a formula, as after a `$`, the view holds it back for a
     * moment.
     *
     * @throws IllegalStateException The text is finished or the document is closed.
     */
    public fun append(text: String) {
        checkMainThread()
        check(!isFinished) { "The text is finished." }
        read(takeWholeEmoji(firstHalf + text))
    }

    /**
     * Ends the text, so that the view shows the end that it still held back.
     *
     * Finishing a text again does nothing.
     *
     * @throws IllegalStateException The document is closed.
     */
    public fun finish() {
        checkMainThread()
        core.requireOpen()
        if (isFinished) return
        val rest = firstHalf
        firstHalf = ""
        if (rest.isNotEmpty()) read(rest)
        endWait()
        view.get()?.beforeLayoutChange()
        core.finish()
        isFinished = true
        view.get()?.onTextChanged()
        goOnPreparing()
    }

    /**
     * Reads the text and lays it out on other threads, before a view shows the document.
     *
     * An app calls it for the documents that come on the screen next, such as the first notes of a
     * list. The view then draws the text in its first frame at its exact [height], and its code has
     * the colors of the highlighter.
     *
     * ```kotlin
     * note.document.prepareForDisplay(context, width = list.width - 2 * padding, style = style)
     * ```
     *
     * The context, the width and the look are those that the view will have. A view with others lays
     * the text out again. If a view in a window has laid it out already, the document keeps the
     * width and the look of that view. A document that is in a view, also outside a window, keeps
     * the loader, the highlighter and the renderers of the view. An image whose size the loader does
     * not know yet has the same place as in a view.
     *
     * [onReady] runs once for each call, after the call returned, also when nothing was left to do.
     * If the text changes before that, it waits for the new text too, and if a view shows the document,
     * for the layout of that view. New lines of code can still get their colors later, as in a view.
     * It does not run after [close].
     *
     * The layout stays in the document until the app lets go of it or calls
     * [discardContentIfPossible].
     *
     * @param context The context of the screen, which tells the settings of the reader.
     * @param width The width in pixels that the view will have, without its padding. At 0 or less
     *   the document keeps the width that it has. A new one has none, so nothing is laid out and its
     *   [height] stays 0. A list has no width before its first layout, so an app calls this after it.
     * @param style The [MarkdownView.style] of the view.
     * @param imageLoader The [MarkdownView.imageLoader] of the view.
     * @param codeHighlighter The [MarkdownView.codeHighlighter] of the view.
     * @param codeBlockRenderers The [MarkdownView.codeBlockRenderers] of the view. Their views get
     *   their heights once they come close to the screen, so [height] is an estimate until then.
     * @param onReady Runs on the main thread once all of the text is laid out.
     * @throws IllegalStateException The document is closed.
     */
    @JvmOverloads
    public fun prepareForDisplay(
        context: Context,
        width: Int,
        style: MarkdownStyle = MarkdownStyle.DEFAULT,
        imageLoader: MarkdownImageLoader? = null,
        codeHighlighter: MarkdownCodeHighlighter? = null,
        codeBlockRenderers: List<MarkdownCodeBlockRenderer<*>> = emptyList(),
        onReady: Runnable? = null,
    ) {
        checkMainThread()
        core.requireOpen()
        val isShown = shownBy?.isAttachedToWindow == true
        val renderers = codeBlockRenderers.toList()
        if (width > 0 && !(isShown && core.layoutState != LayoutState.MISSING)) {
            MathFont.assets = context.assets
            core.readLater()
            if (shownBy == null) {
                core.setImageLoader(imageLoader)
                core.highlighting.setHighlighter(codeHighlighter)
                core.setCodeBlockRenderers(renderers)
            }
            val configuration = context.resources.configuration
            val isRightToLeft = configuration.layoutDirection == View.LAYOUT_DIRECTION_RTL
            val sizes = DocumentStyle(context.resources, style, isRightToLeft)
            core.prepare(FontState.shared(configuration.locales, sizes.typefaces), sizes, width)
            shownBy?.onTextChanged()
        }
        val callbacks = preparation?.callbacks ?: ArrayDeque()
        if (onReady != null) callbacks += onReady
        preparation = Preparation(imageLoader, codeHighlighter, renderers, callbacks)
        goOnPreparing()
    }

    /** Lets the workers lay out what waits, and tells the app when nothing is left. */
    private fun goOnPreparing() {
        if (preparation == null || !core.isOpen) return
        if (core.layoutState != LayoutState.MISSING) core.startJob()
        handler.removeCallbacks(endOfPreparation)
        if (!isPreparing) handler.post(endOfPreparation)
    }

    /** Whether other threads still read, lay out or color some of the text. */
    private val isPreparing: Boolean
        get() {
            val state = core.layoutState
            val lacksLayout = state == LayoutState.LACKS_LINES || state == LayoutState.ESTIMATED
            return lacksLayout || core.highlighting.isBusy
        }

    /**
     * Frees the laid-out lines of the text, unless a view in a window shows the document.
     *
     * An app calls it for the rows of a long list that are far from the screen, for example when a
     * `RecyclerView` recycles one. The document keeps its text and its height, so the list does not
     * move.
     *
     * ```kotlin
     * override fun onViewRecycled(row: Row) {
     *     val document = row.markdownView.document
     *     row.markdownView.document = null
     *     document?.discardContentIfPossible()
     * }
     * ```
     *
     * The next view in a window lays out what the screen shows before it draws, and other threads
     * lay out the rest.
     *
     * If another thread still lays out a part of the text at the time of the call, that part gets its
     * exact height once the thread is done, but its lines go at once.
     *
     * A paragraph or a table too large to lay out in one frame keeps its lines. A document that no
     * view showed yet or that is closed stays as it is.
     */
    public fun discardContentIfPossible() {
        checkMainThread()
        if (view.get()?.isAttachedToWindow != true) core.discardLines()
    }

    /**
     * Frees the memory of the document at once and empties the view that shows it.
     *
     * Without this call, the memory stays in use until the garbage collector finds that the app let
     * go of the document, and until the app creates another one after that. Closing a document again
     * does nothing.
     */
    override fun close() {
        checkMainThread()
        endWait()
        preparation = null
        view.get()?.document = null
        core.close()
        wholeText = null
    }

    /**
     * Takes the document away from the view that shows it, and gives it to another one.
     *
     * The earlier view stops its animated pictures, which can run code of the app. That code can
     * give this view another loader or close the document.
     */
    internal fun moveTo(next: MarkdownView) {
        val earlier = view.get()
        view = WeakReference(next)
        earlier?.document = null
        if (next.document === this) {
            core.setImageLoader(next.imageLoader)
            core.highlighting.setHighlighter(next.codeHighlighter)
            core.setCodeBlockRenderers(next.codeBlockRenderers)
        }
    }

    /** Notes that a view shows the document no longer, unless another one does already. */
    internal fun leave(earlier: MarkdownView) {
        if (view.get() === earlier) view.clear()
    }

    /** Returns a text without the first half of an emoji at its end, and keeps that half. */
    private fun takeWholeEmoji(text: String): String {
        val end = if (text.lastOrNull()?.isHighSurrogate() == true) text.length - 1 else text.length
        firstHalf = text.substring(end)
        return text.substring(0, end)
    }

    /** Shows a text that the core read, whose blocks can take the place of others. */
    private fun showText(startsOver: Boolean) {
        if (startsOver) {
            endWait()
            cardOffsets.clear()
            view.get()?.startOver()
        }
        follow(core.hiddenStart)
    }

    private fun read(text: String) {
        view.get()?.beforeLayoutChange()
        val hiddenStart = core.append(text)
        wholeText = null
        follow(hiddenStart)
    }

    /**
     * Shows the text that the core read, and limits the time that text at its end stays hidden.
     *
     * @param hiddenStart The offset of the text that the core hides, or -1 when it hides none.
     */
    private fun follow(hiddenStart: Int) {
        holdBack(hiddenStart)
        view.get()?.onTextChanged()
        goOnPreparing()
    }

    private fun holdBack(hiddenStart: Int) {
        if (hiddenStart == waitingStart) return
        waitingStart = hiddenStart
        handler.removeCallbacks(endOfWait)
        if (hiddenStart >= 0) handler.postDelayed(endOfWait, LONGEST_WAIT)
    }

    /** Shows the text at the end that can still become a formula, after it waited long enough. */
    internal fun showWaitingText() {
        endWait()
        view.get()?.beforeLayoutChange()
        core.showWaitingText()
        view.get()?.onTextChanged()
        goOnPreparing()
    }

    /** Ends the wait, so that a later text that hides its end at the same offset starts another. */
    private fun endWait() {
        waitingStart = -1
        handler.removeCallbacks(endOfWait)
    }

    private companion object {
        /** The longest time in milliseconds that text stays hidden that can become a formula. */
        private const val LONGEST_WAIT = 400L
    }
}
