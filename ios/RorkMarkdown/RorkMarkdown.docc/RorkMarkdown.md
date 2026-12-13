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

To change how headings and code blocks look, write a ``MarkdownHeadingStyle`` or a
``MarkdownCodeBlockStyle``. A block style can set a font, a colour, padding and a background
box. To colour or underline text inside the blocks, such as links and code spans, pass text
attributes for a ``MarkdownInlineElement``. Set the space between blocks with
`markdownBlockSpacing(_:)`.

The reader can select the text with a long press and copy it. Turn selection off with
`markdownTextSelection(_:)`.

To colour code by its syntax, pass a ``MarkdownCodeHighlighter`` to
`markdownCodeHighlighter(_:)`. The view calls it off the main actor as the lines of a code block
arrive.

The library is in early development, and its API can change. The parser reads block structure
and the inline syntax that needs no delimiter matching, such as code spans and autolinks.
Emphasis, links in brackets and images still show as their source text.

## Topics

### Showing Markdown

- ``Markdown``
- <doc:ShowingAConversation>

### Styling Blocks

- ``MarkdownHeadingStyle``
- ``MarkdownHeadingStyleConfiguration``
- ``MarkdownCodeBlockStyle``
- ``MarkdownCodeBlockStyleConfiguration``
- ``MarkdownBlock``

### Styling Text

- ``MarkdownInlineElement``

### Colouring Code

- ``MarkdownCodeHighlighter``
- ``MarkdownCode``
- ``MarkdownCodeHighlight``
