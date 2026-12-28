package com.example.markdown.benchmark

import android.os.Handler
import android.os.Looper
import android.view.Choreographer
import android.view.FrameMetrics
import android.view.Window
import kotlin.coroutines.Continuation
import kotlin.coroutines.resume
import kotlin.coroutines.suspendCoroutine

/** The times of a frame that the window drew, in nanoseconds. */
internal class Frame(metrics: FrameMetrics, val missingBefore: Int) {
    /** When the main thread started on the frame, which is the time that [nextFrame] returns. */
    val start = metrics.getMetric(FrameMetrics.VSYNC_TIMESTAMP)
    val total = metrics.getMetric(FrameMetrics.TOTAL_DURATION)

    /** When the frame was ready. */
    val end = metrics.getMetric(FrameMetrics.INTENDED_VSYNC_TIMESTAMP) + total
    val gpu = metrics.getMetric(FrameMetrics.GPU_DURATION)
    val layout = metrics.getMetric(FrameMetrics.LAYOUT_MEASURE_DURATION)

    /** The time of the main thread, from the input until it hands the frame to the render thread. */
    val mainThread =
        listOf(
            FrameMetrics.INPUT_HANDLING_DURATION,
            FrameMetrics.ANIMATION_DURATION,
            FrameMetrics.LAYOUT_MEASURE_DURATION,
            FrameMetrics.DRAW_DURATION,
        ).sumOf(metrics::getMetric)

    /** The time in which the render thread takes over the frame and the main thread waits. */
    val sync = metrics.getMetric(FrameMetrics.SYNC_DURATION)
    val isLate = total > metrics.getMetric(FrameMetrics.DEADLINE)
}

/** Collects the times of the frames of a window, which Android tells the app itself. */
internal class FrameMeter(private val window: Window) {
    private val frames = mutableListOf<Frame>()
    private var waiting: Continuation<Frame>? = null
    private val listener =
        Window.OnFrameMetricsAvailableListener { _, metrics, missing ->
            val frame = Frame(metrics, missing)
            frames += frame
            waiting?.resume(frame)
            waiting = null
        }

    init {
        window.addOnFrameMetricsAvailableListener(listener, Handler(Looper.getMainLooper()))
    }

    /** Stops the collection, because a window can live on after a turn. */
    fun close() = window.removeOnFrameMetricsAvailableListener(listener)

    /** Returns the first frame of the window. */
    suspend fun first(): Frame = frames.firstOrNull() ?: suspendCoroutine { waiting = it }

    /**
     * Returns the frames that started within a time.
     *
     * Android reports a frame only after it is ready, but in order. So this draws until it hears of
     * a frame from after the time.
     */
    suspend fun framesBetween(start: Long, end: Long): List<Frame> {
        while (frames.none { it.start >= end }) {
            window.decorView.invalidate()
            nextFrame()
        }
        return frames.filter { it.start in start..<end }
    }
}

/** Returns what some frames say, for a result. */
internal fun List<Frame>.results(): Map<String, Any> =
    mapOf(
        "frames" to size,
        "lateFrames" to count(Frame::isLate),
        "missingFrames" to sumOf(Frame::missingBefore),
        "frameMilliseconds" to map(Frame::total).summary(),
        "mainThreadMilliseconds" to map(Frame::mainThread).summary(),
        "syncMilliseconds" to map(Frame::sync).summary(),
        "gpuMilliseconds" to map(Frame::gpu).summary(),
        "gapMilliseconds" to zipWithNext { earlier, later -> later.start - earlier.start }.summary(),
    )

/**
 * Returns the time from each step of a motion until the last frame before the next step, without
 * the last step.
 *
 * Nothing else changes the window in between. The last frame shows what the last layout job
 * prepared, which can also lie next to the screen.
 */
internal fun List<Frame>.timesUntilLastFrame(steps: List<Long>): List<Long> =
    steps.zipWithNext().mapNotNull { (step, next) ->
        lastOrNull { it.start in step..<next }?.let { it.end - step }
    }

/** Waits for the next frame, and returns its time in nanoseconds. */
internal suspend fun nextFrame(): Long =
    suspendCoroutine { continuation ->
        Choreographer.getInstance().postFrameCallback(continuation::resume)
    }

/** Waits for some milliseconds without blocking the main thread. */
internal suspend fun pause(milliseconds: Long) =
    suspendCoroutine { continuation ->
        Handler(Looper.getMainLooper()).postDelayed({ continuation.resume(Unit) }, milliseconds)
    }
