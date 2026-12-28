package com.rork.markdown.core

import android.os.Handler
import android.os.Looper
import android.os.Process
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.ThreadPoolExecutor
import java.util.concurrent.TimeUnit

/** The threads that lay out text while the main thread draws. */
internal interface LayoutWorkers {
    /** Runs some work on another thread. */
    fun run(work: () -> Unit)

    /** Runs some work on another thread and then [followUp] on the main thread. */
    fun run(work: () -> Unit, followUp: () -> Unit)
}

/**
 * The threads that all documents share.
 *
 * There are two, so that a long document does not hold up another one. They start with the first
 * work and end after ten seconds without any. They yield to the main thread, but a fast scroll
 * waits for them, so they do not have the priority of background work.
 */
internal object SharedLayoutWorkers : LayoutWorkers {
    private const val THREAD_COUNT = 2
    private const val IDLE_SECONDS = 10L

    private val mainThread = Handler.createAsync(Looper.getMainLooper())
    private val threads =
        ThreadPoolExecutor(
            THREAD_COUNT,
            THREAD_COUNT,
            IDLE_SECONDS,
            TimeUnit.SECONDS,
            LinkedBlockingQueue(),
            ::thread,
        ).apply { allowCoreThreadTimeOut(true) }

    override fun run(work: () -> Unit) {
        threads.execute(work)
    }

    override fun run(work: () -> Unit, followUp: () -> Unit) {
        threads.execute {
            work()
            mainThread.post(followUp)
        }
    }

    private fun thread(work: Runnable): Thread {
        val priority = Process.THREAD_PRIORITY_DEFAULT + Process.THREAD_PRIORITY_LESS_FAVORABLE
        return Thread(
            {
                Process.setThreadPriority(priority)
                work.run()
            },
            "MarkdownLayout",
        )
    }
}
