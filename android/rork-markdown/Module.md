# Module rork-markdown

Shows Markdown in an Android view, whether the text is finished or still being written. The library is not released yet, so for now you build it from [its repository](https://github.com/rorkai/rork-markdown).

A [MarkdownView][com.rork.markdown.MarkdownView] shows the text of a [MarkdownDocument][com.rork.markdown.MarkdownDocument]. It reads CommonMark with the tables and the task lists of GitHub, and TeX math. The reader can select and copy all of it. An app with Jetpack Compose adds the artifact `rork-markdown-compose` instead, which has a guide of its own.

## Add the library

You need Android 10 or later, and an app that compiles against API level 34 or later. Until the first release, build the library yourself. Clone [its repository](https://github.com/rorkai/rork-markdown), install the tools that its [setup](https://github.com/rorkai/rork-markdown/blob/main/CONTRIBUTING.md#set-up) names, and run `make maven-repository` there. Then add the output folder to the `settings.gradle.kts` of your project.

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
    implementation("com.rork:rork-markdown:0.1.0")
}
```

R8 needs no rules from your app.

## Show a text

Put the view into a scrolling view, because it is as high as its text and does not scroll up and down itself.

```xml
<ScrollView xmlns:android="http://schemas.android.com/apk/res/android"
    android:id="@+id/note_scroll"
    android:layout_width="match_parent"
    android:layout_height="match_parent">

    <com.rork.markdown.MarkdownView
        android:id="@+id/markdown"
        android:layout_width="match_parent"
        android:layout_height="wrap_content"
        android:padding="16dp" />

</ScrollView>
```

Then give it a document. The call of `finish` says that the text is whole.

```kotlin
val document = MarkdownDocument(note.text)
document.finish()
markdownView.document = document
```

## Show a text that arrives in pieces

Append each piece to the document, and finish it after the last one. The view follows by itself, and keeps all that a piece does not change. In this example, a `ViewModel` holds the document, so the text and the line of the reader stay when the screen turns.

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
```

Every call of a document belongs on the main thread, where `viewModelScope` runs. If the stream fails, the text that arrived stays on the screen.

New words appear at once. To let them fade in, set the [contentTransition][com.rork.markdown.MarkdownView.contentTransition].

```kotlin
markdownView.contentTransition = MarkdownContentTransition.FADE_IN
```

## Follow the end of a list

A reader at the end of a `ScrollView`, a `RecyclerView` or a `ListView` follows a text that grows there, and one who scrolled up keeps their line. That needs no code, but a `RecyclerView` needs a `LinearLayoutManager` for it. Keep one document for each row outside the adapter, for example in a `ViewModel`, and do not tell the adapter when a text grows.

```kotlin
class NotesAdapter(
    private val documents: List<MarkdownDocument>,
) : RecyclerView.Adapter<NotesAdapter.Row>() {
    class Row(val markdownView: MarkdownView) : RecyclerView.ViewHolder(markdownView)

    override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): Row {
        val markdownView = MarkdownView(parent.context)
        markdownView.layoutParams =
            RecyclerView.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
            )
        return Row(markdownView)
    }

    override fun onBindViewHolder(row: Row, position: Int) {
        row.markdownView.document = documents[position]
    }

    override fun onViewRecycled(row: Row) {
        val document = row.markdownView.document
        row.markdownView.document = null
        document?.discardContentIfPossible()
    }

    override fun getItemCount() = documents.size
}
```

After you add a row, scroll to it. The view then follows its text.

```kotlin
documents += document
adapter.notifyItemInserted(documents.lastIndex)
list.scrollToPosition(documents.lastIndex)
```

If your app follows the end itself, choose what it leaves to the view with [scrollAdjustment][com.rork.markdown.MarkdownView.scrollAdjustment].

## Lay out a text before it shows

A view lays out what the screen shows first, and other threads the rest. Until they are done, the height of a long text is an estimate. To have a text ready before, give its document the width and the look that the view will have. A document keeps its layout, so do this only for the texts that come next, such as the rows below the screen.

```kotlin
val next = layoutManager.findLastVisibleItemPosition() + 1
val width = list.width - 2 * padding
for (document in documents.drop(next).take(5)) {
    document.prepareForDisplay(context, width, style)
}
```

The list has a width after its first layout. Call this then, and again when the reader scrolls. If your view has an image loader, a highlighter or renderers for code, pass them too. Once other threads have laid out the text, the view draws it in its first frame at its exact height. Only a block of code that your own view shows gets its height later, once it comes close to the screen.

## Change the look

The colors come from the Android theme, and the text follows the text size of the reader. A [MarkdownStyle][com.rork.markdown.MarkdownStyle] changes the typefaces, the sizes, the colors and the spacing of each part. Everything that it leaves out stays as it is.

```kotlin
markdownView.style = MarkdownStyle {
    text.size = 17f
    heading(1).size = 28f
    link.color = context.getColor(R.color.link)
    codeBlock.cornerRadius = 8f
}
```

On Android 10 and 11, a font of your app needs a typeface from [createTypeface][com.rork.markdown.MarkdownStyle.Companion.createTypeface]. On later versions, any typeface works.

To color code by its syntax, write a [MarkdownCodeHighlighter][com.rork.markdown.MarkdownCodeHighlighter]. The library brings none of its own.

## Show code in a view of your own

A block of code can stand for something that is better to see, such as a chart. A [MarkdownCodeBlockRenderer][com.rork.markdown.MarkdownCodeBlockRenderer] shows such blocks in a view of your app, and works like the adapter of a `RecyclerView`. This one draws a bar for a block with the language `progress`, which holds a number up to 100.

```kotlin
object ProgressRenderer : MarkdownCodeBlockRenderer<ProgressBar> {
    override fun drawsBlocks(language: String?) = language == "progress"

    override fun onCreateView(context: Context) =
        ProgressBar(context, null, android.R.attr.progressBarStyleHorizontal)

    override fun onBindView(view: ProgressBar, code: MarkdownCode) {
        view.progress = code.text.trim().toIntOrNull() ?: 0
    }
}
```

Give the view your renderers.

```kotlin
markdownView.codeBlockRenderers = listOf(ProgressRenderer)
```

Until the code of a block is complete, the built-in block shows it. To show the code from its first line on, such as the output of a program, write a [MarkdownStreamingCodeBlockRenderer][com.rork.markdown.MarkdownStreamingCodeBlockRenderer].

## Show images

The library loads nothing from the network, so an image shows its alternative text until you set a [MarkdownImageLoader][com.rork.markdown.MarkdownImageLoader]. Its page has a loader for Coil that you can copy, and shows how to load an image with Glide. An app that loads images from the network also needs the permission `android.permission.INTERNET`. If your texts show badges that are SVG images, take the decoder on that page as well, and give `CoilImages` the `ImageLoader` that has it.

```kotlin
markdownView.imageLoader = CoilImages(context, coil)
```

Images in tables show too, and their columns make room for them. A badge or an icon keeps its own size there, and two screenshots side by side each get half of the width.

The text decides which addresses it has, and your app may show text that it did not write. Load only from servers that you trust, as the loader for Coil does.

## React to taps

A tap on a link opens it, and a long press selects text. The page of [MarkdownView][com.rork.markdown.MarkdownView] describes the listeners for links, images and the boxes of tasks, and how an app adds entries to the menu of selected text.

## Let other apps take selected text

The menu of selected text has "Copy", "Share" and "Select all", as that of a `TextView`. Below the entries of your app, it lists the apps on the phone that take selected text, such as a translator. Nothing leaves your app before the reader chooses an entry.

Since Android 11, an app sees most of these apps only if its manifest asks for them. The library does not ask in its own manifest, because that would let every app with the library find out which of them a reader has. Add this element to the manifest of your app.

```xml
<queries>
    <intent>
        <action android:name="android.intent.action.PROCESS_TEXT" />
        <data android:mimeType="text/plain" />
    </intent>
</queries>
```

Android limits how much one app can pass on to another. A selection of more than 100,000 characters can still be copied, but its menu leaves out "Share" and the other apps.
