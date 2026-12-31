# ``RorkMarkdown``

Show Markdown in SwiftUI and UIKit, whether the text is finished or still being written.

## Overview

``Markdown`` shows Markdown text in a SwiftUI view. For finished text, such as a saved note or the
notes of a release, `Markdown(text)` is all you need.

If the text is still being written, pass the whole text each time it grows, and set `isComplete` once
it stops. Until then, the view parses and lays out only the text that an update adds. In this example,
the text is the reply of a language model, and an observable class collects its pieces as they arrive.

```swift
import RorkMarkdown
import SwiftUI

/// A reply that collects the pieces of text as they arrive.
@MainActor
@Observable
final class StreamingDocument {
    private(set) var text = ""
    private(set) var isComplete = false

    func receive(_ pieces: some AsyncSequence<String, any Error>) async throws {
        defer {
            isComplete = true
        }
        for try await piece in pieces {
            text += piece
        }
    }
}

struct StreamingDocumentView: View {
    let document: StreamingDocument

    var body: some View {
        ScrollView {
            Markdown(document.text, isComplete: document.isComplete)
                .padding()
        }
        .defaultScrollAnchor(.bottom, for: .initialOffset)
    }
}
```

Call `receive(_:)` with the stream of your language model where your app sends the question. If the
stream fails, the function throws, and the text that arrived stays on the screen. A chat of several
messages is in [Showing a Conversation](doc:ShowingAConversation).

In a UIKit interface, a ``MarkdownView`` shows the same text without SwiftUI.
[Showing Markdown in UIKit](doc:ShowingMarkdownInUIKit) puts it into the cells of a list.

### What the view shows

The view reads CommonMark. From GitHub Flavored Markdown it also reads tables, task list items,
strikethrough, and links for bare URLs and email addresses.

- Code blocks show the name of their language and a button that copies the code, and their long
  lines scroll sideways.
- Tables fit their columns to the text of the cells, and a table that is wider than the view scrolls
  sideways.
- Inside a list or a quote, a code block and a table start where the text around them does, and
  neither goes past the edge of the view.
- TeX math is typeset in place, in a line of text and on lines of its own.
  [Showing Math](doc:ShowingMath) gives the delimiters and the commands.
- An image shows its alternative text until you pass a ``MarkdownImageRenderer`` to
  ``SwiftUICore/View/markdownImageRenderer(_:)``, as [Showing Images](doc:ShowingImages) describes.

### Reading, copying and opening links

The reader can select the text with a long press and copy it as plain text and as HTML, so a table
pastes as a table into an app that takes formatted text. A formula copies as its TeX. Turn selection
off with ``SwiftUICore/View/markdownTextSelection(_:)``. To add entries to the menu of selected text,
such as one that quotes the text in a message, use ``SwiftUICore/View/markdownEditMenu(_:)``. An
entry gets the selected text as Markdown too.

A tap on a link opens it with the `openURL` action of the environment. A long press opens a menu
that can open, copy and share it, and ``SwiftUICore/View/markdownLinkPreviews(_:)`` adds a preview of
web pages to that menu. The menu is in the language of your app.

The view follows Dynamic Type, Bold Text and Increase Contrast. VoiceOver reads headings, links,
lists, tables and formulas as what they are, and it offers Copy, or the entries of your app's
edit menu, as actions of the text that the reader can select.

A Markdown view moves the scroll view around it so that the reader keeps following the end of a
growing document, or keeps the text in place that they read. If your app follows the end in its own
way or sets the content offset itself, choose what it leaves to the view with
``SwiftUICore/View/markdownScrollAdjustment(_:)``.

### Checking tasks

The boxes of a task list only show which tasks are done, until your app passes an action to
``SwiftUICore/View/markdownTaskAction(_:)``. The action runs when the reader taps a box, and
VoiceOver then reads the task as a switch. The view shows what its text says, so check the task in
your text and pass that text to the view.

```swift
Markdown(note.text)
    .markdownTaskAction { task in
        task.toggle(in: &note.text)
    }
```

Everything else stays as it is, such as the selection and the place of the reader. While the text
still streams in, change the text that you add each piece to. Otherwise the next piece brings the old
box back.

### Changing the look

The view takes its font and line height from the environment, so `.font(_:)` and `.lineHeight(_:)`
work as they do for `Text`. A line is never shorter than the natural height of its fonts, so a
smaller line height than that has no effect. SwiftUI does not let a view read `.foregroundStyle(_:)`
and `.tint(_:)`, so these have no effect on the text. Set its colors in one of these ways instead.

- A style changes one kind of block, such as a ``MarkdownHeadingStyle`` or a
  ``MarkdownThematicBreakStyle``. It can set a font, a color, the space around the block, a
  background box and a border, which can also be a line along one edge only.
- A ``MarkdownCodeBlockStyle`` can also set the font, the color and the line of the row with the
  language, or hide the row.
- A ``MarkdownTableStyle`` sets the look of the text, the background and the border of tables, and how
  much space each cell leaves around its text.
- A ``MarkdownListStyle`` sets the indent, the markers and the spacing of lists at each level, and a
  ``MarkdownBlockQuoteStyle`` sets the text, the indent and the line of quotes.
- A ``MarkdownMathBlockStyle`` changes formulas on lines of their own.
- Text attributes for a ``MarkdownInlineElement`` set the look of links, code spans and formulas in a
  line, such as their color. Pass them to ``SwiftUICore/View/markdownTextAttributes(_:for:)``.
- ``SwiftUICore/View/markdownBlockSpacing(_:)`` sets the space between blocks.
- ``SwiftUICore/View/markdownContentTransition(_:)`` fades in the words and blocks that a document
  gains while it grows.

