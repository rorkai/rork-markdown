# Text engine measurements

This document holds the measurements for the design in [TextEngine.md](TextEngine.md). It sets the budgets before anything is measured, lists each risk with the measurement that shows it and its bar, and records the numbers measured so far. Every number from a phone comes from an iPhone 17 Pro at 120 Hz. A comparison with today's renderer means `main` at the time of the measurement, and each result names the commit of `main` it was measured on.

## Budgets

These budgets are set before the prototype runs, so that the numbers judge the design instead of the design setting its own bar. If a measurement misses a budget, the design changes.

| Budget | Bar |
| --- | --- |
| Binary size that the layout crate and its dependencies add to a stripped arm64 app | At most 2 MB, on top of the core's 800 KB |
| Memory that laid-out replies keep | At most 16 bytes for each UTF-16 code unit, a third of TextKit's 49, for both benchmark replies |
| Process footprint while the 318 KB reply scrolls | At most `main` at the time of the measurement, on the same run, plus the drawables of one viewport, about 34 MB, and no growth with the number of open documents. The result names the commit of `main`. |
| Analysis of one append to a paragraph of 20,000 UTF-16 units | At most 2 ms on the phone, off the main thread |
| Main-thread time of the renderer in a frame with ten visible documents | At most 1 ms at the median and 2 ms at the 99th percentile |
| Frames while scrolling fast, with and without a held selection | No more frames over 8.3 ms than TextKit on the same run, and none over 16.7 ms |
| Text against a UIKit view beside it | 0 frames apart |
| Time to the first text of a reply | No later than today's renderer |
| Font setup before the first layout after launch | At most 2 ms |
| Layout of a reply on one core | No slower than TextKit |

## Risks

