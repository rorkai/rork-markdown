# Module rork-markdown-compose

Shows Markdown in Jetpack Compose, whether the text is finished or still being written. The library is not released yet, so for now you build it from [its repository](https://github.com/rorkai/rork-markdown).

The composable [Markdown][com.rork.markdown.compose.Markdown] reads CommonMark with the tables and the task lists of GitHub, and TeX math. The reader can select and copy all of it. The types that it takes, such as [MarkdownDocument][com.rork.markdown.MarkdownDocument] and [MarkdownStyle][com.rork.markdown.MarkdownStyle], come from the artifact `rork-markdown`, which this one brings along.

## Add the library

You need Android 10 or later, Compose Foundation 1.7.0 or later, and an app that compiles against API level 34 or later. Until the first release, build the library yourself. Clone [its repository](https://github.com/rorkai/rork-markdown), install the tools that its [setup](https://github.com/rorkai/rork-markdown/blob/main/CONTRIBUTING.md#set-up) names, and run `make maven-repository` there. Then add the output folder to the `settings.gradle.kts` of your project.

```kotlin
dependencyResolutionManagement {
    repositories {
        google()
        mavenCentral()
        maven { url = uri("/path/to/rork-markdown/.build/release/maven") }
    }
}
```

The library itself goes into the `build.gradle.kts` of your app.

```kotlin
dependencies {
    implementation("com.rork:rork-markdown-compose:0.1.0")
}
```

R8 needs no rules from your app.

## Show a text

For a screen with one text, the text itself is enough.

```kotlin
Markdown(note.text)
```

If the text is still being written, pass the whole text each time it grows, and set `isComplete` once it stops.

```kotlin
Markdown(note.text, isComplete = note.isComplete)
```

The composable is as high as its text and does not scroll up and down itself, so a long text goes into a scrolling layout.

## Show a text that arrives in pieces

For a list, or for a text that stays while the screen turns, hold a [MarkdownDocument][com.rork.markdown.MarkdownDocument] in a `ViewModel`. Append each piece to it, and finish it after the last one. The composable follows without another composition.

```kotlin
class NoteViewModel : ViewModel() {
    val document = MarkdownDocument()

    fun receive(pieces: Flow<String>) {
        viewModelScope.launch {
            pieces.catch { error -> Log.w("Notes", "The rest of the text is missing.", error) }
                .collect(document::append)
            document.finish()
        }
    }

    override fun onCleared() = document.close()
}

@Composable
fun Note(note: NoteViewModel) {
    val state = rememberScrollState()
    Column(Modifier.verticalScroll(state)) {
        Markdown(note.document, Modifier.padding(16.dp), scrollState = state)
    }
}
```

Every call of a document belongs on the main thread, where `viewModelScope` runs. If the stream fails, the text that arrived stays on the screen.

New words appear at once. To let them fade in, pass `contentTransition = MarkdownContentTransition.FADE_IN`.

## Follow the end of a list

Pass the state of the scrolling layout as `scrollState`. A reader at the end then follows a text that grows there, and one who scrolled up keeps their line. When you add an item, scroll to it, and the composable follows its text.

```kotlin
@Composable
fun Notes(documents: List<MarkdownDocument>, addNote: () -> Unit) {
    val state = rememberLazyListState()
    Column {
        LazyColumn(Modifier.weight(1f), state) {
            items(documents) { document ->
                Markdown(document, Modifier.padding(16.dp), scrollState = state)
            }
        }
        Button(
            onClick = {
                state.requestScrollToItem(documents.size)
                addNote()
            },
        ) {
            Text("Add a note")
        }
    }
}
```

Scroll in the handler that adds the item. A `LaunchedEffect` also runs after the screen turned, and would take the reader away from their line.

If your app follows the end itself, choose what it leaves to the composable with `scrollAdjustment`.

## Lay out a text before it shows

The composable lays out what the screen shows first, and other threads the rest. Until they are done, the height of a long text is an estimate. To have a text ready before, give its document the width and the look that the composable will have. A document keeps its layout, so do this only for the texts that come next, such as the items below the screen.

```kotlin
@Composable
fun PreparedNotes(documents: List<MarkdownDocument>, style: MarkdownStyle) {
    val context = LocalContext.current
    val padding = with(LocalDensity.current) { 16.dp.roundToPx() }
    val state = rememberLazyListState()
    LaunchedEffect(documents, style) {
        snapshotFlow {
            val layout = state.layoutInfo
            layout.viewportSize.width to layout.visibleItemsInfo.lastOrNull()?.index
        }.collect { (width, last) ->
            val next = if (last == null) emptyList() else documents.drop(last + 1).take(5)
            for (document in next) {
                document.prepareForDisplay(context, width - 2 * padding, style)
            }
        }
    }
    LazyColumn(state = state) {
        items(documents) { document ->
            Markdown(document, Modifier.padding(16.dp), style, scrollState = state)
        }
    }
}
```

If your composable has an image loader, a highlighter or renderers for code, pass them too. Once other threads have laid out the text, the composable draws it in its first frame at its exact height. Only a block of code that your own composable shows gets its height later, once it comes close to the screen.

## Change the look

The text follows the text size of the reader. Its colors come from the Android theme of the activity and not from a `MaterialTheme`, so pass those in a [MarkdownStyle][com.rork.markdown.MarkdownStyle]. A style can also change the typefaces, the sizes and the spacing of each part, and everything that it leaves out stays as it is.

```kotlin
@Composable
fun noteStyle(): MarkdownStyle {
    val text = MaterialTheme.colorScheme.onSurface.toArgb()
    val link = MaterialTheme.colorScheme.primary.toArgb()
    return remember(text, link) {
        MarkdownStyle {
            this.text.color = text
            this.link.color = link
            heading(1).size = 28f
        }
    }
}
```

A style takes a typeface of Android and not a font family of Compose. If your app has fonts of its own and runs on Android 10 or 11, give their files to [createTypeface][com.rork.markdown.MarkdownStyle.Companion.createTypeface]. Any other typeface with a font of the app shows as sans serif there, also one that Compose made from the same files.

To color code by its syntax, write a [MarkdownCodeHighlighter][com.rork.markdown.MarkdownCodeHighlighter] and pass it as `codeHighlighter`. The library brings none of its own.

## Show code with a composable of your own

A block of code can stand for something that is better to see, such as a chart. [composableCodeBlock][com.rork.markdown.compose.composableCodeBlock] shows such blocks with a composable of your app, which has the colors of the `MaterialTheme` around the text. This one draws a bar for a block with the language `progress`, which holds a number up to 100.

```kotlin
val progress = composableCodeBlock("progress") { code ->
    val percent = code.text.trim().toFloatOrNull() ?: 0f
    LinearProgressIndicator({ percent / 100 }, Modifier.fillMaxWidth())
}

Markdown(note.document, codeBlockRenderers = listOf(progress))
```

Until the code of a block is complete, the built-in block shows it. Pass `isStreaming = true` to show the code from its first line on, such as the output of a program.

## Show images

The library loads nothing from the network, so an image shows its alternative text until you pass a [MarkdownImageLoader][com.rork.markdown.MarkdownImageLoader] as `imageLoader`. Its page has a loader for Coil that you can copy, and shows how to load an image with Glide. An app that loads images from the network also needs the permission `android.permission.INTERNET`. If your texts show badges that are SVG images, take the decoder on that page as well, and give `CoilImages` the `ImageLoader` that has it.

```kotlin
val context = LocalContext.current
val images = remember(context) { CoilImages(context, SingletonImageLoader.get(context)) }

Markdown(note.document, imageLoader = images)
```

The text decides which addresses it has, and your app may show text that it did not write. Load only from servers that you trust, as the loader for Coil does.

## React to taps

A tap on a link opens it, and a long press selects text. The boxes of tasks react once you pass `onTaskClick`. The composable shows what the text says, so your app changes the text there.

```kotlin
var text by rememberSaveable { mutableStateOf("- [ ] Buy milk") }

Markdown(text, onTaskClick = { task -> text = task.toggleIn(text) })
```
