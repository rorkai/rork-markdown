package com.rork.markdown

import android.view.View
import android.view.ViewGroup
import android.widget.ListView
import android.widget.ScrollView
import androidx.core.widget.NestedScrollView
import androidx.recyclerview.widget.RecyclerView
import com.rork.markdown.drawing.Drawing.Layer
import java.nio.ByteBuffer
import kotlin.test.assertEquals

/** The kind of a run of glyphs in a drawing, as `DrawingPlayer` reads it. */
private const val GLYPHS = 0

/** The scrolling views that tests put around a text. */
private val SCROLLING_VIEWS =
    listOf(ScrollView::class, NestedScrollView::class, ListView::class, RecyclerView::class)

/**
 * Scrolls into a paragraph of [numberedText], and returns the first word of the first whole line
 * that the reader sees. The text needs its exact heights before.
 *
 * Two lines of the paragraph lie above that line, and the lower one shows in part. A test
 * follows only its first word, because the other words can move to other lines at another
 * width.
 *
 * @param quarters How far down in the numbers the line lies, where 4 is their last line.
 */
internal fun TestScreen<*>.scrollToNumber(
    view: MarkdownView,
    quarters: Int = 3,
    parent: ViewGroup = scrollView,
): List<Int> {
    val lines = onScreen { view.words().entries.groupBy({ it.value }, { it.key }) }
    val baselines = lines.keys.sorted()
    val lineHeight = baselines.zipWithNext { upper, lower -> lower - upper }.min()
    val paragraphs = baselines.windowed(3).filter { it[2] - it[0] == 2 * lineHeight }
    val baseline = paragraphs[(paragraphs.size - 1) * quarters / 4].last()
    val top = view.textTop + baseline - lineHeight * 5 / 4
    frame {
        when (parent) {
            is ListView -> {
                var distance = view.top + top - parent.paddingTop
                while (distance != 0) {
                    val step = distance.coerceIn(-parent.height / 2, parent.height / 2)
                    parent.scrollListBy(step)
                    distance -= step
                }
            }
            is RecyclerView -> parent.scrollBy(0, view.top + top)
            else -> parent.scrollTo(0, view.top + top)
        }
    }
    return lines.getValue(baseline).first()
}

/** Returns how far the baseline of a word lies below the top of the scrolling view around it. */
internal fun MarkdownView.distanceToTop(word: List<Int>): Int =
    textStart() + words().getValue(word)

/** Returns how far the text starts below the top of the scrolling view around it. */
internal fun MarkdownView.textStart(): Int {
    val parents = generateSequence(parent as View) { it.parent as? View }
    val scrollView = parents.first { parent -> SCROLLING_VIEWS.any { it.isInstance(parent) } }
    val tops =
        listOf(this, scrollView).map { IntArray(2).also(it::getLocationInWindow).last() }
    return tops[0] - tops[1] + textTop
}

/**
 * Returns the baselines of the numbers in [numberedText], each by the glyphs of its digits.
 *
 * It leaves out the other words, because they repeat.
 */
internal fun MarkdownView.words(): Map<List<Int>, Int> {
    val core = document!!.core
    val words = mutableListOf<Pair<List<Int>, Int>>()
    for (fragment in core.allPlaces()) {
        for ((baseline, glyphs) in core.drawing(fragment)[Layer.CONTENT].lines()) {
            words += glyphs.chunked(6).map { it.take(5) to fragment.top + baseline }
        }
    }
    return words
        .groupBy({ it.first }, { it.second })
        .filterValues { it.size == 1 }
        .mapValues { it.value.single() }
}

/** Returns the glyphs of each line in a drawing that holds nothing else, by their baseline. */
private fun ByteBuffer.lines(): Map<Int, List<Int>> {
    val lines = mutableMapOf<Int, List<Int>>()
    while (hasRemaining()) {
        assertEquals(GLYPHS, getInt())
        repeat(2) { getInt() }
        val ids = List(getInt()) { getInt() }
        val baselines = ids.map { getFloat().let { getFloat().toInt() } }
        for ((baseline, line) in baselines.zip(ids).groupBy({ it.first }, { it.second })) {
            lines[baseline] = lines[baseline].orEmpty() + line
        }
    }
    return lines
}

/** Returns how far down each text moved that the screen showed both before and after. */
internal fun <Text> moves(before: Map<Text, Int>, after: Map<Text, Int>): Set<Int> =
    after.keys.intersect(before.keys).map { after[it]!! - before[it]!! }.toSet()
