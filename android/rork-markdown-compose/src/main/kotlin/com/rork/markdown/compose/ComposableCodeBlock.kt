package com.rork.markdown.compose

import android.content.Context
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.node.RootForTest
import androidx.compose.ui.platform.AbstractComposeView
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import com.rork.markdown.InternalMarkdownApi
import com.rork.markdown.MarkdownCode
import com.rork.markdown.MarkdownCodeBlockRenderer
import com.rork.markdown.MarkdownStreamingCodeBlockRenderer
import com.rork.markdown.views.WindowRenderer

/**
 * Shows the blocks of code in a language with a composable, such as a chart that a block describes.
 *
 * ```kotlin
 * val charts = composableCodeBlock("chart") { code -> ChartCard(parseSeries(code.text)) }
 *
 * Markdown(note.document, codeBlockRenderers = listOf(charts))
 * ```
 *
 * The composable takes the place of the whole block. It gets the width of the block and can have any
 * height, also another one later. The values of a `CompositionLocalProvider` around the text, such as
 * the colors of a `MaterialTheme`, reach it.
 *
 * It leaves the composition when its block is far from the screen, and starts over when the block
 * comes back. What has to outlive that, such as whether a part of a chart is open, belongs into state
 * of the app. While the code of a block changes, the composable stays, so what it remembers from the
 * code needs the code as a key.
 *
 * Two renderers are equal when their languages, their kinds and their [content] are. An app needs no
 * `remember` for one that it creates in a composable, because Compose keeps the lambda. A lambda that
 * captures another value is another one, though, and all of its blocks then start over. It is better
 * to read a value that changes often from a `State` in the content.
 *
 * A text without a window, such as one that an app draws into a picture, shows the built-in block.
 *
 * @param language The first word after the fence of the blocks to show.
 * @param isStreaming Whether the composable shows a block from its first line on. It then gets all of
 *   the code so far each time more arrives, at most once in a frame. Otherwise the built-in block
 *   shows the code until it has ended. In a long block, a [MarkdownStreamingCodeBlockRenderer] is
 *   faster, because its view gets only what is new.
 * @param content Shows the code of one block.
 */
public fun composableCodeBlock(
    language: String,
    isStreaming: Boolean = false,
    content: @Composable (code: MarkdownCode) -> Unit,
): MarkdownCodeBlockRenderer<*> =
    if (isStreaming) StreamingComposableRenderer(language, content)
    else ComposableRenderer(language, content)

@OptIn(InternalMarkdownApi::class)
private open class ComposableRenderer(
    private val language: String,
    private val content: @Composable (MarkdownCode) -> Unit,
) : MarkdownCodeBlockRenderer<ComposableCodeView>, WindowRenderer {
    override fun drawsBlocks(language: String?): Boolean = language == this.language

    override fun onCreateView(context: Context): ComposableCodeView =
        ComposableCodeView(context, content)

    override fun onBindView(view: ComposableCodeView, code: MarkdownCode) = view.show(code)

    /**
     * Ends the composition, so that the next block starts without the state of this one.
     *
     * A `RecyclerView` around the text would otherwise keep it alive.
     */
    override fun onViewRecycled(view: ComposableCodeView) = view.disposeComposition()

    override fun equals(other: Any?): Boolean =
        other is ComposableRenderer && other.javaClass == javaClass &&
            other.language == language && other.content == content

    override fun hashCode(): Int = 31 * language.hashCode() + content.hashCode()
}

private class StreamingComposableRenderer(
    language: String,
    content: @Composable (MarkdownCode) -> Unit,
) : ComposableRenderer(language, content), MarkdownStreamingCodeBlockRenderer<ComposableCodeView> {
    override fun onAppendCode(view: ComposableCodeView, code: String) = view.append(code)
}

/** The view that shows a block of code with a composable. */
private class ComposableCodeView(
    context: Context,
    private val content: @Composable (MarkdownCode) -> Unit,
) : AbstractComposeView(context) {
    private var code by mutableStateOf<MarkdownCode?>(null)

    fun show(code: MarkdownCode) {
        this.code = code
    }

    fun append(text: String) {
        code = code?.let { MarkdownCode(it.text + text, it.language) }
    }

    @Composable
    override fun Content() {
        code?.let { content(it) }
    }

    /**
     * Returns whether something in the composable takes the focus of a keyboard.
     *
     * The view of Compose says so of itself whatever it shows, and a key would then end there.
     */
    override fun hasFocusable(): Boolean {
        val root = getChildAt(0) as? RootForTest ?: return false
        return super.hasFocusable() && root.semanticsOwner.unmergedRootSemanticsNode.takesFocus()
    }

    /** Only what can have the focus tells whether it has it. */
    private fun SemanticsNode.takesFocus(): Boolean =
        SemanticsProperties.Focused in config && SemanticsProperties.Disabled !in config ||
            children.any { it.takesFocus() }
}
