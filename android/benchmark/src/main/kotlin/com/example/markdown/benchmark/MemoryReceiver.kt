package com.example.markdown.benchmark

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import kotlin.coroutines.Continuation
import kotlin.coroutines.resume
import kotlin.coroutines.suspendCoroutine

/**
 * Lets the benchmark go on once the script has measured the memory of the app.
 *
 * Only a sender that may dump the state of the system reaches it, as the shell of adb does.
 */
class MemoryReceiver : BroadcastReceiver() {
    /** Resumes the measurement that waits for the script, if there is one. */
    override fun onReceive(context: Context, intent: Intent) {
        val continuation = waiting
        waiting = null
        continuation?.resume(Unit)
    }

    internal companion object {
        private var waiting: Continuation<Unit>? = null

        /** Asks the script for the memory, and returns once it answered. */
        suspend fun measure(state: String) =
            suspendCoroutine { continuation ->
                waiting = continuation
                Results.askForMemory(state)
            }
    }
}
