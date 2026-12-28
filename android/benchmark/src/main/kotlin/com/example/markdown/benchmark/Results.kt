package com.example.markdown.benchmark

import android.util.Log
import org.json.JSONObject
import kotlin.math.ceil
import kotlin.math.roundToLong

/** Writes the results to the log, from which `android/scripts/benchmark.sh` reads them. */
internal object Results {
    /** Why a run stops when Android makes a window again that nobody turned. */
    const val CHANGED_SETTINGS = "The settings of the phone changed during a measurement."

    private const val TAG = "Benchmark"

    /** Writes a result of a group, with values that JSON knows. */
    fun add(group: String, values: Map<String, Any>) {
        Log.i(TAG, "BENCHMARK ${JSONObject(mapOf("group" to group) + values)}")
    }

    /** Asks the script to measure the memory of the app, with what its graphics take. */
    fun askForMemory(state: String) {
        Log.i(TAG, "MEMORY $state")
    }

    /** Tells the script that all groups are done. */
    fun finish() {
        Log.i(TAG, "FINISHED")
    }

    /** Tells the script why the run stops, which then removes the app. */
    fun fail(reason: String) {
        Log.i(TAG, "FAILED $reason")
    }
}

/**
 * Returns the median, the 95th percentile and the longest of some times, in milliseconds.
 *
 * The result is a JSON `null` when there are no times.
 */
internal fun List<Long>.summary(): Any {
    if (isEmpty()) return JSONObject.NULL
    val sorted = sorted()
    val at = { share: Double ->
        val index = (ceil(share * sorted.size).toInt() - 1).coerceAtLeast(0)
        (sorted[index] / 10_000.0).roundToLong() / 100.0
    }
    return JSONObject(mapOf("median" to at(0.5), "p95" to at(0.95), "longest" to at(1.0)))
}

/** Returns how long some work takes, in nanoseconds. */
internal inline fun time(work: () -> Unit): Long {
    val start = System.nanoTime()
    work()
    return System.nanoTime() - start
}
