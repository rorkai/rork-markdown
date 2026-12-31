package com.rork.markdown.core

import java.lang.ref.Reference

/**
 * A long text that another thread reads for a document, or a part of the text that it lays out.
 *
 * It shares nothing with the document that changes. The document can therefore change, close or be
 * lost to the garbage collector while the job runs. One thread at a time uses a job.
 */
internal class CoreJob(address: Long) : AutoCloseable {
    private val job = CoreObject(this, address, CoreLibrary::jobFree)
    private var failure: Throwable? = null

    /** Does the work until the document has no use for it any more. */
    fun run() {
        failure = runCatching { call(CoreLibrary::jobRun) }.exceptionOrNull()
    }

    /**
     * Calls the core with the address of the job, after it ran.
     *
     * It throws what [run] failed with, on the thread that uses the result.
     */
    fun <T> use(work: (Long) -> T): T {
        failure?.let { throw it }
        return call(work)
    }

    /** Frees the job and its results, which can take long. Closing it again does nothing. */
    override fun close() {
        job.close()
    }

    private inline fun <T> call(work: (Long) -> T): T {
        try {
            return work(job.requireAddress())
        } finally {
            Reference.reachabilityFence(this)
        }
    }
}
