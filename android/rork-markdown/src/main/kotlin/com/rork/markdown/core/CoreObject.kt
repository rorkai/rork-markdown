package com.rork.markdown.core

import java.lang.ref.PhantomReference
import java.lang.ref.Reference
import java.lang.ref.ReferenceQueue
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicLong

/**
 * The address of a Rust object, which frees the object once.
 *
 * [close] frees it at once. Without that, the object stays until the garbage collector reports the
 * [owner] as unreachable and another object is created, which then frees it on its own thread. A
 * Rust object must therefore allow that another thread frees it.
 */
internal class CoreObject(
    owner: Any,
    address: Long,
    private val free: (Long) -> Unit,
) : PhantomReference<Any>(owner, unreachable), AutoCloseable {
    private val address = AtomicLong(address)

    /** Whether nothing freed the object yet. */
    val isOpen: Boolean
        get() = address.get() != 0L

    init {
        open.add(this)
        while (true) {
            val next = unreachable.poll() ?: break
            (next as CoreObject).close()
        }
        Reference.reachabilityFence(owner)
    }

    /**
     * Returns the address.
     *
     * The caller keeps the owner reachable until the core returns, with `reachabilityFence`.
     *
     * @throws IllegalStateException The object was closed.
     */
    fun requireAddress(): Long {
        val address = address.get()
        check(address != 0L) { "The object was closed." }
        return address
    }

    /** Frees the Rust object, and does nothing the next time. */
    override fun close() {
        val address = address.getAndSet(0)
        if (address != 0L) {
            open.remove(this)
            clear()
            free(address)
        }
    }

    private companion object {
        val unreachable = ReferenceQueue<Any>()

        /** Keeps each reference until it is closed, because a queue never gets a lost one. */
        val open: MutableSet<CoreObject> = ConcurrentHashMap.newKeySet()
    }
}