To color code by its syntax, write a ``MarkdownCodeHighlighter`` and pass it to
``SwiftUICore/View/markdownCodeHighlighter(_:)``. The library brings none of its own. The view calls it
off the main actor as the lines of a code block arrive.

To show a code block as a view of your own, such as a chart of the data it holds, pass a renderer to
`markdownCodeBlockRenderer(_:)`.
[Drawing Code Blocks with Your Own Views](doc:DrawingCodeBlocksWithYourOwnViews) explains which kind
of renderer to pick.

### What the view leaves out

- HTML shows as its tags. Only a `<br>` in a table cell starts a new line.
- Footnotes are not read. A mark such as `[^1]` shows as text, or as a link if its note is only an
  address.
- An image in a table cell always shows its alternative text.
- Once a document nests about 60 quotes or 30 lists in one another, the rest of it shows as plain
  text.
- A document of 40 KB or more that opens at once has an estimated height until its layout is done.
  ``Markdown/prepareForDisplay(_:width:environment:)`` lays it out before it opens.

The library runs on iPhone and iPad. It builds for Mac Catalyst, but nothing tests it there, and it
does not build for macOS, visionOS, tvOS or watchOS. It is in early development, and its API can
change.

## Topics

### Showing Markdown

- ``Markdown``
- ``Markdown/prepareForDisplay(_:width:environment:)``
- <doc:ShowingAConversation>
- <doc:ShowingAConversationInACollectionView>
- ``SwiftUICore/View/markdownScrollAdjustment(_:)``
- ``MarkdownScrollAdjustment``

### Showing Markdown in UIKit

- <doc:ShowingMarkdownInUIKit>
- ``MarkdownView``
- ``MarkdownDocument``
- ``MarkdownLayoutChange``

### Selecting Text

- ``SwiftUICore/View/markdownTextSelection(_:)``
- ``SwiftUICore/View/markdownEditMenu(_:)``
- ``MarkdownSelection``

### Checking Tasks

- ``SwiftUICore/View/markdownTaskAction(_:)``
- ``MarkdownTask``

### Fading In New Text

- ``SwiftUICore/View/markdownContentTransition(_:)``
- ``MarkdownContentTransition``

### Styling Blocks

- ``SwiftUICore/View/markdownHeadingStyle(_:)``
- ``MarkdownHeadingStyle``
- ``MarkdownHeadingStyleConfiguration``
- ``SwiftUICore/View/markdownCodeBlockStyle(_:)``
- ``MarkdownCodeBlockStyle``
- ``MarkdownCodeBlockStyleConfiguration``
- ``MarkdownCodeBlock``
- ``SwiftUICore/View/markdownThematicBreakStyle(_:)``
- ``MarkdownThematicBreakStyle``
- ``MarkdownThematicBreakStyleConfiguration``
- ``MarkdownBlock``
- ``SwiftUICore/View/markdownListStyle(_:)``
- ``MarkdownListStyle``
- ``MarkdownListStyleConfiguration``
- ``MarkdownList``
- ``SwiftUICore/View/markdownBlockQuoteStyle(_:)``
- ``MarkdownBlockQuoteStyle``
- ``MarkdownBlockQuoteStyleConfiguration``
- ``MarkdownBlockQuote``
- ``SwiftUICore/View/markdownTableStyle(_:)``
- ``MarkdownTableStyle``
- ``MarkdownTableStyleConfiguration``
- ``MarkdownTable``
- ``SwiftUICore/View/markdownBlockSpacing(_:)``

### Showing Math

- <doc:ShowingMath>
- ``SwiftUICore/View/markdownMathDelimiters(_:)``
- ``MarkdownMathDelimiters``
- ``SwiftUICore/View/markdownMathBlockStyle(_:)``
- ``MarkdownMathBlockStyle``
- ``MarkdownMathBlockStyleConfiguration``

### Styling Text

- ``SwiftUICore/View/markdownTextAttributes(_:for:)``
- ``MarkdownInlineElement``

### Previewing Links

- ``SwiftUICore/View/markdownLinkPreviews(_:)``
- ``MarkdownLinkPreviewBehavior``

### Coloring Code

- ``SwiftUICore/View/markdownCodeHighlighter(_:)``
- ``MarkdownCodeHighlighter``
- ``MarkdownCode``
- ``MarkdownCodeHighlight``

### Drawing Code Blocks with Your Own Views

- <doc:DrawingCodeBlocksWithYourOwnViews>
- ``SwiftUICore/View/markdownCodeBlockRenderer(_:)-(MarkdownCodeBlockRenderer)``
- ``MarkdownCodeBlockRenderer``
- ``SwiftUICore/View/markdownCodeBlockRenderer(_:)-(MarkdownStreamingCodeBlockRenderer)``
- ``MarkdownStreamingCodeBlockRenderer``
- ``SwiftUICore/View/markdownCodeBlockRenderer(_:)-(MarkdownCodeBlockUIViewRepresentable)``
- ``MarkdownCodeBlockUIViewRepresentable``
- ``MarkdownStreamingCode``
- ``MarkdownCodeLine``

### Showing Images

- <doc:ShowingImages>
- ``SwiftUICore/View/markdownImageRenderer(_:)``
- ``SwiftUICore/EnvironmentValues/markdownImageRenderer``
- ``MarkdownImageRenderer``
- ``MarkdownImageSize``
- ``SwiftUICore/View/markdownImageSize(_:)``
- ``MarkdownImage``
- ``MarkdownImageContext``
