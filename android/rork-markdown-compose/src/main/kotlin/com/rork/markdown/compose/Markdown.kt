package com.rork.markdown.compose

import android.net.Uri
import android.view.View
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.gestures.ScrollableState
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.toComposeRect
import androidx.compose.ui.layout.layout
import androidx.compose.ui.layout.onPlaced
import androidx.compose.ui.platform.AndroidUriHandler
import androidx.compose.ui.platform.LocalInspectionMode
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.UriHandler
import androidx.compose.ui.viewinterop.AndroidView
import com.rork.markdown.InternalMarkdownApi
import com.rork.markdown.MarkdownCodeBlockRenderer
import com.rork.markdown.MarkdownCodeHighlighter
import com.rork.markdown.MarkdownContentTransition
import com.rork.markdown.MarkdownDocument
import com.rork.markdown.MarkdownImage
import com.rork.markdown.MarkdownImageLoader
import com.rork.markdown.MarkdownMathDelimiter
import com.rork.markdown.MarkdownScrollAdjustment
import com.rork.markdown.MarkdownSelectionAction
import com.rork.markdown.MarkdownStyle
import com.rork.markdown.MarkdownTask
import com.rork.markdown.MarkdownView
import kotlinx.coroutines.launch

/**
 * Shows a Markdown document, whose text can still arrive.
 *
 * The app holds the document, for example in a `ViewModel`. When the text changes, the composable
 * follows it without another composition. It takes the whole width that it gets and the height of
 * its text, and it does not scroll, so an app puts a long text into a scrolling layout.
 *
 * ```kotlin
 * val color = MaterialTheme.colorScheme.onSurface.toArgb()
 * val style = remember(color) { MarkdownStyle { text.color = color } }
 *
 * val state = rememberLazyListState()
 *
 * LazyColumn(state = state) {
 *     items(notes, key = { it.id }) { note ->
 *         Markdown(note.document, Modifier.padding(horizontal = 16.dp), style, state)
 *     }
 * }
 * ```
 *
 * It does not know the colors of a `MaterialTheme`. Without a color in the [style], they come from
 * the Android theme of the activity, as [MarkdownView] describes, and that theme can be light while
 * the app is dark.
 *
 * Code has one color until the app passes a [codeHighlighter], such as the one that
 * [MarkdownCodeHighlighter] shows.
 *
 * ```kotlin
 * val keyword = MaterialTheme.colorScheme.primary.toArgb()
 * val comment = MaterialTheme.colorScheme.outline.toArgb()
 * val highlighter = remember(keyword, comment) { KotlinHighlighter(keyword, comment) }
 *
 * Markdown(note.document, codeHighlighter = highlighter)
 * ```
 *
 * [composableCodeBlock] shows blocks of code with a composable of the app, such as a chart.
 *
 * ```kotlin
 * val charts = composableCodeBlock("chart") { code -> ChartCard(parseSeries(code.text)) }
 *
 * Markdown(note.document, codeBlockRenderers = listOf(charts))
 * ```
 *
 * An app adds entries to the menu of selected text with [selectionActions].
 *
 * ```kotlin
 * val quote = MarkdownSelectionAction(stringResource(R.string.quote)) { draft.quote(it.markdown) }
 *
 * Markdown(note.document, selectionActions = listOf(quote))
 * ```
 *
 * In a scrolling layout of Compose, the composable needs the state of that layout as [scrollState].
 * The line at the top of the screen then stays in its place when the text above it gets another
 * height, such as when an image loads, and also when the screen turns.
 *
 * If the app scrolls at the same time, the list goes to the item that the app names, for example with
 * `animateScrollToItem`, and a layout with `verticalScroll` goes to its start. Any other offset there
 * moves along when the text above the reader grows, so `animateScrollTo` can end at a larger one. So
 * does an offset inside the item that the reader is already in.
 *
 * A reader at the end of that layout follows the text while it grows. The content glides to its new
 * end, so the text does not jump by a line, and stops as long as a finger scrolls it or rests on the
 * text. A reader above the end keeps their line. An app that follows the end itself, for example with
 * `animateScrollToItem` after each change, passes another [scrollAdjustment].
 *
 * A `LazyColumn` does not compose an item that begins below the screen. An app that adds a long item
 * and one with an open text below it therefore scrolls to them, and the composable then follows that
 * text.
 *
 * A `LazyColumn` with `reverseLayout` and a `verticalScroll` with `reverseScrolling` start at their
 * end and count their offsets from there. An offset in such a `verticalScroll` therefore moves along
 * when the text below the reader grows. The glide begins once the content no longer fits on the
 * screen. Until then, nothing can scroll, and the items of such a list go up line by line. On Android
 * 14, a reader above the end of such a list is now and then about two lines off after the screen
 * turned.
 *
 * When the composable leaves the composition or shows another document, it frees the laid-out lines
 * of this one with [MarkdownDocument.discardContentIfPossible]. One composable or view at a time
 * shows a document.
 *
 * @param document The text, which another composable can show later. It must not be closed.
 * @param style The typefaces, sizes, colors and spacing of the text. An app keeps the same style
 *   with `remember`, because each new one that differs causes another layout.
 * @param scrollState The state of the `LazyColumn` or of the `verticalScroll` that scrolls the text,
 *   or `null` without one. Without a state, the composable cannot scroll such a layout, so its reader
 *   neither keeps their line nor follows the end. The same is true for a state of another kind.
 * @param scrollAdjustment How the composable moves the layout of the [scrollState] when texts change.
 *   At first, it keeps the line of the reader and follows the end for a reader who is there. It does
 *   nothing in a layout of Compose without a [scrollState]. All texts in a layout take the same value.
 * @param isTextSelectable Whether the reader can select and copy the text.
 * @param selectionActions The entries that the app adds to the menu of selected text, as
 *   [MarkdownView.selectionActions] describes. An app needs no `remember` for them, because an open
 *   menu changes only when a title does.
 * @param imageLoader Loads the images, or `null` to show their alternative texts.
 * @param codeHighlighter Colors the blocks of code by their syntax, or `null` to show them in the
 *   color of the style. An app keeps the same highlighter with `remember`, because each new one that
 *   differs colors all code again.
 * @param codeBlockRenderers Show blocks of code in place of the built-in ones, such as those that
 *   [composableCodeBlock] creates. The first one that draws the language of a block gets it. An app
 *   needs no `remember` for the list, because an equal one changes nothing.
 * @param contentTransition How the content that the text gains shows. With
 *   [MarkdownContentTransition.FADE_IN], the words of a text fade in while it arrives.
 * @param onLinkClick Runs first when the reader taps a link or opens it from its menu, and returns
 *   whether the app handled it. If not, an address that is relative or starts with `file:` or
 *   `content:` does nothing, and any other goes to the `LocalUriHandler` of the app. If that handler
 *   throws an [IllegalArgumentException], nothing happens. In place of an [AndroidUriHandler], which
 *   is the default of Compose, the link opens as in a [MarkdownView].
 * @param onTaskClick Runs when the reader taps the box of a task, or `null` for boxes that do not
 *   react. The app changes the text itself, for example with [MarkdownTask.toggleIn].
 * @param onImageClick Runs when the reader taps an image that is in no link.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
public fun Markdown(
    document: MarkdownDocument,
    modifier: Modifier = Modifier,
    style: MarkdownStyle = MarkdownStyle.DEFAULT,
    scrollState: ScrollableState? = null,
    scrollAdjustment: MarkdownScrollAdjustment = MarkdownScrollAdjustment.AUTOMATIC,
    isTextSelectable: Boolean = true,
    selectionActions: List<MarkdownSelectionAction> = emptyList(),
    imageLoader: MarkdownImageLoader? = null,
    codeHighlighter: MarkdownCodeHighlighter? = null,
    codeBlockRenderers: List<MarkdownCodeBlockRenderer<*>> = emptyList(),
    contentTransition: MarkdownContentTransition = MarkdownContentTransition.NONE,
    onLinkClick: ((Uri) -> Boolean)? = null,
    onTaskClick: ((MarkdownTask) -> Unit)? = null,
    onImageClick: ((MarkdownImage) -> Unit)? = null,
) {
    val linkOpener = LocalUriHandler.current.linkOpener()
    val window = LocalView.current
    val layout = remember(scrollState, window) { TextInLayout.of(scrollState, window) }
    LaunchedEffect(layout) { layout?.followScrolls() }
    val sight = remember { BringIntoViewRequester() }
    val measured = remember { MeasuredView() }
    val scope = rememberCoroutineScope()
    AndroidView(
        factory = { context -> MarkdownView(context) },
        modifier =
            modifier
                .onPlaced { layout?.onPlaced(it) }
                .bringIntoViewRequester(sight)
                .then(measured.modifier),
        onReset = MarkdownView::letGoOfDocument,
        onRelease = MarkdownView::letGoOfDocument,
        update = { view ->
            measured.view = view
            if (view.document !== document) view.letGoOfDocument()
            view.style = style
            view.isTextSelectable = isTextSelectable
            view.selectionActions = selectionActions
            view.imageLoader = imageLoader
            view.codeHighlighter = codeHighlighter
            view.codeBlockRenderers = codeBlockRenderers
            view.contentTransition = contentTransition
            view.scrollAdjustment = scrollAdjustment
            view.openLinksWith(linkOpener)
            view.follow(layout)
            view.scrollWith { scope.launch { sight.bringIntoView(it) } }
            view.setOnLinkClickListener(onLinkClick?.let { { _, uri -> it(uri) } })
            view.setOnTaskClickListener(onTaskClick?.let { { _, task -> it(task) } })
            view.setOnImageClickListener(onImageClick?.let { { _, image -> it(image) } })
            view.document = document
        },
    )
}

/**
 * Shows a Markdown text, which can still grow.
 *
 * This suits a screen with one text. The composable reads the text again whenever it comes back
 * into the composition, so a long list uses the variant with a [MarkdownDocument] instead. That one
 * also keeps the text and the line of the reader while the screen turns.
 *
 * ```kotlin
 * Markdown(note.text, isComplete = note.isComplete)
 * ```
 *
 * The boxes of tasks react once the app passes [onTaskClick]. The composable shows what the text says,
 * so the app changes the text there.
 *
 * ```kotlin
 * var text by rememberSaveable { mutableStateOf("- [ ] Buy milk") }
 *
 * Markdown(text, onTaskClick = { task -> text = task.toggleIn(text) })
 * ```
 *
 * In a preview of Android Studio, which cannot run the library, it shows the source of the text.
 *
 * @param text The whole text so far. If it starts with the text before and that one was not
 *   complete, only what is new is read and laid out.
 * @param isComplete Whether the text is final. Until then, its end can stay hidden for a moment,
 *   because the next characters can change what it means.
 * @param mathDelimiters The TeX delimiters to read as math, which are all of them at first. The empty
 *   set turns math off. An equal set changes nothing, so an app needs no `remember` for it. A set
 *   with other delimiters reads the whole text again, once, and drops the reader's selection. The
 *   other variant takes the delimiters of its document.
 * @param style The typefaces, sizes, colors and spacing of the text. An app keeps the same style
 *   with `remember`, because each new one that differs causes another layout.
 * @param scrollState The state of the `LazyColumn` or of the `verticalScroll` that scrolls the text,
 *   or `null` without one. Without a state, nothing in such a layout follows the end, as the other
 *   variant describes.
 * @param scrollAdjustment How the composable moves the layout of the [scrollState] when the text
 *   changes. It does nothing in a layout of Compose without a [scrollState].
 * @param isTextSelectable Whether the reader can select and copy the text.
 * @param selectionActions The entries that the app adds to the menu of selected text, as
 *   [MarkdownView.selectionActions] describes. An app needs no `remember` for them, because an open
 *   menu changes only when a title does.
 * @param imageLoader Loads the images, or `null` to show their alternative texts.
 * @param codeHighlighter Colors the blocks of code by their syntax, or `null` to show them in the
 *   color of the style. An app keeps the same highlighter with `remember`, because each new one that
 *   differs colors all code again.
 * @param codeBlockRenderers Show blocks of code in place of the built-in ones, such as those that
 *   [composableCodeBlock] creates. The first one that draws the language of a block gets it. An app
 *   needs no `remember` for the list, because an equal one changes nothing.
 * @param contentTransition How the content that the text gains shows. With
 *   [MarkdownContentTransition.FADE_IN], the words of a text fade in while it arrives.
 * @param onLinkClick Runs when the reader taps a link or opens it from its menu, and returns whether
 *   the app handled it. The other variant describes what happens to a link that it did not handle.
 * @param onTaskClick Runs when the reader taps the box of a task, or `null` for boxes that do not
 *   react. The app changes the text itself, for example with [MarkdownTask.toggleIn].
 * @param onImageClick Runs when the reader taps an image that is in no link.
 */
