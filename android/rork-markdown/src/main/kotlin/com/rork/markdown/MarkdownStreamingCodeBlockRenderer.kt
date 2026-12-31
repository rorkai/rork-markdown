package com.rork.markdown

import android.view.View

/**
 * Shows blocks of code in views of the app while the code still arrives, such as the output of a
 * program.
 *
 * The view shows its block from the first line on, so the reader never sees the built-in one. It
 * gets the code so far with [onBindView], and after that only what is new with [onAppendCode].
 *
 * ```kotlin
 * object LogRenderer : MarkdownStreamingCodeBlockRenderer<LogView> {
 *     override fun drawsBlocks(language: String?) = language == "log"
 *
 *     override fun onCreateView(context: Context) = LogView(context)
 *
 *     override fun onBindView(view: LogView, code: MarkdownCode) {
 *         view.setText(code.text)
 *     }
 *
 *     override fun onAppendCode(view: LogView, code: String) {
 *         view.append(code)
 *     }
 * }
 * ```
 *
 * The [MarkdownView] measures the view again after each of these calls. In a long block, a view that
 * lays out only its new lines keeps the time of a frame short.
 *
 * All else is as for a [MarkdownCodeBlockRenderer]. A chart or another view that cannot show half of
 * its code is better off with that one.
 *
 * @param V The type of the views.
 */
public interface MarkdownStreamingCodeBlockRenderer<V : View> : MarkdownCodeBlockRenderer<V> {
    /**
     * Shows code that arrived at the end of the block.
     *
     * The pieces follow the code of [onBindView] without anything between them. The line feed before
     * a line arrives with the first piece of that line.
     *
     * The call comes at most once in a frame for each block. In rare cases, new text changes the code
     * before its end. [onBindView] then runs in place of this call and gets all of the code again.
     *
     * @param code What is new, which is never empty.
     */
    public fun onAppendCode(view: V, code: String)
}
