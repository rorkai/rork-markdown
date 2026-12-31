package com.rork.markdown.highlight

import com.rork.markdown.MarkdownCodeHighlighter
import com.rork.markdown.core.CoreDocument
import java.lang.ref.WeakReference

/**
 * The calls of the highlighter for the code of a document.
 *
 * The core decides which code needs a call and when. Every function belongs on the main thread.
 *
 * @param onColorsChanged Runs after some code got other colors, which it shows after its next
 *   layout.
 * @param onIdle Runs after the last call that waited.
 */
internal class CodeHighlighting(
    private val document: CoreDocument,
    private val onColorsChanged: () -> Unit,
    private val onIdle: () -> Unit,
) {
    /** The thread for the calls, which a test replaces to decide when they run. */
    var thread: HighlightThread = SharedHighlightThread

    /**
     * The highlighter of the view that shows the document, which a document in a `ViewModel` can
     * outlive.
     */
    private var highlighter = WeakReference<MarkdownCodeHighlighter>(null)
    private var isOn = false

    /**
     * The call that the thread has or waits for.
     *
     * There is only one at a time, so a slow highlighter leaves no calls behind for a text that the
     * app replaced or closed, and other documents get their turn in between.
     */
    private var current: HighlightCall? = null

    /** Whether the thread has a call or waits for one. */
    val isBusy: Boolean
        get() = current != null

    /**
     * Colors code with a highlighter from the next [start] on, or shows it in the color of the style
     * for `null`.
     *
     * @return Whether anything changes, which it does not with an equal highlighter.
     */
    fun setHighlighter(next: MarkdownCodeHighlighter?): Boolean {
        val isSame = if (next == null) !isOn else isOn && next == highlighter.get()
        highlighter = WeakReference(next)
        if (isSame) return false
        isOn = next != null
        stop()
        document.highlightCode(isOn)
        return true
    }

    /**
     * Calls the highlighter for one block after the other until no code needs it.
     *
     * A call that waits keeps no document alive that the app dropped without closing it.
     */
    fun start() {
        if (current != null || !document.isOpen) return
        val highlighter = highlighter.get() ?: return
        val address = document.takeHighlight() ?: return
        val call = HighlightCall(address, highlighter)
        current = call
        val owner = WeakReference(this)
        thread.run(call::run) { owner.get()?.finish(call) ?: call.close() }
    }

    private fun finish(call: HighlightCall) {
        current = null
        show(call)
        start()
        if (!isBusy) onIdle()
    }

    /** Shows the colors of a call, and lets the block have the next one after a pause. */
    private fun show(call: HighlightCall) {
        if (document.isOpen && document.showHighlight(call)) onColorsChanged()
        val owner = WeakReference(this)
        thread.runLater(call.milliseconds) { call.use { owner.get()?.endPause(it) } }
    }

    private fun endPause(call: HighlightCall) {
        if (!document.isOpen) return
        document.endPause(call)
        start()
    }

    /** Skips the call that waits for the thread. */
    fun stop() {
        current?.isStopped = true
    }
}