@Composable
public fun Markdown(
    text: String,
    modifier: Modifier = Modifier,
    isComplete: Boolean = true,
    mathDelimiters: Set<MarkdownMathDelimiter> = MarkdownMathDelimiter.ALL,
    style: MarkdownStyle = MarkdownStyle.DEFAULT,
    scrollState: ScrollableState? = null,
    scrollAdjustment: MarkdownScrollAdjustment = MarkdownScrollAdjustment.AUTOMATIC,
    isTextSelectable: Boolean = true,
    selectionActions: List<MarkdownSelectionAction> = emptyList(),
    imageLoader: MarkdownImageLoader? = null,
    codeHighlighter: MarkdownCodeHighlighter? = null,
    codeBlockRenderers: List<MarkdownCodeBlockRenderer<*>> = emptyList(),
    contentTransition: MarkdownContentTransition = MarkdownContentTransition.NONE,
    onLinkClick: ((Uri) -> Boolean)? = null,
    onTaskClick: ((MarkdownTask) -> Unit)? = null,
    onImageClick: ((MarkdownImage) -> Unit)? = null,
) {
    if (LocalInspectionMode.current) {
        BasicText(text, modifier)
        return
    }
    val delimiters = mathDelimiters.toSet()
    val content = remember(delimiters) { TextContent(delimiters) }
    SideEffect { content.show(text, isComplete) }
    Markdown(
        document = content.document,
        modifier = modifier,
        style = style,
        scrollState = scrollState,
        scrollAdjustment = scrollAdjustment,
        isTextSelectable = isTextSelectable,
        selectionActions = selectionActions,
        imageLoader = imageLoader,
        codeHighlighter = codeHighlighter,
        codeBlockRenderers = codeBlockRenderers,
        contentTransition = contentTransition,
        onLinkClick = onLinkClick,
        onTaskClick = onTaskClick,
        onImageClick = onImageClick,
    )
}

