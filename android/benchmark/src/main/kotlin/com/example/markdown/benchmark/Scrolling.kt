package com.example.markdown.benchmark

import android.view.ViewGroup
import android.widget.ScrollView
import kotlin.random.Random

/** Something that moves the text in a window, one step before each frame. */
internal fun interface Motion {
    /** Makes the next step, for a frame at a time in nanoseconds. */
    fun step(time: Long)
}

/** Flings through a text to its end and back, one fling after the other. */
internal class Fling(private val scrollView: ScrollView) : Motion {
    private val velocity = (5_000 * scrollView.resources.displayMetrics.density).toInt()
    private var direction = 1
    private var place = -1
    private var restingFrames = 0

    override fun step(time: Long) {
        restingFrames = if (scrollView.scrollY == place) restingFrames + 1 else 0
        place = scrollView.scrollY
        if (restingFrames < 2) return
        restingFrames = 0
        if (!scrollView.canScrollVertically(direction)) direction = -direction
        scrollView.fling(direction * velocity)
    }
}

/** Jumps to a far place twice a second, to the same share of the text in every view. */
internal class Jumps(private val scrollView: ScrollView) : Motion {
    private val random = Random(1)
    private var next = 0L

    /** When each jump started, in the time of `System.nanoTime`. */
    val times = mutableListOf<Long>()

    override fun step(time: Long) {
        if (time < next) return
        next = time + 500_000_000
        times += time
        val content = (scrollView as ViewGroup).getChildAt(0)
        val range = maxOf(0, content.height - scrollView.height)
        scrollView.scrollTo(0, (random.nextDouble() * range).toInt())
    }
}

/**
 * Adds 500 characters a second to the text, and follows its end.
 *
 * A late frame adds what was due by then, so a slow view gets as much text as a fast one.
 */
internal class Stream(
    private val scrollView: ScrollView,
    private val text: String,
    private val append: (String) -> Unit,
) : Motion {
    private var start: Long? = null
    private var length = 0

    override fun step(time: Long) {
        val start = start ?: time.also { start = it }
        val due = ((time - start) / 80_000_000 + 1).toInt() * 40
        if (due > length && length < text.length) {
            append(text.substring(length, minOf(due, text.length)))
            length = due
        }
        scrollView.scrollTo(0, (scrollView as ViewGroup).getChildAt(0).height)
    }
}
