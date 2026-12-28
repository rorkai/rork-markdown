package com.rork.markdown

import android.os.Handler
import android.os.Looper
import com.rork.markdown.core.CoreDocument
import com.rork.markdown.core.checkMainThread
import com.rork.markdown.drawing.CardOffsets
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
 * A document holds no `Context`, so an app can keep it in a `ViewModel` while the screen turns, and
 * the next view can show the reader the same line, as [MarkdownView] explains. The width and the
 * look of the text come from the view, and one view at a time shows a document.
 *
 * Every call belongs on the main thread, and a call on another thread throws an
 * [IllegalStateException].
 *
 * @param text The start of the text, to which [append] adds more.
 */
public class MarkdownDocument @JvmOverloads constructor(text: String = "") : AutoCloseable {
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

    /** Where the reader scrolled the wide tables to, also for the next view of the document. */
    internal val cardOffsets = CardOffsets()

    /** The first half of an emoji whose other half has not come yet, or an empty text. */
    private var firstHalf = ""

    /** The offset of the text that stays hidden for now, or -1 when no text waits. */
    private var waitingStart = -1

    /** Whether [finish] ended the text. */
    public var isFinished: Boolean = false
        get() {
            checkMainThread()
            return field
        }
        private set

    init {
        checkMainThread()
        core = CoreDocument { view.get()?.onLayoutChanged() }
        append(text)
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
        val joined = firstHalf + text
        val end = if (joined.lastOrNull()?.isHighSurrogate() == true) joined.length - 1 else joined.length
        firstHalf = joined.substring(end)
        read(joined.substring(0, end))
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
        read(firstHalf)
        firstHalf = ""
        handler.removeCallbacks(endOfWait)
        core.finish()
        isFinished = true
        view.get()?.onTextChanged()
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
        handler.removeCallbacks(endOfWait)
        view.get()?.document = null
        core.close()
    }

    /** Takes the document away from the view that shows it, and gives it to another one. */
    internal fun moveTo(next: MarkdownView) {
        val earlier = view.get()
        view = WeakReference(next)
        earlier?.document = null
    }

    /** Notes that a view shows the document no longer, unless another one does already. */
    internal fun leave(earlier: MarkdownView) {
        if (view.get() === earlier) view.clear()
    }

    /** Reads more of the text, and limits the time that text at its end stays hidden. */
    private fun read(text: String) {
        val start = core.append(text)
        if (start != waitingStart) {
            waitingStart = start
            handler.removeCallbacks(endOfWait)
            if (start >= 0) handler.postDelayed(endOfWait, LONGEST_WAIT)
        }
        view.get()?.onTextChanged()
    }

    /** Shows the text at the end that can still become a formula, after it waited long enough. */
    internal fun showWaitingText() {
        core.showWaitingText()
        view.get()?.onTextChanged()
    }

    private companion object {
        /** The longest time in milliseconds that text stays hidden that can become a formula. */
        private const val LONGEST_WAIT = 400L
    }
}