/**
 * The view of a composable, which Android measures again whenever the text asked for that.
 *
 * A list prepares an item before it shows, in the view of an item that left. Compose 1.12.1 can lay
 * out the parent of the view before it measures it, and Android then forgets that the text asked
 * (2026-12-31). The item would come in with the height of the earlier text.
 */
private class MeasuredView {
    var view: MarkdownView? = null

    val modifier: Modifier = Modifier.layout { measurable, constraints ->
        view?.let { if (it.isLayoutRequested) (it.parent as? View)?.forceLayout() }
        val placeable = measurable.measure(constraints)
        layout(placeable.width, placeable.height) { placeable.place(0, 0) }
    }
}

/** Takes the document away from a view that no longer shows it, and frees its lines. */
private fun MarkdownView.letGoOfDocument() {
    val shown = document
    document = null
    shown?.discardContentIfPossible()
}

/**
 * Returns what opens links in place of the view, or `null` when the app did not replace the handler
 * of Compose.
 *
 * That handler also reaches activities that take no links from web pages, and it lets exceptions
 * through that Android throws for an address. The view is stricter, so it opens these links itself.
 */
@Composable
private fun UriHandler.linkOpener(): ((Uri) -> Unit)? =
    if (this is AndroidUriHandler) null else remember(this) { { uri -> openIfPossible(uri) } }

/** Opens an address, or does nothing if the handler finds no app for it. */
private fun UriHandler.openIfPossible(uri: Uri) {
    try {
        openUri(uri.toString())
    } catch (_: IllegalArgumentException) {
    }
}

@OptIn(InternalMarkdownApi::class)
private fun MarkdownView.openLinksWith(opener: ((Uri) -> Unit)?) {
    linkOpener = opener
}

@OptIn(InternalMarkdownApi::class)
private fun MarkdownView.follow(layout: TextInLayout?) {
    scrollingLayout = layout
}

/** Lets the view bring a frame of its own into sight, which a link with the focus needs. */
@OptIn(InternalMarkdownApi::class)
private fun MarkdownView.scrollWith(scroll: (Rect) -> Unit) {
    frameScroller = { scroll(it.toComposeRect()) }
}
