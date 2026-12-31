package com.rork.markdown

import android.content.Context
import android.view.View

/**
 * Shows blocks of code in views of the app, such as a chart that a block describes.
 *
 * The view of the app takes the place of the whole block once the block has ended, with its
 * background and the row above the code. While the code still arrives, the built-in block shows it,
 * unless the renderer is a [MarkdownStreamingCodeBlockRenderer].
 *
 * ```kotlin
 * object ChartRenderer : MarkdownCodeBlockRenderer<ChartView> {
 *     override fun drawsBlocks(language: String?) = language == "chart"
 *
 *     override fun onCreateView(context: Context) = ChartView(context)
 *
 *     override fun onBindView(view: ChartView, code: MarkdownCode) {
 *         view.series = parseSeries(code.text)
 *     }
 * }
 *
 * markdownView.codeBlockRenderers = listOf(ChartRenderer)
 * ```
 *
 * The view is as wide as the built-in block and as high as it wants to be, or as its layout
 * parameters say. It can ask for another height at any time with [View.requestLayout], for example
 * after it loaded something. The text below then moves, and a reader who is there keeps their line.
 *
 * Only the blocks near the screen have a view. One that leaves the screen shows another block later,
 * as in a `RecyclerView`. It stays as long as something in it has the focus or
 * [transient state][View.hasTransientState].
 *
 * The reader cannot select the code of such a block, and a copy of the text leaves it out. A screen
 * reader reads what the view says about itself, or the code when it says nothing. A keyboard goes
 * through the views that take its focus in the order of the text.
 *
 * All methods run on the main thread. None of them may change the text or the [MarkdownView] that
 * shows it.
 *
 * @param V The type of the views.
 */
public interface MarkdownCodeBlockRenderer<V : View> {
    /**
     * Returns whether the renderer draws the blocks in a language, which are all blocks unless the
     * app overrides this.
     *
     * The answer for a language has to stay the same. It is needed while the text is read, so it
     * should come at once.
     *
     * @param language The first word after the fence, such as `chart`, or `null` without one. A text
     *   from someone else can have any word there, in any case.
     */
    public fun drawsBlocks(language: String?): Boolean = true

    /**
     * Returns a new view, which gets its first code right after that.
     *
     * @param context The context of the [MarkdownView].
     */
    public fun onCreateView(context: Context): V

    /**
     * Shows some code in a view.
     *
     * The view can have shown other code before. The call comes at most once in a frame for each
     * block, with all of its code.
     */
    public fun onBindView(view: V, code: MarkdownCode)

    /**
     * Lets go of what a view holds for its block, because the view leaves the text.
     *
     * It can show another block later, for which [onBindView] runs again.
     */
    public fun onViewRecycled(view: V) {}
}
