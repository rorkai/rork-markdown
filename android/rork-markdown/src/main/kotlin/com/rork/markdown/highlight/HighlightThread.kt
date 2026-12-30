package com.rork.markdown.highlight

import android.os.Handler
import android.os.Looper
import android.os.Process
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit

/** The thread that calls the highlighters of an app. */
internal interface HighlightThread {
    /** Runs some work on the thread and then [followUp] on the main thread. */
    fun run(work: () -> Unit, followUp: () -> Unit)

    /** Runs some work on the main thread after a time. */
    fun runLater(milliseconds: Long, work: () -> Unit)
}

/**
 * The thread that all documents share.
 *
 * It is not one of those that lay out text, so a slow highlighter holds up no text. It starts with
 * the first call and ends after ten seconds without any. The layout comes before the colors, so it
 * has the priority of background work.
 */
internal object SharedHighlightThread : HighlightThread {
    private const val IDLE_SECONDS = 10L

    private val mainThread = Handler.createAsync(Looper.getMainLooper())
    private val thread =
        ThreadPoolExecutor(
            1,
            1,
            IDLE_SECONDS,
            TimeUnit.SECONDS,
            LinkedBlockingQueue(),
            ::thread,
        ).apply { allowCoreThreadTimeOut(true) }

    override fun run(work: () -> Unit, followUp: () -> Unit) {
        thread.execute {
            work()
            mainThread.post(followUp)
        }
    }

    override fun runLater(milliseconds: Long, work: () -> Unit) {
        mainThread.postDelayed(work, milliseconds)
    }

    private fun thread(work: Runnable): Thread =
        Thread(
            {
                Process.setThreadPriority(Process.THREAD_PRIORITY_BACKGROUND)
                work.run()
            },
            "MarkdownHighlighter",
        )
}
