package com.rork.markdown.core

import java.lang.ref.Reference

/**
 * A part of a document that another thread lays out.
 *
 * It shares nothing with the document that changes. The document can therefore change, close or be
 * lost to the garbage collector while the job runs. One thread at a time uses a job.
 */
internal class LayoutJob(address: Long) : AutoCloseable {
    private val job = CoreObject(this, address, CoreLibrary::jobFree)
    private var failure: Throwable? = null

    /** Lays out the text until the document has no use for it any more. */
    fun run() {
        failure = runCatching { call(CoreLibrary::jobRun) }.exceptionOrNull()
    }

    /**
     * Calls the core with the address of the job, after it ran.
     *
     * It throws what [run] failed with, on the thread that uses the result.
     */
    fun use(work: (Long) -> Unit) {
        failure?.let { throw it }
        call(work)
    }

    /** Frees the job and its results, which can take long. Closing it again does nothing. */
    override fun close() {
        job.close()
    }

    private inline fun call(work: (Long) -> Unit) {
        try {
            work(job.requireAddress())
        } finally {
            Reference.reachabilityFence(this)
        }
    }
}
