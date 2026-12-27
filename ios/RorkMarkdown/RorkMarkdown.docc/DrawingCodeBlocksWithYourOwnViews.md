# Drawing Code Blocks with Your Own Views

Show a chart, a diagram or a terminal in place of a code block, and pick the kind of renderer
that keeps streaming smooth.

## Overview

A code block can hold data that reads better as a picture, such as the values of a chart or the
source of a diagram. Give a ``Markdown`` view a renderer, and it draws each code block that the
renderer takes with a view of your own. Your view stands where the block would be. It is as wide
as the block and takes the height it asks for at that width, and the rest of the text flows
around it.

```swift
struct RainChartRenderer: MarkdownCodeBlockRenderer {
    func drawsBlocks(in language: String?) -> Bool {
        language == "rain"
    }

    func makeBody(code: MarkdownCode) -> some View {
        RainChart(days: RainDay.days(in: code.text))
            .frame(height: 180)
    }
}

Markdown(report.text, isComplete: report.isComplete)
    .markdownCodeBlockRenderer(RainChartRenderer())
```

A renderer picks its blocks in `drawsBlocks(in:)`. The call receives the language that the
block's fence names. A block that no renderer takes keeps the built-in look. If several renderers
apply, the one closest to the Markdown view that takes the block draws it.

The Markdown view proposes the width of the block and no height, so your view takes its ideal
height at that width. A block spans the width of the Markdown view. Inside a list or a quote, it starts
where the text around it does. Give a view without an ideal height, such as a chart or a shape, a
frame with a height. When Dynamic Type changes, the Markdown view measures your view again.

Your view reads the environment of the Markdown view, with its font and line height. If your view
opens a sheet or a cover, the section
[Show a picture full screen](doc:ShowingImages#Show-a-picture-full-screen) describes a limit.

### Pick a kind of renderer

The three kinds of renderer differ in what the reader sees while a block streams, and in the
main thread time that each streamed update costs.

| Renderer | While the block streams | Main thread time of an update |
| --- | --- | --- |
| ``MarkdownCodeBlockRenderer`` | The built-in block shows the code until the block closes. | None until the block closes. |
| ``MarkdownStreamingCodeBlockRenderer`` | Your SwiftUI view shows the lines as they arrive. | Grows with the number of lines. |
| ``MarkdownCodeBlockUIViewRepresentable`` | Your UIKit view appends the text that arrives. | What your view's append and measurement take. |

Start with a ``MarkdownCodeBlockRenderer``. A chart or a diagram cannot draw half of its source,
and a block that waits until it closes costs nothing while the text grows. A block closes once
a later block starts or the text is complete. The Markdown view then calls `makeBody(code:)` once
for the block and measures the result once for each width. Your view sits in a layer of its own,
so redrawing it never lays out the rest of the text. While the reader scrolls, the Markdown view
makes and measures the views within half a screen of the visible area when the main thread has
time to spare. A view therefore usually replaces the built-in block before it comes on screen.
If several views that were measured before come on screen at once, for example after a jump, the
Markdown view makes as many as fit in about 5 ms of the frame. If the style of code blocks has a
background, each of the rest shows the card box of the built-in code block until one of the next
frames makes its view. The box has the height that the view was measured at. A block whose view
was never measured shows the built-in block until its view is ready.

Pick a ``MarkdownStreamingCodeBlockRenderer`` when the reader should watch a short block take
shape, such as a terminal session of a few dozen lines. Your view reads a
``MarkdownStreamingCode``. Its lines keep their ids as the block grows, and the Markdown view
builds their text off the main actor. The Markdown view applies at most one update in each
frame. SwiftUI draws again only the lines whose text changed, but it still visits every line of
your view on each update, so the time of an update grows with the block. Make each line's view
`Equatable`, as the example of ``MarkdownStreamingCodeBlockRenderer`` does, so that SwiftUI
compares a line instead of running its body again. In the package's benchmark on an iPhone 17
Pro, the longest busy period of the main thread took about 8 ms for a block of 50 lines, close to
the 8.3 ms of one frame at 120 Hz. For 100 lines the longest took about 10 ms, and about 25 busy
periods took longer than one frame (2026-12-14). Measure your own view on a device.

Pick a ``MarkdownCodeBlockUIViewRepresentable`` for a long block that streams, such as a log of
hundreds of lines. Your view receives only the text that each update adds and extends its own
storage, the way the built-in block does. The time of an update then depends on your view and
not on the length of the block. Lay out only the new lines in `append(_:to:)`, and compute the
result of `sizeThatFits(_:)` from heights you already know. A `UITextView` with scrolling turned off lays
out all of its text when it is measured, so it slows down as the block grows.

### Keep the built-in block for code

For code that the reader reads, selects or copies, the built-in block is the better choice. It
lays out new lines off the main actor, scrolls long lines sideways and colors code with your
``MarkdownCodeHighlighter``. The reader can select its text and copy the whole block. A
renderer's view has none of that unless it builds it, and the reader's selection skips a block
that a renderer draws.

### Make your view accessible

VoiceOver reads the elements of your view where the block stands. While the block is far from the
visible area, the Markdown view has not made your view yet, and VoiceOver reads the block's code
in its place. Give a chart or a diagram an accessibility label or an audio graph that says what it
shows.