| Risk | Measurement | Bar |
| --- | --- | --- |
| Glyph advances differ from Core Text | Advance and position of each glyph from each shaper, for every sample at every Dynamic Type size | Within 0.01 pt, or the font is listed for the Core Text shaper |
| Glyphs or fallback fonts differ from TextKit | The [pixel matrix](#pixel-matrix), and the font of every cluster in the corpus | Within the matrix's tolerances, and no fallback font that differs |
| A theme or fallback font yields no tables | `CTFontCopyTable` for every theme font and every fallback font the corpus reaches, on the phone | Every font yields its tables |
| Lines break in other places | Range of every line in the corpus, at every width from 200 to 500 pt in steps of 1 pt and at every Dynamic Type size | Identical, or each difference listed with its reason |
| Carets differ | Every caret position of the right-to-left and mixed samples against TextKit's | Equivalent positions, as TextEngine.md defines them |
| Incremental layout differs from a fresh one | The streaming property test, after every append | Identical display lists |
| Streaming costs grow with the paragraph | Bytes copied, characters analyzed, total CPU, and time per append at the median and the 99th percentile, while a paragraph of 20,000 UTF-16 units and a line of code of 20,000 units stream in appends of 40 units | Bytes copied and shaping grow with the append, and analysis stays within its budget |
| Layout is slower than TextKit | The 318 KB reply and the tables reply, on one core and on all cores | The layout budget, and all cores at least twice as fast as one |
| Workers wait on each other | Layout on one core and on all cores for the CJK and mixed samples | All cores at least twice as fast as one |
| Frames drop while scrolling | Frame meter during fast scrolling with and without a held selection, on the phone | The scrolling budget |
| Text and views move apart | Screen capture against a UIKit sibling during a fling, a deceleration, an animated row insert and a keyboard change, with presented times | The budget for text against a UIKit view |
| Presenting with the transaction costs the main thread | Time that `display()` waits for the command buffer to be scheduled | Within the renderer's main-thread budget |
| A host's frame costs too much | Main-thread time of the renderer with ten visible documents in the benchmark app | The renderer's main-thread budget |
| The atlas thrashes | Evictions each second and render time during a scroll through the 200-message conversation at the largest text size, with CJK and emoji | No eviction within a single frame's working set |
| Glyphs come out wrong after eviction | The atlas tests in TextEngine.md, with captured pixels | No wrong glyph |
| Drawables reallocate | Changes of drawable size while a reply scrolls | None while scrolling inside a reply |
| The first text is late | Time from opening each benchmark reply to its first text, and a CJK reply at the largest text size | The time to first text budget |
| Glyphs rasterize on the main thread | Glyphs rasterized and time spent on the main thread during the first open of each benchmark reply | None outside eviction |
| Shaders delay the first frame | Time to compile the shaders and build the pipelines on a cold launch | Off the main thread, with the Core Graphics path drawing until it ends |
| Layout holds more memory than planned | Bytes kept by both laid-out benchmark replies, with open paragraphs at their peak | The memory budget |
| The process grows | Footprint while the 318 KB reply scrolls, with drawables, the atlas, font tables, shaping state and the fallback cache counted | The footprint budget |
| The binary grows too much | Size added to a stripped arm64 app | The binary size budget |
| Font setup slows the first layout | Time from the first call to the first display list after launch | The font setup budget |
| Selection or VoiceOver regresses | Selection tests on both engines, and VoiceOver on the phone while text streams, off the screen and with each accessibility setting | Same results as TextKit |

## Pixel matrix

The matrix covers the 16 samples of the text-correctness corpus in `ios/RorkMarkdownTests/Fixtures/TextCorrectness.json`, which include mixed direction, stacked marks and every script that [Engineering.md](Engineering.md#text-correctness) names. It adds bold and italic, code, and an underlined sample with descenders. Each sample runs at the default and the largest text size, in light and dark.

A cell passes when its line ranges are identical to TextKit's, no glyph is missing, no ink is clipped, and the ink bounds of each line are within one device pixel of TextKit's. Its pixels may differ from TextKit's by no more than the drawing baseline of the same sample.

## Drawing baseline

The drawing prototype drew the same Core Text runs with Core Graphics and with Metal and compared the pixels. The results were the same on a simulator and on the phone (2026-12-15).

| Sample | Pixels that differ |
| --- | --- |
| Latin, Hebrew, CJK and Thai | None |
| Burmese | None by more than one level |
| Arabic | 0.14% |
| Emoji | 0.96% to 1.23% |
| Bold and italic | 1.41%, not yet explained |
| Code | 0.82% to 2.5%, not yet explained |

## Drawing prototype

A prototype drew the glyph runs of today's TextKit layouts with Metal and compared it with today's Core Graphics tiles, drawn asynchronously or synchronously, on the same build (2026-12-15). The prototype still held TextKit's layouts, so its memory includes them. These numbers shaped the decisions in [Drawing on iOS](TextEngine.md#drawing-on-ios), and they do not measure the core's layout.

| Measurement | Result |
| --- | --- |
| Waiting for the next drawable with 2 drawables | 14.9 ms of the main thread at the median, 662 frames in 10 s of the long reply against 1,259 for tiles, and one stall of 999 ms in the conversation |
| Frames of the long reply with 3 drawables | None over 8.3 ms, with 0.5 ms of the main thread for each render |
| Drawables for the visible area at 3x | About 34 MB |
| Footprint while the 318 KB reply scrolls, on `main` at a042c03 | 159 MB for Metal, 128 MB for asynchronous tiles, 92 MB for synchronous tiles |
| Opening the 318 KB reply, first and second time | 10.3 and 4.2 ms for Metal, 11.9 and 9.5 ms for asynchronous tiles |
| Opening the tables reply, first and second time | 3.2 and 1.5 ms for Metal, 7.1 and 4.4 ms for asynchronous tiles |
| Glyphs rasterized on the main thread in the first open of the long reply | 138 glyphs in 6.0 ms, which made it the one open where synchronous tiles won, 9.2 ms against 10.3 |
| Atlas that resets when full, during a 15-second scroll through the conversation | 217 resets, and a median render of 2.6 ms instead of 0.15 |
| Waiting for the next drawable at the 95th percentile | 1.6 ms in the conversation, 0.38 ms in the long reply |
| Frames over 8.3 ms in the conversation | 10 for Metal, 3 for tiles |
| When frames reached the screen | 2 refreshes after the display link's target, with and without presenting with the transaction |
| Display list drawn with Core Graphics against TextKit | 965 pixels that differ by anti-aliasing at glyph edges |
| `render(in:)` of a `CAMetalLayer` | A blank image |
| Layers during the scroll through the conversation | 72 created, 1 alive at the end |

## Prototype

The prototype lays out the benchmark replies in the core and draws them with Metal on the phone, against TextKit on the same build of `main`. The cells fill in as the runs finish.

| Measurement | TextKit 2 | HarfRust | Core Text |
| --- | --- | --- | --- |
| 318 KB reply, layout on one core | pending | pending | pending |
| 318 KB reply, layout on all cores | pending | pending | pending |
| Tables reply, layout on one core | pending | pending | pending |
| Tables reply, layout on all cores | pending | pending | pending |
| Memory kept by the laid-out 318 KB reply | pending | pending | pending |
| Time to free it | pending | pending | pending |
| Samples and sizes whose advances match Core Text | reference | pending | pending |
| Matrix cells within their tolerances | reference | pending | pending |
| Samples whose fallback font differs from TextKit | reference | pending | pending |
| Long paragraph streamed, bytes copied, characters analyzed and total CPU | pending | pending | pending |
| Long line of code streamed, bytes copied, characters analyzed and total CPU | pending | pending | pending |
| Binary size added to a stripped app | reference | pending | pending |
| Font setup before the first layout | none | pending | pending |
