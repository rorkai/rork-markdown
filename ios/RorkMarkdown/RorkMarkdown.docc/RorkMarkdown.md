# ``RorkMarkdown``

Show Markdown that streams in, such as a reply from a language model, in SwiftUI.

## Overview

``Markdown`` shows Markdown text in a SwiftUI view. Pass the whole text each time it grows, and
set `isComplete` once it stops. Until then, the view parses and lays out only the text that an
update adds.

```swift
struct ReplyView: View {
    let reply: Reply

    var body: some View {
        ScrollView {
            Markdown(reply.text, isComplete: !reply.isWriting)
                .padding()
        }
        .defaultScrollAnchor(.bottom, for: .initialOffset)
    }
}
```

The view takes its font and line height from the environment, so `.font(_:)` and
`.lineHeight(_:)` work as they do for `Text`. It follows Dynamic Type and Bold Text. A line is
never shorter than the natural height of its fonts, so a smaller line height than that has no
effect.

Code blocks show their language and a button that copies the code, and their long lines scroll
sideways. Tables fit their columns to the text of the cells, and a table that is wider than the
view scrolls sideways. Inside a list or a quote, the card of a code block and a table start where
the text around them does, and neither goes past the edge of the view.

To change how headings, code blocks and thematic breaks look, write a ``MarkdownHeadingStyle``, a
``MarkdownCodeBlockStyle`` or a ``MarkdownThematicBreakStyle``. A block style can set a font, a
color, the space around the block and a background box with a border. A code block style can also
set the font, the color and the line of the row with the language, or hide the row. A
``MarkdownTableStyle`` sets the look of the text, the background and the border of tables. It also
sets how much space each cell leaves around its text.

A ``MarkdownListStyle`` sets the indent, the markers and the spacing of lists at each level, and a
``MarkdownBlockQuoteStyle`` sets the text, the indent and the line of quotes. To color or underline
text inside the blocks, such as links and code spans, pass text attributes for a
``MarkdownInlineElement``. Set the space between blocks with `markdownBlockSpacing(_:)`.

TeX math is typeset in place. The view reads formulas between `$…$` or `\(…\)` in a line of text,
between `$$…$$` or `\[…\]` on lines of their own, and in fenced code blocks whose info string is
`math`. A price such as `$5` stays text. To choose the delimiters that count, pass
``MarkdownMathDelimiters`` to `markdownMathDelimiters(_:)`. An empty set turns math off. Write a
``MarkdownMathBlockStyle`` to change how formulas on lines of their own look, and pass text
attributes for ``MarkdownInlineElement/math`` to color the ones in a line.

The reader can select the text with a long press and copy it. Turn selection off with
`markdownTextSelection(_:)`. A long press on a link opens a menu that can open, copy and share it.
Add a preview of web pages to that menu with `markdownLinkPreviews(_:)`.

A Markdown view moves the scroll view around it so that the reader keeps following the end of a
growing reply, or keeps the text in place that they read. If your app sets the content offset
itself, turn this off with `markdownScrollAdjustmentDisabled(_:)`.

To color code by its syntax, pass a ``MarkdownCodeHighlighter`` to
`markdownCodeHighlighter(_:)`. The view calls it off the main actor as the lines of a code block
arrive.

To show a code block as a view of your own, such as a chart of the data it holds, pass a renderer
to `markdownCodeBlockRenderer(_:)`. <doc:DrawingCodeBlocksWithYourOwnViews> explains which kind
of renderer to pick.

To load and draw the images of a reply, pass a ``MarkdownImageRenderer`` to
`markdownImageRenderer(_:)`, as <doc:ShowingImages> describes. Without one, an image shows its
alternative text.

The library is in early development, and its API can change. The parser reads block structure
and the inline syntax of CommonMark. From GitHub Flavored Markdown it also reads tables and task
list items, and strikethrough and links for bare URLs and email addresses.

## Topics

### Showing Markdown

- ``Markdown``
- <doc:ShowingAConversation>

### Styling Blocks

- ``MarkdownHeadingStyle``
- ``MarkdownHeadingStyleConfiguration``
- ``MarkdownCodeBlockStyle``
- ``MarkdownCodeBlockStyleConfiguration``
- ``MarkdownCodeBlock``
- ``MarkdownThematicBreakStyle``
- ``MarkdownThematicBreakStyleConfiguration``
- ``MarkdownBlock``
- ``MarkdownListStyle``
- ``MarkdownListStyleConfiguration``
- ``MarkdownList``
- ``MarkdownBlockQuoteStyle``
- ``MarkdownBlockQuoteStyleConfiguration``
- ``MarkdownBlockQuote``
- ``MarkdownTableStyle``
- ``MarkdownTableStyleConfiguration``
- ``MarkdownTable``

### Showing Math

- ``MarkdownMathDelimiters``
- ``MarkdownMathBlockStyle``
- ``MarkdownMathBlockStyleConfiguration``

### Styling Text

- ``MarkdownInlineElement``

### Previewing Links

- ``MarkdownLinkPreviewBehavior``

### Coloring Code

- ``MarkdownCodeHighlighter``
- ``MarkdownCode``
- ``MarkdownCodeHighlight``

### Drawing Code Blocks with Your Own Views

- <doc:DrawingCodeBlocksWithYourOwnViews>
- ``MarkdownCodeBlockRenderer``
- ``MarkdownStreamingCodeBlockRenderer``
- ``MarkdownCodeBlockUIViewRepresentable``
- ``MarkdownStreamingCode``
- ``MarkdownCodeLine``

### Showing Images

- <doc:ShowingImages>
- ``MarkdownImageRenderer``
- ``MarkdownImage``
- ``MarkdownImageContext``
