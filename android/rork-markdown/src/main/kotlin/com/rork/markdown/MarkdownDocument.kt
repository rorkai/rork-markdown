package com.rork.markdown

import android.os.Handler
import android.os.Looper
import com.rork.markdown.core.CoreLibrary
import com.rork.markdown.core.CoreObject
import com.rork.markdown.core.checkMainThread
import com.rork.markdown.drawing.DocumentPlaces
import com.rork.markdown.text.DocumentStyle
import com.rork.markdown.text.FontState
import java.lang.ref.Reference
import java.lang.ref.WeakReference
import java.nio.ByteBuffer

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
 * A document holds no `Context`, so an app can keep it in a `ViewModel` while the screen turns. The
 * width and the look of the text come from the view, and one view at a time shows a document.
 *
 * Every call belongs on the main thread, and a call on another thread throws an
 * [IllegalStateException].
 *
 * @param text The start of the text, to which [append] adds more.
 */
public class MarkdownDocument @JvmOverloads constructor(text: String = "") : AutoCloseable {
    private val document: CoreObject
    private val handler = Handler(Looper.getMainLooper())
    private val endOfWait = Runnable(::showWaitingText)

    /** The view that shows the document, which a document in a `ViewModel` can outlive. */
    private var view = WeakReference<MarkdownView>(null)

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
        document = CoreObject(this, CoreLibrary.documentCreate(), CoreLibrary::documentFree)
        append(text)
    }

    /**
     * Adds a piece to the end of the text.
     *
     * A piece can end anywhere, even between the two halves of an emoji. The view shows the new
     * text in its next frame. When the end of the text can still become a formula, as after a `$`,
     * the view holds it back for a moment.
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
        requireOpen()
        if (isFinished) return
        read(firstHalf)
        firstHalf = ""
        handler.removeCallbacks(endOfWait)
        call(CoreLibrary::documentFinish)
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
        document.close()
    }

    /** Throws an [IllegalStateException] when the document is closed. */
    internal fun requireOpen() {
        document.requireAddress()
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

    /** Lays out the text at a width in pixels, and returns its height in pixels. */
    internal fun layout(fonts: FontState, style: DocumentStyle, width: Int): Int =
        call { document ->
            fonts.call { CoreLibrary.documentLayout(document, it, style.numbers, width) }
        }

    /** Returns where the fragments of the latest layout lie. */
    internal fun places(): DocumentPlaces = DocumentPlaces(call(CoreLibrary::documentPlaces))

    /** Returns what a fragment of the latest layout draws. */
    internal fun drawing(fragment: DocumentPlaces.Fragment): ByteBuffer =
        ByteBuffer.wrap(
            call { CoreLibrary.documentDrawing(it, fragment.serial, fragment.top) },
        )

    /** Reads more of the text, and limits the time that text at its end stays hidden. */
    private fun read(text: String) {
        val start = call { CoreLibrary.documentAppend(it, text.encodeToByteArray()) }
        if (start != waitingStart) {
            waitingStart = start
            handler.removeCallbacks(endOfWait)
            if (start >= 0) handler.postDelayed(endOfWait, LONGEST_WAIT)
        }
        view.get()?.onTextChanged()
    }

    /** Shows the text at the end that can still become a formula, after it waited long enough. */
    internal fun showWaitingText() {
        call(CoreLibrary::documentShowWaitingText)
        view.get()?.onTextChanged()
    }

    /**
     * Calls the core, which needs the main thread because no other call may use the document then.
     */
    private inline fun <T> call(work: (Long) -> T): T {
        checkMainThread()
        try {
            return work(document.requireAddress())
        } finally {
            Reference.reachabilityFence(this)
        }
    }

    private companion object {
        /** The longest time in milliseconds that text stays hidden that can become a formula. */
        private const val LONGEST_WAIT = 400L
    }
}
