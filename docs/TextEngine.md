# Text engine

This document designs the text engine that replaces TextKit 2 in the iOS renderer. It is a proposal. The repository holds the glyph rasterizer, the atlas, the shaders and the strips that [Drawing on iOS](#drawing-on-ios) describes, and a surface draws with them only behind a runtime switch. [AGENTS.md](../AGENTS.md) and [Engineering.md](Engineering.md) still settle TextKit 2, and the steps in [Migration](#migration) change those lines as they go.

It is written for a reader who knows how text engines shape, break and draw text but does not know this repository. Each section states a decision and the alternatives it rejects. [TextEngineMeasurements.md](TextEngineMeasurements.md) owns the measurements. It lists each risk with the measurement that shows it and the bar it must meet, the budgets set before anything is measured, and the numbers measured so far. [Open decisions](#open-decisions) lists what those numbers still have to settle.

## Summary

Approving this design approves the decisions in the first table and the budgets in [TextEngineMeasurements.md](TextEngineMeasurements.md#budgets). It also approves the display list format that `docs/DisplayList.md` specifies in [#78](https://github.com/rorkai/rork-markdown/pull/78). The decisions in the second table stay open until their measurements, and each one closes before the step of the [migration](#migration) that it blocks.

| Area | Decision |
| --- | --- |
| [Layers](#layers) | The core lays out each paragraph into a display list. A thin platform layer draws display lists and answers selection and accessibility from the core's geometry queries. |
| [Fonts](#fonts) | The platform chooses every font, fallback fonts included, and serves its tables by tag. The core shapes with them and picks fallback fonts by TextKit's rule. |
| [Shaping](#shaping) | A trait, so that HarfRust or Core Text can shape on iOS. Android uses HarfRust. |
| [Line breaking and bidi](#line-breaking-and-bidi) | ICU4X's analysis through parley_engine, greedy breaking at the width, and dictionary breaks from the platform. |
| [Streaming](#streaming) | An append lays out again from the first line it can affect, and every line group before that line is shared. |
| [Threading](#threading) | The core owns no threads. A job's results commit on the main actor as one value, for each paragraph whose input is still current. |
| [Drawing on iOS](#drawing-on-ios) | Metal from one shared glyph atlas that Core Text rasterizes, and Core Graphics for previews and snapshots. A render queue draws text into strips 128 points tall off the main thread, ahead of the scroll, and ordinary layers in the scroll content show them. |
| [Selection](#selection-hit-testing-and-accessibility) | The system's selection and `UITextInput` stay, on geometry from the core. |
| [Math](#math) | Formulas lay out in the core as pieces that the line breaker never splits, with the engine's own analysis off inside them, as the requests in Math.md ask. |
| [Embedding in a host](#embedding-in-a-host) | Documents, a renderer and geometry, which the `Markdown` view is built on. |
| [Migration](#migration) | Seven steps behind a runtime switch. Once Metal draws everything, step 6 deletes the switch, TextKit and the tiles, so Metal becomes the only renderer. |

### Open decisions

| Decision | What settles it | Blocks |
| --- | --- | --- |
| Shaper on iOS, HarfRust or Core Text, or a split by font | Advances for every sample and size, the pixel matrix, fallback differences, layout time and binary size for each | Step 2 |
| What made TextKit break a Latin sample earlier than the core in a first check | The advance comparison with Core Text's axis values applied | Step 2 |
| Whether analysis resumes before the change instead of reading the whole open paragraph | The cost of an append at the three paragraph sizes of the streaming budget | Step 2 |
| How a code card follows its own sideways scroll, by drawing the surface's layer again in every frame or through a small Metal layer of its own while it scrolls | The measurements that [Code blocks](#code-blocks) lists | Step 4 |
| Whether strips stay in step with the views when an animation moves the content farther than the strips drawn ahead | The five motions at 0 frames apart and with no visible strip missing, on a camera that films every refresh | Step 3 |
| What a view shows once step 6 deletes the tiles, when a wait ends at its limit or a fling outruns the strips of a change | Frames apart in the relayout capture for keeping the earlier strips until the new ones are ready and for showing the new layout with the strips that are ready, recorded in [#101](https://github.com/rorkai/rork-markdown/issues/101) | Step 6 |
| How strips come within the footprint bar at the peak. Five scroll pairs at 0e027c1 miss it by 1.8 MB. Five pairs of text size switches miss it by 18.1 MB at 523b88f and by 15.8 MB at cb536bb, where new strips wait in hidden layers, and the strips of `main` peak about 13 MB higher in the same switches | Five alternating pairs of the footprint run and of `restyle-long` against the budget once step 5 takes TextKit's layouts out of the strips arm, or a fix of its own if those pairs still miss | Step 5 |
| What the main thread's budget for drawing measures once strips replace `display()` | The main-thread time to build strip content and install strips in a frame with ten visible documents | Step 3 |
| Whether a host draws into a Metal layer of its own or shows strips as the surface does | Frame times and footprint of a host with ten visible documents both ways | Step 5 |
| Whether a new width needs a cache of shaped words | Layout time of the 318 KB reply on all cores | Step 6 |

## The renderer today

The core in `crates/` parses a streamed reply into blocks and describes each change as a patch, which [PatchFormat.md](PatchFormat.md) specifies. A block keeps its id for as long as it lives. A change to an existing block, such as a paragraph that becomes a heading, arrives as an Update of that block, not as a new one.

On iOS, the Swift package applies each patch to its own model of the reply and splits long blocks into layout units. For each unit it builds an attributed string from the block's records and the theme. It lays the string out off the main thread with an `NSTextContentStorage`, an `NSTextLayoutManager` and an `NSTextContainer` of its own, and it lays a unit out whole again on every change. Before a reply first appears, the units in the visible area lay out on the main thread, so the first frame already shows text, and more units follow from the top while a budget of 4 ms lasts.

A surface view draws the laid-out lines with Core Graphics into tiles. The tiles sit in the scroll view's content with a margin around the visible area, so they move with the content without a redraw. A code block is a card with a horizontal scroll view of its own, which clips the code to the card's rounded corners. The surface implements `UITextInput` and the VoiceOver elements on the geometry that TextKit reports.

## Why the renderer leaves TextKit 2

Four limits of TextKit 2 lead to this design.

- Memory. Each layout keeps its TextKit objects. The library estimates them at about 6.2 KB plus 49 bytes for each UTF-16 code unit of text, from measurements on an iOS 27.2 simulator (2026-12-15). By that estimate, a 318 KB reply keeps more than 15 MB for its layout alone. The glyphs and positions that drawing needs take a fraction of that, as [Memory](#memory) shows.
- Control. TextKit decides how lines hold their ink and what geometry costs, and the library works around it. It lays a block out a second time when a fallback font's glyphs reach past the line height, so that scripts such as Burmese do not clip. It asks TextKit for selection rectangles only near the visible area, because a long selection otherwise costs as much as the whole selected text on every update.
- One platform. TextKit exists only on Apple platforms. An Android renderer would need a second engine with its own line breaks, selection geometry and tests, and the two would drift apart.
- Testing. TextKit's results can be observed only in a simulator or on a device, and they change with each iOS release. Layout in the core can be tested in Rust on any machine, with fonts the test chooses.

The price is that the library takes over what TextKit gives for free. That is mainly parity with Apple's text, selection and accessibility, and most of this document is about how to keep them.

## What stays the same

The public `Markdown` view and its styles keep their API. The parser, the block model, streaming and the patch format do not change. The platform still uses patches for the reply's text, links, custom blocks and accessibility. Glyph images still come from the platform's rasterizer, Core Text on iOS, so a glyph looks the same as it does in TextKit. A table row stays one paragraph with its cells separated by tab stops, and images and math keep rendering as text, until steps of their own change them. The web build keeps its text in the DOM.

## Layers

The engine has three layers. Each layer has one owner and hands immutable values to the next.

```text
Markdown text
  |
  v
Core, every platform: parser, block model and streaming        exists today
  |  each paragraph's input, copied from the block model
  v
Core, iOS and Android: text layout                              new
  |  a display list for each paragraph, and geometry queries
  v
Platform renderer: glyph atlas, GPU drawing, selection and accessibility
```

On the web, the core compiled to WebAssembly provides only the first layer. The browser lays out the text in the DOM, so selection, find in page, screen readers and translation keep working the way the browser provides them. Layout lives in a crate of its own, so the WebAssembly build does not carry it.

Six terms carry a fixed meaning in this design. A block is a unit of the parser's model, such as a paragraph, a heading, a list item or a code block, as [PatchFormat.md](PatchFormat.md) defines it. A paragraph is any unit of text that lays out on its own, such as a heading, a list item's paragraph, a table row or a stretch of lines of a long code block, so one block holds one or more paragraphs. A paragraph's input is everything that its layout reads. That is a copy of its records with their text, together with the theme, the width and the sizes of its attachments. A paragraph is open while it is the last one of a document that has not finished, because appends can still change it, the way CommonMark calls a block open while it can still take lines. A line group is a part of a paragraph's display list that holds up to 32 of its lines, as [Display list](#display-list) describes. An attachment is the space that a paragraph leaves for a view that the platform places, such as a code card, as TextKit calls it.

### Layout input

The core lays out from its own block model, not from patches, so the patch format does not change. The parser is not thread-safe, so a layout job never reads the parser's model. When a change commits, the thread that owns the parser copies the records of each changed paragraph into its input, an immutable value, as the renderer's layout units copy their records today. Records hold only offsets into the source and ids of the strings they reference, so the copy also takes the paragraph's source text and those strings, as a layout unit holds its source span today. Jobs read only these inputs.

A paragraph's input carries the paragraph's identity and a version, which changes whenever anything that the layout reads changes, whether its records and their text, the theme, the width or the size of one of its attachments. The identity is the block's id together with the paragraph's index within the block. It survives appends and an Update that changes the block's kind, so the core can tell that a heading is the paragraph it laid out a moment ago. An Update that restructures a block, such as a list that becomes loose, lays the block's paragraphs out fresh.

The platform gives the core four more things.

The theme is a table of text styles and paragraph styles that the platform resolves from the app's theme, Dynamic Type and the accessibility settings. A text style names a font instance, decorations and a color role. A paragraph style gives the line height, the spacing before and after, the indents, the alignment and the tab stops. The platform sends a new theme when a setting changes, and the core lays out again only if a font or a metric changed. Colors stay on the platform as roles. A change of appearance or contrast therefore recolors without a new layout, as [Engineering.md](Engineering.md#text-layout) requires. Colors that change often without changing layout, such as those of a code highlighter, are ranges of the rendered text that the renderer applies when it draws.

The font provider gives the core font tables and fallback choices, as [Fonts](#fonts) describes.

The break iterator gives the core the break opportunities of the scripts that need a dictionary, as [Line breaking and bidi](#line-breaking-and-bidi) describes. It takes its name from ICU's and Android's `BreakIterator`, which serves the same purpose.

The width is the width in points that the text lays out in. The platform also gives the size of each attachment, which can change while the text, the theme and the width stay the same, as when an app's own view grows. The view in which a formula scrolls is the exception, because the core sizes it, as [Math](#math) describes.

### Display list

The layout of each paragraph is a display list.

A display list is a sequence of line groups. A line group holds at most 32 lines and 4,096 glyphs in flat, typed arrays, which Swift and Kotlin read where they lie, and a longer line continues into the next line group. A line group never changes once it is built, and it is reference counted. A new display list for the same paragraph shares every line group before the first line that changed, so publishing a layout copies only the line groups from that line on. An append to a long paragraph, or to a long line of code, therefore copies its last line group or two, not the paragraph.

| Array | One entry for each | Fields | Bytes |
| --- | --- | --- | --- |
| Lines | line | Top, height, baseline, ink top and ink bottom, left and right edges, UTF-16 range, first run and run count, first formula piece and piece count, base direction | 56 |
| Runs | glyph run | Font instance, text style, bidi level, flags, x, advance, first glyph, glyph count, UTF-16 range | 32 |
| Glyphs | glyph | Glyph id in 16 bits, UTF-16 offset of its cluster from the run's start in 16 bits, x from the run's origin | 8 |
| Vertical offsets | glyph of a run whose flags say it has them | y offset from the baseline | 4 |
| Rectangles | decoration | Kind, color role, frame | 20 |
| Strokes | diagonal stroke in a formula | Color role, end points, thickness | 24 |
| Formula pieces | part of a formula on a line | Formula identity, UTF-16 ranges of the formula and the piece, box, its runs, rectangles and strokes, flags | 64 |

Positions are 32-bit floats in points. A line's position is relative to the paragraph's origin and a glyph's to its run's origin. A run holds at most 65,535 UTF-16 code units, so a cluster's offset fits in 16 bits. Most runs have no vertical offsets and store none. The runs of a line are in visual order, apart from the runs inside a formula piece, so drawing walks the arrays without reordering anything.

Rectangles cover decorations, such as underlines, the backgrounds of inline code and the rules of quotes and tables. Backgrounds draw before the glyphs, and underlines, strikethrough and rules draw after them. TextKit breaks an underline around the descenders that cross it. The display list keeps one rectangle for each underline, and the renderer cuts it around the ink of the glyphs it crosses, which it knows from rasterizing them.

Two platforms read the display list, so its format is versioned and specified in a document of its own with a reference reader in Rust, the way the patch format is.

Three alternatives were rejected. One set of arrays for each paragraph would copy the paragraph's whole prefix on every publish, which makes a stream of one long paragraph quadratic. An append-only buffer with a published length copies nothing for a plain append, but an earlier line that changes, through bidi or a closing emphasis, needs a copy anyway, and readers would hold memory that the writer still writes. Handing out the layout object of the shaping library, such as Parley's `Layout`, would keep clusters, style tables and line items that no renderer reads, and it would tie both renderers to that library's API.

### Geometry queries

Selection, hit testing and accessibility ask the core instead of TextKit. An offset counts UTF-16 code units of the rendered text, the unit that `UITextInput` and Android's text APIs use. A position is an offset with an affinity. The core's writer calls a block and a record within it a `RecordPosition`, so `Position` in the layout crate names only a text position.

```rust
fn closest_position(&self, point: Point) -> Option<Position>;
fn caret_rect(&self, position: Position) -> Option<Rect>;
fn selection_rects(&self, range: Range<u32>, visible: Rect, out: &mut Vec<SelectionRect>);
fn line_rects(&self, range: Range<u32>, visible: Rect, out: &mut Vec<Rect>);
```

A paragraph without lines gives `None` and no rectangles. Every grapheme cluster boundary is a caret stop. A line can also start inside a cluster, between a space and a combining mark or joiner after it, as [Line breaking and bidi](#line-breaking-and-bidi) describes. That line start is a caret stop too, and it is the one offset inside a cluster that a query returns. TextKit 2 also lists that offset as a caret position on both lines (iOS 26.5 and 27.2 simulators, 2026-12-18). One glyph can cover several clusters, as a ligature such as "fi" or the Arabic lam-alef does. Inside such a glyph, the caret stops divide the glyph's advance evenly among its clusters. TextKit 2 does the same in a font without a ligature caret table, and none of the system fonts checked has one. In a font that has one, such as Hoefler Text, TextKit 2 places the stops by the table, and the core's stops inside that ligature differ from TextKit's. [Checks](TextEngineMeasurements.md#checks) records both observations, made on macOS 27.0.1 on 2026-12-18. Grapheme boundaries are not stored. A query segments the text of the lines it touches, which the core keeps with each display list. The core also keeps the pen position of each glyph in a line group where an offset moves a glyph, because an offset can move a mark or a narrowed punctuation mark outside its cluster. The line group bytes hold no caret data.

At a boundary between directions, one offset has two caret positions. The affinity picks one of them. Upstream affinity puts the caret at the visual edge of the text before the offset, and downstream affinity at the edge of the text after it. `closest_position` returns the position whose caret lies nearest the point. Several offsets can also share one caret position, such as the offsets around a zero-width space, and `closest_position` then returns the smallest of them. Movement stays logical, as it is today. The next position is the next cluster boundary in the text, whatever its direction, and no query moves the caret visually.

A selection rectangle carries its writing direction and whether it holds the range's start or end, which `UITextSelectionRect` reports. The rectangle queries take the visible rectangle and return only the rectangles near it, plus those that hold the range's start and end, so a selection of a whole long reply costs no more than the lines on screen and its handles still work. When the paragraph's width is finite, a selection that holds a line's end runs on to that width, and one that started on an earlier line runs back over the line's indent to the paragraph's edge, as TextKit 2 fills a line's whole width (macOS 27.0.1, 2026-12-19). Whitespace that hangs at the end of a left-to-right line keeps its carets inside the line's box, which a tail indent ends, and its selection inside the width, as TextKit 2 does (iOS 27.2 simulator, 2026-12-19). When the width is finite, a tab that ends the content of such a line moves the pen on to its stop past the box, but no further than the width. It stops at the box instead where other content follows it in visual order, before a hyphen that the line draws, and on a line that holds a formula. Its selection reaches as far as the pen, and its carets stay inside the box. A selection that holds the line feed after the tab or the whitespace, or goes on to the next line, then covers them from their caret at the end of the box (iOS 27.2 simulator, 2026-12-19). When a head indent puts the box past the width, the carets stay inside the width. On a right-to-left line both stay inside a finite width. In either direction they never move back past the edge of the line's content.

Each query costs a walk over the lines it touches, never a layout. The tests check equivalent positions, not a one-to-one mapping, because one offset can have two carets and several offsets can share one. For every cluster boundary and affinity, `closest_position` at the caret's x and the middle of its line's box returns a position with the same caret rectangle. The middle of the caret itself would not do, because a caret also covers the line's ink, which can reach into the next line. For the right-to-left and mixed samples, every caret is compared with the one that TextKit's `enumerateCaretOffsetsInLineFragment(at:using:)` reports. In a line that holds right-to-left text, a combining mark or text in a fallback font, TextKit 2 puts the caret between two glyphs that kern where the boundary would lie without the kerning. The core keeps that caret on the glyphs' edge, and [Checks](TextEngineMeasurements.md#checks) records how far apart the two lie.

### The renderer on iOS

A thin Swift layer draws display lists with Metal, as [Drawing on iOS](#drawing-on-ios) describes. It implements `UITextInput` and the VoiceOver elements on the geometry queries. It keeps today's surface view, which does its work near the visible area and places the code block cards and the app's custom views.

### Android

Android uses the same layout crate with a font provider of its own and a native drawing layer, which this document does not design. The core keeps that layer possible. It calls Apple APIs only through the font provider, the break iterator and an optional Core Text shaper, and the display list and the geometry contain no Apple types.

## Fonts

The platform chooses fonts, and the core shapes with them. The core never lists the system's fonts and never picks a fallback font by rules of its own.

### Font instances

A font instance is the platform's font handle together with everything that shaping depends on. On iOS the handle is a `CTFont`, and the instance carries its point size, the value of each variation axis, its OpenType feature settings and its matrix. The core never sees a font file. A theme font can be the monospaced system font, which has no file URL, or a font that the app registered from data, which has no file at all. Most fallback fonts are faces inside collections, such as PingFang, and Core Text reports no face index for them (checked on iOS 26.5 and 27.2 simulators, 2026-12-15).

The provider serves the instance's tables by tag, which Core Text gives through `CTFontCopyTable`. read-fonts builds a font from a callback that returns tables, so the core needs neither a file nor a face index, and the glyph ids it shapes are the glyph ids of the `CTFont` that rasterizes them. The shared font state keeps the tables for as long as the instance lives, and every thread and every reply shares them. Whether Core Text maps a table from the font file or copies it decides how much of a font stays resident, and the prototype measures it.

Apple's system font is variable, and Core Text sets its optical size axis from the point size on its own. The provider therefore reads the axis values that Core Text applies, including that optical size. HarfRust matched Core Text's advances only once it had those values, as the [checks](TextEngineMeasurements.md#checks) record.

Core Text tracks its hidden system fonts, such as `.SFUI-Regular`, by their `trak` table at the point size without the fraction, and tracks no public font, not even PingFangSC-Regular, which has such a table. So the provider passes the tracking that Core Text applies to each instance, which it measures as a glyph's advance in Core Text minus its advance in Core Graphics, and another platform passes its own or 0. Shaping adds it to each advance that the font gives a glyph, when that advance is not 0, before the font's positioning, as Core Text does, so a mark that the font attaches to a base keeps its place there. HarfRust never sees the `trak` table, because the font's tables leave it out for the shaper. HarfRust 0.16.2 applies the table to any font that also has a `STAT` table, keeps its fraction and adds it once to each grapheme. That widened a line of 25 Chinese characters in PingFangSC-Regular at 14 points by 7 points, and it caused 51 of the 56 blocks that the comparison of `CoreBlockLayoutTests` set aside as script line breaks, of the 116 whose lines differed from TextKit 2's (iOS 27.2 simulator, 2026-12-20).

Core Text draws the emoji of the installed Apple Color Emoji faces larger than their point size below 24 points, and advances them further, so the provider tells the core which instances it does that for.

Such an instance draws at 1.25 times the point size up to 16 points, at 20 points plus half of what the point size adds past 16 up to 24 points, and at the point size from there on. A glyph's advance starts from its advance in the font's `hmtx` table. Each glyph that advances adds the tracking of the font's `trak` table at the point size, from the track nearest 0, interpolated between the table's sizes from the larger one down and cut to whole font units. The core adds that tracking itself, because HarfRust never sees the `trak` table, and the provider passes no tracking of its own for these faces. The advance then scales with the drawn size and rounds to a whole point, in `f64` and from the decimal point size that the host most likely set. In `f32` the advance of 😀 in the `AppleColorEmoji` face at 29.5 points rounds to 29, where Core Text gives 30. At 17 points the system's emoji face draws 👍🏽 20.5 points wide and advances it 23 points, where its `hmtx` advance alone gives 17. These rules give Core Text's advance for both faces at every half point from 6 to 80 points, on macOS 27.0.1 and on the iOS 26.5 and 27.2 simulators, whose `trak` tables are the same, and at 2,432 sizes between those half points on macOS, such as 51.2 points (2026-12-18).

HarfRust shapes the two people of 🫱🏻‍🫲🏾 as two glyphs in one cluster and offsets the second back over the first, while Core Text draws both at the first one's origin and advances the pair once. So the glyph that HarfRust offsets back starts at the origin of the glyph before it, and that glyph gives up its advance. In a right-to-left run, whose glyphs come in visual order, HarfRust offsets the first glyph forward over the second instead, and that glyph starts at its own origin and gives up its advance. Both ways give Core Text's places and the tracking once (macOS 27.0.1, 2026-12-18).

Neither the font's tables nor its file tell which faces Core Text enlarges. On the iOS 27.2 simulator a face that Core Text creates from the data of the installed file is enlarged too, while on macOS 27.0.1 one that it creates from that file's descriptors is not (2026-12-18). So the provider asks Core Text, and sets the instance's `enlarges_small_emoji` flag when a 12-point copy of the face advances 😀 at least 1.25 times its `hmtx` advance.

Core Text draws an image at the drawn size and an outline at the point size, and at every size it moves both down by half of what the drawn size adds plus an eighth of the point size. At 12 points 😀 reaches from 3 points below the baseline to 12 above it, although its `sbix` image of one em starts at the baseline, and the outline of 🇦 draws 3 points below where its `glyf` table puts it. The core places ink this way, and an outline's ink lands within the eighth of a point that the drawn pixels resolve from 9 to 48 points (macOS 27.0.1, 2026-12-18). The ink that the core reports for an image also reaches the font's ascent and descent, as it does for every bitmap glyph. Core Text also draws the image right of the pen by 0.4 of the tracking, which the rasterizer gets from Core Text and the core's ink bounds leave out. Below 24 points it enlarges the ascent and descent of the `AppleColorEmoji` face as well, to 15 and 4.69 points at 12 points, but not those of the face that it picks after the system font. The core leaves that out, so a line that the `AppleColorEmoji` face sets by name is shorter than in TextKit 2.

The feature settings and the matrix are part of the instance because the renderer relies on them. List markers use the monospaced-digit feature, which changes the width of every digit in the system font, as the [checks](TextEngineMeasurements.md#checks) record. The theme keeps the features and matrix of a host's own font.

### Fallback

Fallback works on grapheme clusters, not on characters. Before shaping, the core splits the text into clusters and gives each cluster its presentation, text or emoji, from the emoji properties and any variation selector it holds. A cluster goes to fallback when the base font cannot show the whole cluster in its presentation. That covers sequences whose first character the body font covers. With a 17-point system font, Core Text keeps 1 in the system font but picks Apple Color Emoji for the keycap 1️⃣, and it picks Zapf Dingbats for ❤︎ and Apple Color Emoji for ❤️ (2026-12-15).

The core picks fallback fonts for the clusters in order, by the rule that TextKit's font fixing follows, which the renderer applies today through `fixAttributes(in:)`. A cluster keeps the font of the cluster before it when all of these hold.

- Both clusters have the same base font instance.
- The base font has no glyph for the cluster's first character.
- The cluster holds no variation selector, and the cluster before it does not end with one.
- The cluster before it took a fallback font that covers the cluster, as defined below.

Otherwise the core asks the provider about the cluster alone, with the base font and the language. So 漢字 after a space takes PingFang, while 漢字 or 、 directly after Hangul stays in Apple SD Gothic Neo, and in 漢**字** the bold character takes PingFang Bold. TextKit draws them all that way, as the [checks](TextEngineMeasurements.md#checks) record. TextKit gives ✉ after ✉︎ Apple Color Emoji, although ✉︎ takes Menlo, which covers ✉ (iOS 27.2 simulator, 2026-12-17). On macOS it gives 漢 after ☀︎ PingFang, and it keeps 漢 after a bare ☀ in Hiragino, the font of ☀ (macOS 27.0.1, 2026-12-17). In Georgia, which has no glyph for U+0332, it gives e followed by U+0332 after あ Times New Roman, although the font of あ covers both. It gives ⚙︎ after 🂡 Menlo, although Apple Symbols, which 🂡 takes, maps ⚙ and U+FE0E, and in Georgia it gives 辻 followed by U+E0100 after あ PingFang HK, although Hiragino Mincho, which あ takes, lists that sequence (iOS 27.2 simulator, 2026-12-17).

The iOS provider answers with `CTFontCreateForStringWithLanguage`, which resolves text with the cascade list that TextKit uses. It returns only a font, and it reports nothing about how much of the text that font covers. The core therefore works out coverage from the font's character map. A font covers a cluster when its character map gives a glyph for every character of the cluster that draws. Variation selectors, joiners and other default-ignorable characters select a form instead of drawing one, so they need no glyph of their own. A variation sequence that the font lists in the format 14 subtable of its character map counts as covered.

A font whose descriptor holds a character set must also hold each of those characters in that set, which `CTFontCopyCharacterSet` reports, and Core Text gives such a set to fonts that it picks for fallback. The font that it picks for 漢 maps ㊗ but leaves ㊗ out of its set, so TextKit gives ㊗ after 漢 Apple Color Emoji (iOS 27.2 simulator, 2026-12-17).

A last-resort font covers nothing, because the `head` table flags its glyphs as stand-ins for whole ranges of characters. TextKit gives U+E000 LastResort and still gives 你好世界 after it PingFang. When the provider answers with a last-resort font, the core keeps it without a look at the cascade list, because STIX Two Math in that list maps U+E000 and Core Text passes over it.

A base font that a cluster keeps must also map each variation selector of the cluster or list the sequence that the selector ends. TextKit moves ☺ followed by U+FE0E from Menlo to Courier New, although Menlo has a glyph for ☺, and neither font maps U+FE0E or lists the sequence. It keeps ⚙ followed by U+FE0E in Apple Symbols, which maps U+FE0E and lists no sequence. The provider's own answer needs no glyph for a selector. For ❤ followed by U+FE0E, it answers Zapf Dingbats, which has a glyph for U+2764 and none for U+FE0E, and TextKit picks that font too. The [checks](TextEngineMeasurements.md#checks) record these cases and the last-resort ones.

Variation selectors other than U+FE0E and U+FE0F, such as U+FE00 or the ideographic ones from U+E0100, follow another rule. A font can hold a record for such a selector in its format 14 subtable without listing the character before it, and TextKit counts that record. A font whose descriptor limits its character set holds such a selector exactly when the set does, whatever the font lists. A cluster with such a selector after its first character keeps the base font when that font covers the cluster and holds each such selector. Otherwise the cluster takes the first font of the cascade list that does, whatever U+FE0E and U+FE0F it holds. When no font does, the cluster keeps the base font if that font covers it apart from those selectors, U+FE0E and U+FE0F still included, and takes the provider's answer otherwise. A cluster that starts with such a selector, such as U+180B on its own, falls back as any other cluster does. So does a cluster that the base font covers with its selectors, when its glyphs in that font do not fit its presentation.

So TextKit gives 辻 followed by U+E0100 and A followed by U+FE00 in the system font PingFang HK, which holds a record for both selectors and lists neither sequence, although the provider answers PingFang SC for the first and the system font maps A. It gives 辻 followed by U+E010A Hiragino Sans, and it keeps 辻 followed by U+E01EF, which no font holds a record for, in PingFang SC. It moves 辻 followed by U+E0100 from Hiragino Sans limited to 辻 to PingFang HK, although Hiragino Sans lists that sequence. It gives ☀ followed by U+FE0E and U+FE00 in Apple Symbols, which has no record for U+FE00, Hiragino Sans from the cascade list, and ⛳ followed by U+FE0E and U+FE00 in Apple Color Emoji the provider's answer, STIX Two Math. It keeps ⚪ followed by U+FE00 in Hiragino Sans, which draws ⚪ as an outline (iOS 26.5 and 27.2 simulators, 2026-12-18). On iOS 27.2 it keeps 辻 followed by U+E0100 in PingFang SC limited to those two characters, while iOS 26.5 moves it to PingFang HK, so there the core follows iOS 27.2.

U+FE0F after a character without the `Emoji` property keeps the rule for U+FE0E and U+FE0F above, and there the core can differ from TextKit. Font fixing keeps A followed by U+FE0F in Georgia, but TextKit 2 draws it in Times New Roman, while the provider answers Times New Roman on iOS 27.2 and Helvetica on iOS 26.5 (iOS 26.5 and 27.2 simulators, 2026-12-17).

The provider's answer can cover only the start of a cluster. When it does not cover the whole cluster, the core takes the first font of the base font's cascade list that does, and it keeps the provider's answer when none does. On iOS that list holds the fonts of the base font's `kCTFontCascadeListAttribute`, then those of `CTFontCopyDefaultCascadeListForLanguages`, which leaves the attribute out. For 中 followed by U+0301 in the system font, the provider answers PingFang, which has no glyph for the mark, and the first font in the list that covers both draws the same glyphs that TextKit draws in Hiragino. In Helvetica Neue whose descriptor lists PingFang SC and then Hiragino Mincho W6, TextKit gives the same cluster Hiragino Mincho W6 (iOS 27.2 simulator, 2026-12-17).

A font fits a cluster's presentation when shaping gives the cluster color glyphs, as `docs/DisplayList.md` defines them, in emoji presentation, and outline glyphs in text presentation. A cluster asks for text presentation when U+FE0E follows its first character. Otherwise it asks for emoji presentation when it holds U+FE0F or a character whose default is emoji. Any glyphs fit a cluster that asks for neither, such as a bare ❤, which TextKit keeps in Apple Color Emoji after 😀 (macOS 27.0.1, 2026-12-17). The shaped glyphs decide the fit, not the character map, because Apple Color Emoji maps the regional indicators of 🇯🇵 and the parts of 1️⃣ to glyphs without images, and shaping turns each sequence into one color glyph.

The core caches only the answers for a cluster alone, keyed by the base font instance, the language and the cluster's whole text, which holds any variation selector. It caches none for a cluster longer than 64 bytes and asks the provider about such a cluster each time, so a cluster that grows one character at a time as text streams in leaves no copy of each of its beginnings. Such an answer depends on nothing outside its key, because anything else that Core Text's answer depends on, such as the cascade list of the base font, is part of the instance. Whether a cluster keeps the font before it is decided every time from that font's character map. No font therefore depends on the order in which the process first met the text.

After shaping, the core checks each run for the missing glyph and for glyphs that do not fit their cluster's presentation. A cluster that shaped to either is looked up again on its own, through the provider and the cascade list, unless its font already is the answer for it alone. That answer is final. When it changes a font, the other clusters take their fonts again in order, so a cluster keeps a font from the cluster before it only when that cluster ends up with it. The core then shapes and checks the text again. When that check finds more such clusters, only they take their fonts for them alone, and the core shapes the text a third and last time, so the work stays linear in the length of the text. A cluster that no font can show keeps the missing glyph, and a cluster whose glyphs in its final font do not fit keeps those glyphs, as TextKit does in both cases. A lone regional indicator is such a cluster, because Apple Color Emoji has only an outline glyph for it. So is ☕ in Menlo, because Menlo has an outline glyph for it and Core Text keeps Menlo for it alone. A variation selector, modifier or joiner that arrives in a later append changes its cluster, so the invalidation rule in [Streaming](#streaming) lays that cluster's line out again. The parity tests stream these sequences one character at a time. The corpus also holds these samples.

- Hangul followed by Han or by 、, and clusters of different fallback scripts and emoji next to each other in each order.
- 中 followed by U+0301, in the system font and in Helvetica Neue with a cascade list of its own, and 漢**字** with its second character bold.
- ❤ followed by U+FE0E and ❤ followed by U+FE0F, alone, after other emoji and next to each other in both orders.
- A bare ❤ after ❤ followed by U+FE0F, after 😀 and after a flag, and a flag that streams in one regional indicator at a time.
- ☺ in Menlo, with and without U+FE0E after it.
- ©, 1 and ↔ in the system font, each followed by U+FE0E, and 你好世界 after U+E000.
- ☕ after 😀✉, with and without U+FE0E after ✉, a bare ✉ after ✉ followed by U+FE0E, and ☕ in Menlo.
- ㊗ after 漢, and e in Menlo whose descriptor holds an empty character set.
- e followed by U+0332 after あ in Georgia, and 辻 followed by U+E0100 after あ in Georgia.
- ⚙ followed by U+FE0E after 🂡.

Parley's font collection, Fontique, was the alternative. On Apple platforms it scans every installed font file when it starts. It chooses a fallback font once for each script by asking Core Text with a sample text of that script, and it rejects fonts with `hvgl` outlines, so Chinese text falls back to Heiti instead of PingFang (fontique 0.14.0, read 2026-12-15). A choice for each script can miss a symbol that Core Text finds for the exact text. [linebender/parley#678](https://github.com/linebender/parley/issues/678) reports U+276F missing, and Core Text resolved it in a check on 2026-12-15. A report that Fontique's choice can differ from one process to the next ([linebender/parley#1032](https://github.com/linebender/parley/issues/1032)) is unconfirmed, filed on 2026-12-15 with no reply yet. Engines that do not ask the platform show the same kind of gap. Flutter's CJK fallback on iOS draws one weight lighter than native text ([flutter/flutter#198286](https://github.com/flutter/flutter/issues/198286), read 2026-12-15). Each of these breaks parity with TextKit or adds startup time, and the platform already knows the answers.

## Shaping

Shaping sits behind a trait, so a platform can bring its own shaper and still share line breaking, bidi and the display list.

```rust
trait Shaper: Send + Sync {
    fn shape(&self, paragraph: &Paragraph, range: Range<usize>, glyphs: &mut GlyphBuffer);
}
```

A `Paragraph` holds a paragraph's text and its runs, each with one font instance, one script, one bidi level, one language and one set of features. `shape` shapes the text in `range`, which counts bytes of the paragraph's UTF-8 text, and uses the text around it as context, the way a line is shaped within its paragraph. `GlyphBuffer`, named after HarfRust's, holds glyph ids, advances, offsets and each glyph's cluster, with two flags for each glyph. One flag marks that a line break before the glyph would shape the text on either side differently. The other marks that the glyphs before it cannot be kept when the text after it changes, which HarfRust calls unsafe to concatenate. HarfRust sets that flag only when the buffer asks for it with `PRODUCE_UNSAFE_TO_CONCAT`, so the HarfRust shaper always asks.

HarfRust's `Font` and `ShapePlan` are `Send` and `Sync`, and its `ShaperFont` is neither (harfrust 0.16.2, read 2026-12-15). The shared font state therefore keeps a `Font` and the shape plans of each instance, and each call builds the `ShaperFont` it needs on its own stack.

Two shapers are candidates on iOS, and the prototype's numbers choose between them. Android uses HarfRust either way. parley_engine depends on HarfRust, so HarfRust stays in the binary whichever shaper iOS uses.

HarfRust, the Rust port of HarfBuzz, shapes in the core on every platform. One shaper means one behavior to test, it runs on any thread without crossing into the platform, and the Rust tests see the glyphs that the phone draws. The risk is parity with Apple's own fonts, which rely on AAT tables, the tracking table and Apple's handling of emoji sequences. In checks on iOS simulators, HarfRust matched Core Text for most fonts and sizes and differed for emoji and Devanagari. For the system font at four sizes it was exactly one font unit wider for every glyph, and body text takes three of those sizes at the accessibility text sizes, as the [checks](TextEngineMeasurements.md#checks) record. That error came from the `trak` table, whose fraction HarfRust kept where Core Text cuts it, so the core corrects it in the font instance instead of sending the system font to Core Text. The provider measures the tracking that Core Text applies to each instance, and the core adds it to each glyph in place of the table's, as [font instances](#font-instances) describes. Flutter's engine shapes with HarfBuzz on iOS, and an open report says its letter spacing differs from native text, though the cause is not confirmed ([flutter/flutter#150824](https://github.com/flutter/flutter/issues/150824), read 2026-12-15).

Core Text shapes on iOS behind the same trait. It builds one `CTTypesetter` for each paragraph and shapes a range as a `CTLine` of that typesetter, the way TextKit shapes a line, so the context across runs and directions is the context TextKit uses. It costs an attributed string for each paragraph, a second shaper whose behavior differs on Android, and unsafe code that calls Apple APIs from Rust. The Core Text shaper takes each run's font from the core, because a `CTLine` does not follow TextKit's fallback rule. For 漢字한국어漢字 a `CTLine` put the last two characters in PingFang, where TextKit's font fixing chose Apple SD Gothic Neo, as the [checks](TextEngineMeasurements.md#checks) record. Where Core Text still substitutes a font inside a line, the line reports it, so the display list stays exact. GPUI, a Rust UI framework, also builds a Core Text line from attributed text and reads its runs (read 2026-12-15).

The prototype decides with advances first and pixels second. For every sample of the text-correctness corpus at every Dynamic Type size, it compares the advance and position of each glyph from each shaper with Core Text's, against the bar in [TextEngineMeasurements.md](TextEngineMeasurements.md#risks). It then compares pixels with TextKit, counts the samples whose fallback font differs, and measures layout time and binary size. If HarfRust meets that bar on every sample and size, it shapes on iOS, because one shaper then serves every platform. If it fails only some fonts, the trait allows a split by font, and Core Text shapes those. If it fails broadly, Core Text shapes on iOS. Either way the Core Text shaper stays in the iOS build as a fallback that a runtime switch can select, so a font that a new iOS ships and HarfRust mishandles needs no library release.

### Line ends

The core shapes a paragraph and breaks it on the shaped advances, and it never cuts shaped text at a line end without checking. At each candidate end, the breaker reads the break flag of the glyph after the break. If the break is unsafe, it shapes the end of the line and the start of the next line again, with the paragraph around them as context. If the reshaped line no longer fits, it backs up to the previous opportunity and checks again. A break inside a shaped cluster, where one glyph covers several grapheme clusters as a ligature does, is unsafe whatever the flags say, because no glyph starts there to carry a flag. Parley 0.14 breaks lines the same way, reshaping only the edges marked unsafe, treating a break inside a cluster as unsafe and checking whether the reshaped line still fits (parley 0.14.0, read 2026-12-15).

Kerning sits on the advance of the first glyph of a pair, as Core Text puts it, so a line that ends between the two glyphs measures as Core Text measures it. HarfRust gives the second glyph half of the kerning from a font's `kern` or `kerx` table, as an offset and the same change to its advance. The HarfRust shaper moves that half onto the first glyph's advance, and every glyph draws where it did, as the [checks](TextEngineMeasurements.md#checks) record. It leaves the offsets alone in a font whose `GPOS` table can apply a feature other than the ones that attach marks, such as `halt`, because such a feature moves a glyph by an offset that is not kerning, and in a font whose `kern` or `kerx` table runs a state machine, which can move a glyph for the glyphs after it. It also leaves them when a mark, U+200C, U+200D, U+034F or U+FE0F lies between the two glyphs, because Core Text does not kern across them, while it does kern across a zero width space and the other characters that shaping hides.

A character that ends a line shapes with the glyphs before it, as the glyph that the font maps to it or as the space glyph when the font maps none, and then takes no glyph, so the glyph before it keeps the kerning of that pair, as in Core Text. In `.SFNS-Regular` at 53 points that narrows a period that ends a paragraph by 2.59 points, left to right and right to left (macOS 27.0.1, 2026-12-20).

A nonspacing mark in a font with a `morx` or `mort` table and no `kerx` table takes the advance that Core Text gives it, which depends on its script (macOS 27.0.1, 2026-12-19). A glyph counts as such a mark when it stands for nonspacing marks of the text and, in a font with a `GDEF` table, that table classes it as a mark too.

- In the scripts that `KEEPS_MARK_ADVANCES` lists, such as Devanagari, Thai and Tibetan, it keeps the advance of the `hmtx` table.
- In Arabic text, it keeps the advance that HarfRust gives it. Core Text takes the advance of a mark after its base away there, as HarfRust does, and keeps what a state table of the font's `kern` table moves onto a mark.
- In other text, it has no advance. The exception is a mark that starts a line, as `shape` decides for the marks that it moves, in a font without a `GPOS` table. That mark keeps its advance even where HarfRust sorts it after other marks by combining class.

A glyph that the `GDEF` table classes as a mark but that stands for other characters, such as the second hand of an emoji handshake in Apple Color Emoji, keeps the advance of the `hmtx` table. Every other glyph keeps the advance that HarfRust gives it. HarfRust 0.16.2 takes mark advances away only in a build with link-time optimization and keeps them in other builds ([harfrust#736](https://github.com/harfbuzz/harfrust/issues/736), read 2026-12-19). The HarfRust shaper therefore sets them itself, and CI also runs the layout crate's tests with the release profile.

Core Text reports no flag for an unsafe break, so the Core Text shaper marks every break unsafe. The breaker then shapes every line again as a `CTLine` of the paragraph's typesetter, checks its width and backs up if it overflows. The prototype measures what that costs before the shaper is chosen.

## Line breaking and bidi

The core breaks lines itself. ICU4X's segmenter finds break opportunities by UAX #14, and the core resolves bidi levels by UAX #9, both through the analysis in Parley's lower layer, parley_engine. ICU4X's stable constructors follow UAX #14 of Unicode 15.1 (icu_segmenter 2.4.0, read 2026-12-15). The core's own character tables follow Unicode 18.0, so a character assigned after 15.1 breaks with the default class until ICU4X moves on.

Breaking is greedy at the paragraph's width, apart from the push-out described below. A word wider than the line breaks right after the last no-break space in it that fits, as TextKit 2 does, and the spaces before that end hang as at a break opportunity (macOS 27.0.1, 2026-12-18). When no such space fits, the word breaks between grapheme clusters. When the line fits up to a soft hyphen in the word but not with its hyphen, it ends after such a space only when that space comes before the soft hyphen. Otherwise it breaks between grapheme clusters with no space hanging, as TextKit 2 does. It still ends after the space when the search checked more than 32 possible line ends for each byte of the line that such a break gives. Only text whose content grows without growing wider gets there, such as glyphs of no advance or a large negative kerning, and the bound keeps layout time linear in the length of the text. A line breaks inside a grapheme cluster only between a space and a combining mark or joiner after it, where UAX #14 lets it and TextKit 2 does too. The mark then starts the next line and moves right as it would at the start of a paragraph, but the breaker measures that line with the mark beside the space, as TextKit 2 does, so the drawn line can be wider than the paragraph (macOS 27.0.1 and the iOS 26.5 and 27.2 simulators, 2026-12-18). TextKit 2 measures a line that holds a tab, ends right before one or draws a hyphen with the mark moved, and so does the breaker (macOS 27.0.1, 2026-12-18). TextKit 2 keeps some pairs of marks in place there, such as U+0308 and U+0301 in Arial, which the core still moves (macOS 27.0.1, 2026-12-18). Tab stops come from the paragraph style, as list markers and code blocks need, and hyphenation stays off, as it is in the renderer today.

The renderer sets TextKit's `.standard` line break strategy, which applies the strategies Apple uses for labels. One of them, Hangul word priority, keeps Korean words whole. In TextKit 2 it changed where a Korean sample broke at most widths and where an English sample broke at none, as the [checks](TextEngineMeasurements.md#checks) record. The core matches it by dropping every opportunity between two Hangul characters. ICU4X's keep-all option would also drop the opportunities between Chinese and Japanese characters, so the core filters the opportunities itself. Another strategy, push-out, ends the first line after the start of the text or a line end one break opportunity earlier when the rest up to the next line end is a single short word. The core does the same under the conditions that its typesetter documents, measured against TextKit 2 on macOS and on iOS simulators, as the [checks](TextEngineMeasurements.md#checks) record. Apart from push-out, `.standard` left the breaks of Japanese text as the default strategy leaves them.

Thai, Lao, Khmer and Burmese put no spaces between words, so their break opportunities need a dictionary. The core takes them from the platform through the break iterator. On iOS it segments those runs with `CFStringTokenizer` and its line break unit, and on Android it is ICU's line break iterator. After an append, the core asks it only about the run of such a script that holds the change. ICU4X's dictionaries for the four scripts take more than the core's whole budget of 800 KB, as the [checks](TextEngineMeasurements.md#checks) record, and their breaks would not equal the platform's. parley_engine's `complex-scripts` feature stays off, so its analysis leaves those runs without opportunities for the break iterator to fill.

That greedy breaking on these opportunities reproduces TextKit's lines is a hypothesis, not a fact. Apple does not document how TextKit chooses among opportunities or what else its strategy changes, and the same holds for whether the tokenizer's breaks equal TextKit's. The line test therefore compares the range of every line with TextKit's across a sweep of widths, and each difference is fixed or accepted by the rule in [TextEngineMeasurements.md](TextEngineMeasurements.md#accepted-line-differences).

A first check already found a difference. On an iOS simulator, TextKit broke a Latin sample earlier than a first layout in Rust at the same width, with either of two shaping setups (2026-12-15). Line fragment padding is not the cause, because the renderer sets it to 0. The lead is the optical size. The system font's default instance is narrower than the 17 pt instance that Core Text uses, as the [checks](TextEngineMeasurements.md#checks) record, so a shaper without Core Text's axis values fits more text on a line. The cause is found before step 2's golden tests.

The core reorders each line on its own by rule L2, after rule L1 gives trailing whitespace the paragraph's level. A paragraph takes its direction from its first strong character, as [Engineering.md](Engineering.md#text-correctness) requires, and code stays left to right.

Parley's own layout and line breaker was the alternative. It lays out every line of a paragraph again on each change, which a long paragraph that streams in cannot afford, and its layout object stays alive after the display list is built. It also shapes a tab like any other character and has no tab stops ([linebender/parley#302](https://github.com/linebender/parley/issues/302), [linebender/parley#934](https://github.com/linebender/parley/pull/934), read 2026-12-15), and code blocks need tab stops. The core uses the layers below it, which are the analysis and HarfRust.

## Streaming

An append is not local. Appending a character can change the bidi levels of text many lines back without changing the paragraph's direction, because UAX #9 resolves neutral characters and bracket pairs from the text after them. With ICU, appending ג to `A אב` followed by 60 copies of `! ` raised every `!` from level 0 to level 1 while the paragraph stayed left to right (2026-12-15). A dictionary break in Thai can move when a later character arrives. A closing `**` restyles the text before it and removes the asterisks from the rendered text. A paragraph that becomes a heading arrives as an Update of the same block. No line is safe only because it came before the append.

When a paragraph's records change, the core finds where to start again in three steps.

1. It builds the paragraph's rendered text and style runs and finds the first offset where either differs from the previous version.
2. It analyzes the whole paragraph again, which gives break opportunities, grapheme boundaries and bidi levels, and finds the first offset where any of them differs.
3. It lays out again from the first line whose decision depends on anything at or after the earlier of the two offsets, or that ends after the point where shaping starts again, and keeps every line before it.

A line's decision depends on the text from its start to the first break opportunity that did not fit, so the core keeps that offset for each line and compares with it.

Shaping starts again at a cluster boundary that is safe on both sides. The core walks back from the first changed offset to a boundary whose old glyph is clear of the unsafe-to-concatenate flag and that does not lie inside a shaped cluster. It shapes from there and checks that the newly shaped glyph at that boundary is clear of the flag too. If it is not, the core moves to the next such boundary further back and shapes again, as HarfRust's documentation of the flag describes (harfrust 0.16.2, read 2026-12-15). A kept line must end at or before the boundary where shaping starts again, so a retry that moves the boundary into a kept line makes layout start again from that line.

Core Text reports neither flag, so the Core Text shaper starts shaping again at the start of the first line that the change affects. The lines before it keep their glyphs, because each line is a `CTLine` of its own range, which is how TextKit shapes them too.

A paragraph that holds no right-to-left text skips bidi altogether, because every level is 0. The core checks only the appended text for characters of the classes R, AL and AN and for the formatting characters that start right-to-left text. Most streamed paragraphs take this path. A line of code does not wrap, so it needs no break opportunities. Without right-to-left text, its analysis reads only the appended text and the cluster before it.

An open paragraph keeps its analysis, its shaped runs and, for each line, the offset that its decision depends on. When a later paragraph starts or the document finishes, the paragraph closes and keeps only its display list and its rendered text. A change to a closed paragraph lays it out fresh.

Before shaping starts, an append costs four parts. The thread that owns the parser copies the changed paragraph's records, its source text and the strings they reference into its input. The core builds the paragraph's rendered text and style runs, analyzes the whole paragraph, and later publishes the new display list. Publishing, shaping and breaking grow with the append and with the lines it changes. Copying, building and analysis read the whole paragraph on every append, so a paragraph that streams in many appends costs quadratic work over the stream. That is an exception to the rule in [Engineering.md](Engineering.md#performance) that the work of an update grows with the update, and step 2 of the migration names it there.

[TextEngineMeasurements.md](TextEngineMeasurements.md#budgets) bounds the four parts of one append together, at 20,000 UTF-16 units, at the 65 KB paragraph in `fixtures/documents/paragraph.md` and at a paragraph as long as a whole reply. A paragraph always coalesces appends. While a job lays the paragraph out, later appends wait, and the next job takes all of them at once. Coalescing lowers how often the paragraph lays out, but each job still reads the whole paragraph. When an append misses the bound at any of the three sizes, copying, building and analysis therefore resume from a point before the change instead of reading the whole paragraph. A change that genuinely reaches back, such as a level change many lines up, lays out from that line, and its cost grows with the lines it changes.

A width change lays out every paragraph again. The platform asks for the paragraphs near the visible area first and for the rest afterwards, spread over the cores. Shaped runs are kept only while a paragraph is open, because they cost more memory than the display lists they produce. Android's text stack keeps a shared cache of 5,000 layout pieces, so that a new width costs little more than line breaking (read 2026-12-15). This design leaves such a cache out until the prototype shows that laying out again over all cores is too slow. Shaping stays a separate step from breaking, so the cache can come later without changing the display list.

A property test streams each document of the corpus in random chunks and compares the incremental layout with a fresh layout of the same text after every append, not only after the last one. Its corpus adds streams built to break locality, such as brackets and neutrals that change earlier levels, Thai text whose breaks move, and emphasis that closes. In Rust, the break iterator for the Southeast Asian scripts uses ICU4X with its dictionaries, which only the tests use.

## Threading

The core owns no threads. A layout call is a pure function of the paragraph's input and the shared font state, and it runs on any thread. The platform schedules the calls. iOS can then give the paragraphs on screen a higher quality of service than the rest, and Android can use its own executors.

Each paragraph's input is identified by its version, and a layout result belongs to the version it was computed from. A job records the version of each paragraph's input that it lays out. When it ends, the main actor commits its results as one value and leaves out each paragraph whose input has a newer version, which a newer job lays out. Heights, display lists and geometry therefore change together, and no frame or query sees the height of one layout with the lines of another. An append or an attachment that changes size changes only its own paragraph's input, so a full layout after a rotation still commits every other paragraph while a reply streams. A new theme or width changes every input and stops the running jobs, which check between paragraphs. Today's renderer works the same way, with a new generation only for a new text, width or style, and with an append's results installed block by block. A test completes jobs in the reverse order of their start, also after an attachment changes size, and checks that only results for current versions commit.

The main thread reads display lists and answers geometry queries, and a render queue encodes drawing, as [Strips](#strips) describes. The main thread does not shape text, with one exception that today's renderer makes too. Before a document first appears, the paragraphs that cross the visible area lay out on the main thread, so the first frame shows text, and a job lays out the rest. A paragraph lays out this way only when its input holds at most 2,048 UTF-16 units, the limit that today's renderer sets for its layout units, so the work is bounded by the short paragraphs that cross the screen. A longer paragraph keeps its estimated height and shows nothing until its job commits, as a long unit does today, and its job runs at the highest quality of service. A paragraph that scrolls into view before its job reaches it follows the same rule.

A cold first frame also needs the glyphs that the atlas lacks. After the main thread lays out the first screen, it rasterizes them across cores with `DispatchQueue.concurrentPerform` and waits for them before it draws, and that time counts toward the time to the first text. The measurements include a cold open, and a fast scroll into a discarded document that holds one very long paragraph of mixed-direction text.

The shared font state holds the font instances with their tables, HarfRust's fonts and shape plans, the extents of the glyphs that layouts measured, and the fallback cache. Layout mostly reads it. It takes a lock to add an instance or a fallback answer, and it finds a shape plan or a glyph's extents under a read lock and takes a write lock to add one. Scratch buffers for analysis and shaping come from a pool, and each thread holds one set at a time. A set goes back to the pool only after a paragraph of at most 1,024 bytes of UTF-8, and the pool keeps at most 4 sets, because a set keeps buffers sized to the longest paragraph it laid out. A fresh set costs 1 to 5 µs, about 2% of the layout of a paragraph of 1,024 bytes and less of a longer one, as the [checks](TextEngineMeasurements.md#checks) record.

Workers also rasterize, but only for the paragraphs near the visible area, because a long Chinese reply has more distinct glyphs than the gray atlas holds. After a job lays out such a paragraph, it rasterizes with Core Text the glyphs that the atlas lacks, and the render queue only copies the bitmaps into the atlas. A glyph evicted after that is rasterized on the render queue when a strip needs it, which the eviction rate bounds. In the drawing prototype, rasterizing on first draw made the first open of the long reply slower than synchronous tiles, as its [row](TextEngineMeasurements.md#drawing-prototype) records.

A thread pool inside the core, such as Rayon, was the alternative. It would hide priorities from the platform's scheduler, add binary size and serve no purpose on the web.

## Memory

A closed paragraph keeps its display list and its rendered text as UTF-8. An open paragraph also keeps its analysis and shaped runs until it closes. Scratch buffers return to the pool after each layout of a paragraph of at most 1,024 bytes while the pool holds fewer than 4 sets, so the pool keeps about 1.3 MB at most.

With the sizes in the [display list](#display-list)'s table, Latin text costs about 8 bytes for each UTF-16 code unit in glyphs, 1 to 3 bytes in lines and runs, and 1 byte in rendered text, about 11 bytes in all. A table row costs more for each code unit, because it has many short runs, and so does Chinese text, which takes 3 bytes of UTF-8 for each code unit. The target is therefore relative. Everything that a laid-out reply keeps stays within a third of TextKit's estimate for the same reply, and the memory of open paragraphs is reported on its own, because their analysis and shaped runs cost more than their display lists.

Drawing has costs of its own that do not grow with the text. A strip takes 4 bytes for each pixel of its view's width and of its 128 points. The strips that layers show cover the visible area, the lead ahead of the scroll and 128 points behind it, as [Frames](#frames) describes, so they stay near that area at the screen's width however many documents are open. The strip cache keeps other strips up to a budget sized from the screen, and while no layer shows a strip, the system may discard its pixels and does not count them in the app's footprint. The atlas stays near its bound, as [Atlas](#atlas) describes. The Metal device and its pipelines, font tables, the shaping state of each font and the fallback cache add to this, and the prototype measures each.

The measurements keep two numbers apart. Retained layout counts what laid-out replies keep. Process footprint counts everything while the long reply scrolls, including strips, the atlas and fonts. [TextEngineMeasurements.md](TextEngineMeasurements.md#budgets) sets a bar for each, and step 6 of the migration needs both bars met before Metal becomes the only renderer.

Freeing a reply drops its display lists, which are a few arrays for each paragraph, so it costs far less than releasing TextKit's objects. The platform still drops them off the main thread, as it does today.

## Drawing on iOS

Metal draws the text from a glyph atlas, and Core Text rasterizes each glyph, so a glyph looks the way TextKit draws it. The cost of scrolling moves from rasterizing tiles with Core Graphics to encoding a few thousand quads. This section holds every drawing rule that the surface and a host's renderer share.

Drawing display lists into tiles with Core Graphics, as the renderer does today, was the alternative. It keeps rasterization exact, but it keeps the main-thread cost of drawing tiles during fast scrolling.

### Strips

Text draws into strips 128 points tall. A render queue draws each strip off the main thread into a texture backed by an `IOSurface`, and an ordinary layer in the document's view shows that surface as its contents. Core Animation moves the strips in the same transaction as the views beside them, and the main thread never takes a drawable or waits for the GPU. The host asks for the strips of the rows that the scroll is about to bring on screen, from the row positions of its layout, so a row's strips are usually drawn before the row appears. The strip cache is sized from the screen and that lead.

Two other presentations lost on the phone (2026-12-17). The Metal layer that strips replaced took its next drawable and waited for the GPU on the main thread. In its turns over 8.3 ms, those took 3.4 ms and 2.1 ms at the median. With cell heights from the layout and cells placed by frames, the layer still kept 17 to 27 such turns in each run, against 28 to 53 without them. A `CAMetalLayer` that a `CAMetalDisplayLink` drew on a thread of its own reached 0 such turns with those heights. Its drawables reached the screen apart from the transaction that moved the layer, though, so its text stood up to 76 points away from the views beside it and some rows stayed blank. Its runs also peaked at 538 to 654 MB, against 177 to 220 MB for the layer and the strips. Strips reached 0 turns over 8.3 ms in every scroll, fling and reversal once cells took their heights from the layout and placed their views by frames. In a capture of the screen, they were never more than 3.5 pixels from the views beside them, the same as the layer. Without those two changes, a turn where a cell entered still took up to 9.4 ms, mostly in UIKit's self-sizing and the code cards, so a host has to be able to size its cells from the layout. These are two runs of each case, so they are preliminary. [TextEngineMeasurements.md](TextEngineMeasurements.md#presentations-on-the-phone) has the runs.

### Frames

A view shows a strip from the cache only if both the strip's key and its signature match. The key holds what makes the strip's text and what resolves its colors, and the list below names both. The signature holds the strip's height and, for each unit that the strip draws, the unit's serial, its top and the heights that its lines cover. A strip therefore draws again when the units that it draws change or move within it, and when its view's width, display scale, appearance, size class or user interface idiom changes. A new style lays out every unit again with a new serial, so it draws every strip again too. An idle view draws nothing.

The strips stack up and down from an origin that moves with the text at the top of the visible area. The signature measures each unit from the strip's top, rounded to whole pixels. A change above the visible area therefore moves the strips below it together with their text, and they keep their images. Tiles, backgrounds, code cards and the views of renderers round every height from the same origin, so text keeps its pixels when tiles draw it in place of a strip.

A strip draws every line that comes within 48 points of it, clipped to the strip, because a line's ink can reach past its box. A view shows the strips within the lead of its visible area in the direction of the scroll and within 128 points on the other side. The lead is the distance that the scroll covers in 0.1 seconds, at least 256 points and at most the 1,200 points of a scroll at 12,000 points a second. The scroll's speed comes from the last two layout passes that found the visible area in different places, because UIKit can lay a view out more than once between two moves. Outside a scroll view, nothing clips a strip that reaches past the view. There the view asks only for the strips of its bounds and cuts the last of them at its bottom edge. A strip without units, such as one that a code card fills, gets no layer.

The view asks for the strips of its visible area first. Until each of them is ready, the view draws all its text in tiles and keeps the strips that are ready in hidden layers, so the cache's budget cannot take them away. In the first layout pass that finds them all ready, it shows those layers and removes the tiles that they replace. That holds for the first screen and after a new width or scale. While the visible area has no strip, as on a screen of code cards, the view keeps drawing tiles.

Once the view shows strips, it shows a change of the reply or of its appearance only together with the strips of the change. After a change, the view keeps showing the layout before it until the strips of the new layout are ready within 128 points of the part of the view that will then be visible. That part is the visible area, moved to where the view will scroll, as [Keeping the reader's place](#keeping-the-readers-place) describes. Meanwhile the reply reports the earlier layout's height to the host, the code cards and the views of renderers resolve their colors with the earlier traits, the views of renderers keep their SwiftUI environment, and the backgrounds and the selection stay where the earlier layout put them. Until the layout pass that shows the new layout, a tap opens only a link that a shown strip draws. A copy and a selection gesture first show the new layout, so they find the text on screen, and the view starts no wait until the gesture ends. After a reset, a copy button copies nothing until that pass. That pass gives the views of renderers the new environment before it measures them. It then shows the new layout with its height, strips, tiles, code cards and their colors, backgrounds and selection. The view does not wait while the SwiftUI view of a streaming block on screen has new lines, because SwiftUI shows them at once, and tiles then draw the text whose strips are not ready. VoiceOver reads the new layout at once.

After a new style, a built-in block with laid-out text keeps the style of that layout until a job lays it out again. Its padding, background and code card keep that style too, and so does the spacing between it and the block above. No such block therefore shows any part of the new style before its text. A block without laid-out text takes the new style at once, so the reply places every block again at once. The blocks below it then move with its new padding, and the text at the anchor stays in place. While the job runs, a block keeps the places of the text it shows. If a view lays out more of the block on the main thread meanwhile, the new text takes the style of that text, and the rest of the block keeps its estimated height in that style. The block's place, card and height therefore stay in one style until the job's results arrive. A block without laid-out text is laid out in the new style. The job's results then replace all text in the earlier style, including text that a view laid out after the job started.

The views that renderers of the app draw for code blocks do not wait for the layout job. The view starts to measure them again in the new style in the layout pass that shows the new layout. If the measurements take longer than the budget of that pass, later passes measure the rest. The views can therefore change size before the text around them does.

A strip that only moved keeps its image, and its layer moves. Only a strip whose units changed draws again. Its layer shows its earlier image until the view shows the new layout, while the new image waits in a hidden layer from the moment it is ready. The layout pass that shows the new layout then only reveals the hidden layers and removes the layers they replace, so the earlier images go in that pass. A hidden layer keeps its strip even if the cache's budget drops it, and the system cannot discard the strip's pixels.

A wait ends early after 50 ms, and when a scroll shows a part of the view that the shown layers did not draw, such as text that is not laid out yet or the block of a renderer whose view is not made yet. Once a wait ends, or a change that needs no wait has the host scroll by the distance that the text moved, a further change before the layout pass that shows the new layout starts no wait. The height and the scroll that the host received then stay, and tiles draw the text of that further change whose strips are not ready. The limit therefore counts from the change that started a wait. On the phone, the longest of 1,359 waits lasted 26.7 ms and the next longest 13.3 ms, so the limit leaves almost twice the longest. [Changes shown with their strips](TextEngineMeasurements.md#changes-shown-with-their-strips) lists those waits. The view then shows the new layout, and tiles draw all the text until each visible strip is ready. They do the same when a scroll brings a strip on screen before it is drawn. No text then draws twice, and no strip shows text that the shown layout no longer has. The host's own views can show the new appearance during a wait, as the background behind the reply does after a switch to dark mode.

The benchmark keeps two numbers apart. A frame with stale strips shows a visible strip with content from another layout than the view's, or no strip where that layout has text, and its bar is 0. A wait lasts from a change until the strips of the new layout are ready, and the view shows the layout before the change meanwhile. The view then shows the change in the layout pass of the next frame, as it would without a wait, so a wait within one frame shows the new text at most one frame late. A wait is the latency of the new text, not a defect, and its bar is one frame. A change that draws every visible strip again, such as a switch to dark mode, waits up to two frames on a screen at 120 Hz.

The render queue encodes one strip at a time into a texture of its own, and the GPU draws up to two at once. A strip goes out once its command buffer completes. One cache serves every view. It keys a strip by what makes its text and by what resolves its colors.

- The text comes from the reply, the reply's count of resets, the view's width, the display scale and the strip's index.
- The colors resolve with the user interface style, the contrast, the user interface level, the display gamut, both size classes and the user interface idiom, on the main actor before the strip goes to the render queue.

The cache drops the least recently used strips that do not fit its budget. The budget covers the screen's height, the lead at the fastest scroll, the 128 points behind and two more strips, at the screen's width and scale, plus a quarter. On the iPhone 17 Pro that is 44,465,220 bytes (iOS 27.0.1, 2026-12-17). While no layer shows a strip, its surface is purgeable, and the cache makes it nonpurgeable again before it hands the strip out, or draws it again if the system discarded its pixels. A memory warning or a move to the background drops every strip that is not drawing, and no strip starts while the app is in the background. A strip that fails draws once more, so a strip that fails as the app leaves draws when it returns. If it fails again, its view goes back to tiles until the strip's units change. A strip asked for again while it draws draws once more after it finishes, with the newest units, and a view shows it only if the view still wants those units. If a strip's reply no longer exists or has reset by the time the strip's turn to draw comes, the cache drops the strip instead.

A host asks for the strips of rows that the scroll is about to bring on screen with `prepareStrips(of:in:width:traits:)`, from the row positions of its layout. The benchmark asks in each frame for the rows within a screen and a half ahead of the scroll, plus the distance that the scroll covers in 0.15 seconds.

Glyph origins follow Core Graphics. Outline glyphs sit on whole pixels in y and on one to three subpixel positions in x by their size in pixels. TextKit draws each line from its origin on the baseline, and Core Graphics moves a color glyph's image to whole pixels from that origin. The image therefore keeps the origin's fraction of a pixel, and Core Graphics resamples it for that fraction. The [checks](TextEngineMeasurements.md#checks) record where Core Graphics switches between one, two and three positions and how finely it resamples an image. The atlas keeps a gray bitmap for each subpixel position that a glyph uses. It keeps a color bitmap for each fraction of a pixel that a color glyph's line starts at, in steps of 1/2³¹ of a pixel, because Core Graphics resampled a 58-point image at a scale of 3 differently for fractions 1/65,536 of a pixel apart. A fraction exactly on a step stays apart from one between two steps, because a 17-point image drew differently there. Color glyphs draw opaque whatever the alpha of the text's color, as TextKit draws them. A document's origin snaps to the pixel grid as well, so its glyphs do not shift between frames while it scrolls.

Overlapping glyphs follow Core Graphics as well. In one call of `CTFontDrawGlyphs`, Core Graphics draws the glyphs of some fonts into one mask that keeps the largest coverage of each pixel and fills the run's color through it once, so an Arabic join or a Devanagari headline is no darker where two glyphs overlap. In other fonts it blends each glyph over the ones before it. No documentation says which fonts merge, and [Checks](TextEngineMeasurements.md#checks) records the fonts that did. The renderer therefore asks Core Graphics on the render queue, once for each font and scale. It draws the font's first glyphs by index once, and twice at the same place in one call, and the font merges if the first three glyphs that can tell come out no darker. The answer depends on the font alone, not on the text drawn before. In a font that merges, the quad of an outline glyph lists up to three earlier glyphs of its run whose ink overlaps its own, among the eight before it, and the shader draws only the coverage that their bitmaps lack, scaled so that blending gives the merged result. A draw call binds up to four atlas pages, so those bitmaps need not share a page. Glyphs of different runs blend, as separate calls of `CTFontDrawGlyphs` do. In the demo, benchmark, fixture and test replies, no glyph overlapped more than two earlier glyphs of its run in a font that merges, so none fell outside those limits (iOS 27.2 simulator, 2026-12-20).

Strikethroughs and underlines are rectangles that the layout works out from the fonts of its Core Text runs, by the rules TextKit followed on the iOS 27.2 simulator (2026-12-20). A line is as thick as the font's underline thickness, rounded up to whole pixels. A strikethrough's top is half the font's x-height above the baseline less half the thickness, rounded to whole pixels. An underline's top is the font's underline position below the baseline less half the thickness, rounded to whole pixels, and at least one thickness below the baseline. Each run uses its own font, so an emoji or a fallback font for Chinese moves the line. A line starts at its first glyph's pen position, which is left of a mark that the font moves onto its base, and spans the glyphs' advances rounded up to whole points, without the whitespace that ends the line, whose font still counts. Struck runs of one color that touch join when their centers match, with the thicker line. Underlined runs of one color that touch join with the thickest line at the lowest center. An underline breaks around the ink of each glyph that reaches below the baseline, a thickness to each side, and leaves out a piece shorter than three quarters of a thickness. It crosses the ink of Han, kana and Hangul instead, while it breaks around Chinese and Japanese punctuation, fullwidth Latin letters and symbols such as ㈱. The renderer covers a rectangle's pixels as Core Graphics fills it, which rounds the edges to 1/256 of a pixel, counts the area in steps of 1/256 and stores one level less. With the exact area, a pixel where two pieces of a strikethrough meet drew 3 levels away from the tiles. In the tests' samples at each text size, at 2x and 3x and in light and dark, Metal and the Core Graphics path drew every pixel within 2 levels of the tiles.

How far a glyph composited by the GPU can differ from one that Core Graphics draws in place is measured on its own. The drawing prototype drew the same Core Text runs with Core Graphics and with Metal and compared the pixels. [TextEngineMeasurements.md](TextEngineMeasurements.md#drawing-baseline) records the result, which is the baseline for every other pixel comparison.

### Atlas

Every strip on a device draws from one atlas, whose glyph keys include the screen scale, so no glyph is rasterized twice. The atlas and the glyph renderer belong to the render queue, and each strip is one frame of the renderer. The atlas has pages of 512 by 512 pixels, which take 256 KB in gray and 1 MB in color. It evicts only at the start of a frame, on a memory warning and when the app moves to the background. A frame pins every page that it samples until the GPU completes the frame's command buffer, which the renderer learns from a completion handler. New glyphs go only into regions that no frame in flight reads, so writing them needs no other synchronization with the GPU. Vertex buffers rotate the same way and are reused only after their frame completes. If the atlas cannot take a glyph of a strip, because the glyph is larger than a page or memory runs out, the strip fails rather than draw without that glyph.

Task boxes and their check marks go into the gray pages too. The atlas rasterizes each with the Core Graphics path that tiles draw it with, at the box's place within a pixel, and the renderer tints it with the box's color as it tints an outline glyph. In the tests' task lists at each text size, at 2x and 3x and in light and dark, 99.75% of the pixels that boxes touch matched the tiles exactly, and the rest differed by 1 or 2 levels (iOS 27.2 simulator, 2026-12-20).

Each page has a generation, which rises when the page is evicted. A batch of vertices records the generation of every page it samples, and a frame builds again any batch whose page has a newer generation. A document that returns with an unchanged layout after another document reused its pages therefore draws the right glyphs.

The gray budget is 4 MB and the color budget is 8 MB, and the atlas goes over either one for as long as frames keep drawing from the extra pages. It counts rendered frames, which are strips. If the pages are over the budget, a frame start evicts the pages that no frame has drawn from for 120 rendered frames, least recently drawn first, until they fit. A screen that needs more pages than the budget therefore keeps all of them, whatever the strips, their overlap or the empty space in the pages. Measuring a glyph's ink copies it into a page, but it does not count as drawing from the page, so text that is measured and never drawn holds no page. Rendered frames stop while the app is idle, so a memory warning or a move to the background evicts down to the budget regardless of age. No eviction drops a page that a frame in flight samples. Eviction is by page, never by resetting the atlas, which in the drawing prototype made the render many times slower.

Other renderers' text atlases also free what goes unused instead of predicting their working set from the screen or the layers. Skia's glyph atlas defaults to 8 MiB and frees a plot that went unused for 32 flushes ([GrDrawOpAtlas.cpp](https://github.com/google/skia/blob/f5f189cf980aa8a51ebbc0e7a53b7450a696ee36/src/gpu/ganesh/GrDrawOpAtlas.cpp#L233-L234), read 2026-12-17). WebRender evicts only entries that have gone cold, with an age threshold in frames that falls as memory use rises, and it rasterizes an evicted glyph again when a frame needs it, as this atlas does ([texture_cache.rs](https://github.com/mozilla-firefox/firefox/blob/d1465cfe71183d702a80ed5c2897b87b83e9f5ba/gfx/wr/webrender/src/texture_cache.rs#L1113-L1216), read 2026-12-17). In the benchmark's flings, views drew about 50 strips a second, so 120 strips last about two seconds of flinging (iOS 27.2 simulator, 2026-12-17). An emoji that repeats on many lines of one paragraph takes a bitmap for each fraction of a pixel that those lines start at. A paragraph of 250 lines with four emoji each held 23 MB of color pages until 110 more strips drew, where one bitmap for each glyph would take 3 MB, as the [measurements](TextEngineMeasurements.md#emoji-off-the-pixel-grid) record. In the benchmark's runs a page came back within 82 strips, and no run went over a budget, as the [measurements](TextEngineMeasurements.md#atlas-page-age) record. Replies built to fill the atlas hold up to 24 MB of color pages or 16 MB of gray pages. Lower limits brought the 250-line emoji reply down to 9 MB, while a reply of distinct emoji and a Chinese reply stayed within 3 MB of their peaks down to a limit of 8 strips. In a fling reversal through each of these replies, a limit of 32 strips or fewer rasterized 2 to 28 times as many bitmaps on the render queue as the limit of 120 did for the same reply, so the limit stays at 120 strips. Before strips, a dense stretch of emoji at the largest text size, as tall as the Metal layer, needed 19 to 37 color pages, as the [color atlas](TextEngineMeasurements.md#color-atlas) measurements record.

### Staying in step with UIKit

Text drawn by Metal has to move with the UIKit views beside it, such as code cards, images and a host's own rows. Animations that the render server runs, such as a row that slides in, the keyboard or a rotation, move content without the app drawing each frame.

A strip is the contents of an ordinary layer in the document's view inside the scroll content, where it moves with the content and with the row as today's tiles do. Core Animation moves it in the same transaction as the views beside it, also during animations that the app does not see. A layer shows a strip only after the strip's command buffer completes, so it never shows a strip that the GPU has not finished, and the main thread neither takes a drawable nor waits for the GPU. The surface updates its strips in its layout pass, after a collection view has moved its cells for a new content offset. A collection view adds a cell to the window only once the cell meets the visible area, so a host asks for a row's strips before that, as [Frames](#frames) describes. A paragraph whose layout job has not committed stays blank until it does, as [Threading](#threading) describes.

A view that shows strips shows a change of its reply only together with the strips of the change, so its text never stands apart from its layout. [Frames](#frames) explains how. [Open decisions](#open-decisions) lists an animation that moves the content farther than the strips drawn ahead, and what a view shows once a wait ends early without tiles.

A `CAMetalLayer` that presented with the transaction ([presentsWithTransaction](https://developer.apple.com/documentation/quartzcore/cametallayer/presentswithtransaction), read 2026-12-15) and a `CAMetalLayer` that a `CAMetalDisplayLink` drew on a thread of its own were the alternatives, and [Strips](#strips) gives why each lost.

The measurement compares the text with a UIKit sibling in a capture of the phone's screen over USB, and the bar is 0 frames apart. The capture records about every second refresh at 120 Hz, so a mismatch that lasts one refresh can fall between two captured frames. A high-speed camera that films every refresh confirms a result of 0. The measurement covers each of these motions.

- A fling and its deceleration, scrolled by touches.
- A drag under the finger.
- An animated row insert.
- An animated scroll to the bottom, which a chat makes on every new message.
- A keyboard change.

The frame meter cannot show text and views apart. It measures gaps between display link callbacks and busy time on the main thread, not when a layer's content reached the screen. Strips stood at most 3.5 pixels from the views beside them in the phone's capture, which cannot tell such offsets from noise (2026-12-17).

### Blocks that keep their tiles

Strips draw a block only when the runs and rectangles that the block's layout gives hold everything TextKit draws for it. Any other block keeps drawing in tiles with TextKit. Step 6 of the [migration](#migration) deletes the tiles, so each block below has to draw in strips before that step. A unit that holds a formula, or a single `$` record that waits, draws in strips even when this list names it, as [Math](#math) describes. These keep their tiles:

- A block with struck text in a font whose x-height is not positive, because a strikethrough sits at half the x-height. On Mac Catalyst, Tibetan falls back to Kokonor, whose x-height is −6.695 points at 17 points, and TextKit still drew the strikethrough above the baseline (macOS 27.0.1, 2026-12-20). On the iOS 27.2 simulator, Tibetan falls back to Kailasa, whose x-height is positive (2026-12-20).
- A block where Core Text draws an outline glyph from a font with color glyphs, such as the first regional indicator of a flag that is still streaming in, or a digit with U+FE0F and no keycap mark. Core Graphics puts such a glyph on whole pixels of the drawing instead of keeping its line's fraction of a pixel, at a point within the pixel that differs from glyph to glyph. A lone regional indicator drew a pixel away from its bitmap's place in most lines (iOS 27.2 simulator, 2026-12-19).
- A block where Core Text orders the characters of a line differently from TextKit, because its glyphs would draw outside the link areas that TextKit gives. Core Text moved a link after digits and a right-to-left mark (iOS 27.2 simulator, 2026-12-16). For a block with right-to-left letters, the layout compares where both put the first and last character of each run on every line.
- A block with a directional embedding, override or isolate. In a quote, TextKit put the text of an isolate on the other side of the right-to-left text before it than Core Text did (iOS 27.2 simulator, 2026-12-16). An override can also reorder text that has no right-to-left letters.
- A block with a background, such as a code span's, and a default-ignorable character, such as a zero-width space or a right-to-left mark. TextKit counted the font of a right-to-left mark after a code span in the background's height in a heading, and left it out in a heading inside a quote (iOS 27.2 simulator, 2026-12-16).
- A block where TextKit ends a line with a hyphen that the text does not hold, as at a break after a soft hyphen. Its line is then wider than Core Text's line of the same characters, which is how the layout finds it.
- A block longer than 2,048 UTF-16 code units that lays out on the main thread, because the check and its runs lay out its lines again with Core Text, and on the main thread that happens when a strip first draws the unit. While strips draw text, the layout job does that work once for each unit that it lays out off the main thread, so a unit of any length from the job draws in strips.
- The text of every built-in code card, until step 4 draws cards in strips as [Code blocks](#code-blocks) describes.

The decision is made for each unit that the layout lays out on its own. A list has a unit for each item and a table for each row, so an item next to an item with a directional isolate can still draw with Metal. A paragraph, a heading and a quote are one unit each, so an isolate inside a quote keeps the whole quote in tiles.

A strip spans the view's width. If the ink that it draws crosses a side of the view, as the hook of a j at the start of a line does, that strip reaches 64 points past that side. The renderer finds the ink from the glyph bitmaps in the atlas.

A unit draws in strips only if what it draws stays within those 64 points, which is decided before any bitmap exists. The rendering surface that TextKit gives each line settles it when the surfaces stay within them. In the 318 KB reply, the surfaces of the drawn lines reached 47 points past the right side and 15 past the left (iOS 27.2 simulator, 2026-12-16). A surface reaches past the ink, the farther the larger the text. At the largest accessibility text size, the surfaces of the demo's replies reached 142 points past the right side while the glyph bounds stayed within the view (iOS 27.2 simulator, 2026-12-20). For a unit whose surfaces reach farther, the layout measures the ink. It places the bounds that the rasterizer first draws each glyph into at the glyph's position, adds the block's rectangles, and widens the result by 2 points on each side, out to whole points, for the pixels that antialiasing and placing bitmaps on whole pixels touch. With that measure, strips drew all 49 text units of those replies rather than 11. A unit whose ink reaches farther than 64 points keeps its tiles, as a heading in Zapfino at 80 points does with the swash of an f.

A whole view keeps its tiles when strips cannot draw it. That happens at a display scale that is not a whole number, because glyph bitmaps are keyed by whole scales. It also happens when a strip that reaches past both sides would be wider than 8,192 pixels, the widest texture that Metal creates in the simulator (iOS 27.2 simulator, 2026-12-17), which only a very wide view reaches. A view's height never keeps its tiles. Step 6 also needs strips to draw these views.

### Code blocks

Code cards draw with Metal, and the Core Graphics tile path for their text goes. They keep their tiles through step 3, which moves text onto the core's layout, and step 4 draws them in strips. A card scrolls sideways in its own scroll view, clips its text to its rounded corners and draws its border over the text. Each strip draws its part of the card in its one Metal pass, in this order.

1. The card's background.
2. The card's text, moved by the card's sideways offset and clipped to the rounded corners.
3. The card's border, over the text.

The card's scroll view stays only for its gestures, and its content offset goes to the renderer. Controls on the card, such as the copy button, stay UIKit views above the strips. At rest and while the reply scrolls vertically, the card needs no strips and no tiles of its own, and the geometry queries already apply its sideways offset.

The card's frame, which is as wide as the view, decides whether strips draw it and how wide they are. Its text can be wider, but the rounded clip cuts it, so the rule for ink past a side of the view does not apply to it. A strip looks up and encodes only the glyphs within the clip at the card's current offset, as the tiles today draw only the code columns near the visible part, so an unwrapped line costs what its visible part costs. The card's glyphs therefore depend on its offset, and the card's strips draw again when the offset changes, also when the card comes back to them. Until the layer draws everything that a card can hold, a card's text follows the rules in [Blocks that keep their tiles](#blocks-that-keep-their-tiles) like any other block.

A vertical scroll moves the strips with the content, and a strip draws again only when its units change. How a card follows its own sideways scroll stays open, and [Open decisions](#open-decisions) lists it. Dragging a card changes neither the layout nor the visible area, so a host also has to learn of the new offset and draw again, and how the document tells it belongs to the same decision.

- The card's strips draw again in every frame from the card's content offset. A strip reaches the screen only after the render queue finishes it, so the text would trail the finger by a frame or more.
- While the card scrolls sideways, it draws into a small Metal layer of its own from the same atlas, and it goes back to the strips when the scroll ends. That layer needs drawables for the length of the scroll. If the layer and the strips put a glyph on different pixels, the text visibly changes when the card switches.

The prototype measures both ways before step 4, because the decision blocks step 4 and not step 3.

- Frame times while a card scrolls sideways and while a reply full of cards scrolls.
- The frames in which a card's text falls behind a sideways scroll.
- How the text changes when a card switches layers.
- The memory that each way holds while a card scrolls sideways.

### Shaders

Xcode builds `.metal` sources only with the Metal Toolchain, which has been a separate download since Xcode 26 ([Apple](https://developer.apple.com/documentation/xcode/downloading-and-installing-additional-xcode-components), read 2026-12-15). An app that adds the package must not need it. The shaders are therefore Metal Shading Language source in a Swift string, and `make shaders` compiles that source for iOS devices and for the simulator and writes both libraries into a Swift file as Base64. When the first renderer is created, it loads the library for its platform off the main thread and builds the pipelines. It compiles the source only if the device does not load the library, which is always the case in Mac Catalyst. Until the pipelines are ready, a surface draws with the Core Graphics path. A host learns that text can draw when the renderer's asynchronous initializer returns, as [Drawing](#drawing) shows.

On the phone, compiling the source took 62 ms on the first launch after an install and 0.5 ms once Metal's shader cache held the shaders, and building the pipelines took 24 ms more on that first launch (iOS 27.0.1, 2026-12-17). The compiled library removes that first compile. In five pairs of the footprint run it saved no memory, as [Strips on the phone](TextEngineMeasurements.md#strips-on-the-phone) records.

Compiling the source at run time was the alternative, and it costs those 62 ms on the first launch after an install. A resource bundle was the other way to carry the libraries. The benchmark and demo apps build the library as a static library, which carries no resources, so a Swift file serves every build. A test fails if the source changed after `make shaders` last ran, so CI needs no Metal Toolchain to keep the libraries current.

Metal Shading Language is a dialect of C++, so [AGENTS.md](../AGENTS.md) names the shader source as an exception to its rule against C and C++. A test draws glyphs with the shaders and compares every pixel with the rasterizer's bitmaps. It passes on the simulators of the hosted CI runner as it does on a local Mac (2026-12-16).

### Drawing without Metal

The renderer also draws glyph runs and rectangles with Core Graphics through `CTFontDrawGlyphs`. The layer of each strip overrides `render(in:)` and draws the strip's runs and rectangles this way, clipped to the layer's bounds, so a snapshot that a host draws by rendering the layer tree into an image holds the text that Core Graphics draws, not the strip's pixels. Core Animation calls the override of each layer in the tree, in that layer's coordinates, even for a hidden layer, which therefore draws nothing. The override draws the strip that the layer shows, so until a new strip is ready the snapshot holds the earlier text or the blank area, as the screen does. A copy of the layer that Core Animation animates draws the same strip. A test renders a surface that strips draw and its tiles, and every pixel of the two differs by at most 2 levels. In the drawing prototype, a display list drawn this way matched TextKit except for anti-aliasing at glyph edges, as its [row](TextEngineMeasurements.md#drawing-prototype) records. At a scale of 2, the renderer's Core Graphics path draws every sample that draws from runs within two levels of TextKit in each pixel, as [Drawing from the layout](TextEngineMeasurements.md#drawing-from-the-layout) records.

## Selection, hit testing and accessibility

The surface keeps its `UITextInput` conformance and the system's selection interaction, so the reader gets the same handles, loupe and edit menu. Only the source of geometry changes. Positions, caret rectangles and selection rectangles come from the core's queries instead of TextKit. Word, sentence and paragraph boundaries for the selection gestures still come from the platform's tokenizer over the rendered text, apart from the words that [Math](#math) makes of formulas. In the drawing prototype, the system's selection over Metal-drawn text kept its handles, handle drag, edit menu and link taps, and the loupe showed the same pixels as over TextKit (2026-12-15).

VoiceOver reads a document through elements that the document owns and keeps. An element's identity follows the block and the paragraph it reads, so it survives appends and new layouts. The document updates an element's text and frame in place, and VoiceOver keeps its place while text streams in. The elements follow the rules of [Engineering.md](Engineering.md#accessibility).

- Headings are headers, links can be activated, and code reads as text.
- Each list item is an element of its own, which today's surface does not provide yet.
- A table is a data table whose cells are elements, which is also new.
- Images read their alternative text, and the app's own views keep their own elements in reading order.

Element frames and caret rectangles cover the ink of their lines, which the display list records, so tall fallback scripts such as Burmese stay inside their frames.

The selection tests run against both engines during the migration and compare carets as [Geometry queries](#geometry-queries) describes. On the phone, a check covers VoiceOver focus while text streams, navigation to text off the screen, and each accessibility setting that Engineering.md lists at every Dynamic Type size.

## Blocks that are not plain text

A code block lays out without wrapping, as paragraphs that each hold a stretch of its lines, so a long block that streams lays out only its last stretch. A table row stays one paragraph with tab stops between its cells, as it is today, so the migration does not change how a table looks. Laying out each cell as a paragraph, with column widths from the narrowest and widest layout of each cell, is new behavior with a risk of its own, because each streamed row could move every column. It gets a step of its own. Images keep rendering as text, as they do today, and so does math until the steps in [Math.md](Math.md#steps) change it, as [Math](#math) describes. Code cards and the app's own views for code blocks are attachments, whose size the platform supplies. The core leaves room for them, and the platform places its views there.

## Math

[Math.md](Math.md) designs TeX math, which a `math` module of the layout crate typesets, and it makes eleven numbered [requests to the text engine](Math.md#requests-to-the-text-engine). This design accepts each of them. Requests 5 and 6 change the display list format, and [DisplayList.md](DisplayList.md) specifies them before the format's first release. The engine's layout step, step 2 of the [migration](#migration), brings what the requests ask of layout, and its interaction step, step 5, brings what they ask of selection, geometry and views. Math.md's steps 3 and 4 build on them. A formula that typesets means one that the math module lays out, not one past a limit or a single `$` record whose wait ran out, both of which lay out as text.

1. Accepted. The theme names the math font, and the platform passes its instance at the size of display and text style with each paragraph's formulas. The core asks the platform for that font at each other size it computes, and for a text font at the size of a script, through a callback that comes with the formulas, as it asks the fallback provider for a fallback font. On iOS the callback answers with `CTFontCreateCopyWithAttributes`, so every size is an instance of the font the theme names, which by default is the system's STIX Two Math on iOS and the bundled file on Android. The font state keeps each font that the platform gives, so the core asks about each font and size only until it has one. The answer is a font instance like any other, and the platform keeps its handle, so the atlas rasterizes its glyphs at that size. Its tables are those of the font it was derived from, MATH included, and the shared font state reads them once for all sizes. `ssty` is a feature of each run that the math module shapes, which it sets by the style as the request lists.
2. Accepted. The theme gains the math font, which can be any font with a MATH table, and two text styles, `math` and `mathError`, each with its color role. A formula's glyphs take `math`, and a token that failed takes `mathError`, so a change of appearance or contrast recolors them without a new layout.
3. Accepted. The line breaker takes each formula piece as one item that never splits, with a width, a height above the baseline and a depth below it, which the math module computes. The break opportunities between pieces come from the math module, not from UAX #14. The breaker breaks before a formula rather than inside it, unless the whole formula would not fit on the next line either, as [Formulas in a paragraph](Math.md#formulas-in-a-paragraph) asks. A piece's height and depth count toward its line's height the way a font's ascent and descent do, so the line box grows to hold the tallest piece. A piece wider than the line takes a line of its own, which keeps the text width while the piece scrolls in the view of request 8.
4. Accepted. The engine still analyzes the paragraph's whole input, which ends before a waiting record as request 11 asks. An inline formula's U+2066, and its U+2069 once it closes, make the formula one left-to-right isolate, and the analysis places that isolate among the text around it. A display formula is a block of its own and holds neither. Before the analysis, the engine replaces each scalar in the content of a formula that typesets with a neutral one that takes as many bytes of UTF-8, and so as many UTF-16 code units, none of them a line or paragraph break or a bidi control. A line ending or a stray U+2069 in the TeX then cannot end the isolate, and every offset stays that of the rendered text. Inside the formula's content, the engine uses none of the analysis. The content takes the level inside the isolate and keeps its order, while the U+2066 and U+2069 keep the level of the text around them, so formulas side by side take their order from the text around them, as two words would. The content has no break opportunity from UAX #14 and no grapheme boundary for a query to find. Its text goes through neither the engine's shaping nor its fallback. The math module shapes the formula's glyphs and the text of `\text` itself, and for `\text` and a character that the math font lacks, it asks the provider by the same fallback rule as other text.
5. Accepted. [DisplayList.md](DisplayList.md#formula-pieces) specifies where the piece entries live in the format.
6. Accepted. [DisplayList.md](DisplayList.md#strokes) specifies where diagonal strokes live in the format.
7. Accepted. Every geometry query treats a formula as one unit through its piece entries. For a point over a formula, `closest_position` returns the nearer of its outer edges, a selection that touches any piece covers the whole formula, and a scrolled piece applies its view's offset and clip to hit tests and rectangles. The document gains `pasteboardString(in:)` and `rangeOfFormulas(for:)`, which [Geometry](#geometry) describes. For words, the surface's tokenizer treats each formula as one word whose edges are always word boundaries. It answers a query inside a formula with the formula's range, cuts a word that the platform's tokenizer finds across a formula's edge at that edge, and passes every other query to the platform's tokenizer, moving a boundary that it finds inside a formula to the formula's edge in the query's direction. A host's tokenizer follows the same rule, using the ranges that `rangeOfFormulas(for:)` gives.
8. Accepted. A display formula wider than the text width, and a piece wider than its line, sit in a view that scrolls sideways. `attachments` reports each such view with its frame and sideways offset, as it reports a code card, but the core sizes it from the box of the display formula or of the piece instead of taking a size from the platform. The platform mounts, reuses and removes the view as it does a code card's and clips it to the text width. Strips draw the formula's glyphs as they draw a code card's text, moved by the view's sideways offset and clipped to the view. The view itself takes only the sideways scroll. How the glyphs follow that scroll is the decision on code cards in [Open decisions](#open-decisions).
9. Accepted. When an open formula's content changes, or the formula closes, the first offset that differs is no later than the formula's start, whatever part changed, because a command such as `\over` can change the whole formula. Closing a display formula can leave its rendered text as it was, yet it centers the formula and can change the spacing of a trailing binary operator such as `+`, so the engine compares a formula's open flag along with its text. [Streaming](#streaming)'s rule then lays out again from the first line whose decision depends on that offset. An open formula therefore lays out whole on each append, which Math.md's length limit bounds, because a formula past a limit lays out as text and its appends follow the rule for text again, and [Engineering.md](Engineering.md#performance) names that exception.
10. Accepted. The shared font state caches the boxes of closed formulas beside its fallback answers, under the key that [Formula identity](Math.md#formula-identity) gives, so every reply and thread shares them. The cache holds a bounded number of bytes and drops the box that was used least recently first. It counts toward the process footprint in [TextEngineMeasurements.md](TextEngineMeasurements.md#budgets) and toward the memory that [Math.md](Math.md#budgets) allows math.
11. Accepted. A paragraph's input can end before its rendered text does, at the start of a single `$` record that still waits. The platform only marks the record as hidden, and the core, which builds the paragraph's rendered text, finds the record's start in it as a byte offset in its UTF-8. The paragraph lays out, answers geometry and gives accessibility elements only up to that offset. Setting or clearing the offset changes the input's version, as an append does, so layout, geometry and accessibility change in one commit, as [Threading](#threading) describes. To the host, the text past the offset does not exist yet. `endOfDocument` stops at the record's start, and `editedRange` and `changeInLength` describe the text up to it, so when the platform's cap clears the offset, the text it hid arrives as an insertion.

A unit that holds a formula, or a single `$` record that waits, draws in strips even when the list in [Blocks that keep their tiles](#blocks-that-keep-their-tiles) names it or TextKit would draw it past a strip's sides. Only the core can typeset a formula or leave a waiting record out, as request 11 asks, and a formula past a limit draws in strips too, so TextKit never draws a math record. Such a unit accepts the differences from TextKit that the list names, and its strips clip what the unit draws past their edges. Every inline formula holds an isolate, so without this rule each unit with one would keep its tiles. Task boxes and glyphs whose bitmaps would be larger than the rasterizer allows are the parts of such a unit that strips cannot leave to tiles, so strips draw both before [Math.md's step 4](Math.md#steps) turns formulas on. The display list holds the task boxes. Until step 6, a whole view that keeps its tiles draws its reply with TextKit, so math stays off for it, as [Turning math on and off](Math.md#turning-math-on-and-off) says. Once a view turns math off, it keeps it off for as long as it shows that reply. Step 6 deletes that fallback once strips draw every view, and from then on no view turns math off.

## Embedding in a host

An app that shows many documents in one scroll view, such as a chat transcript, may want to own that scroll view and draw the text of every visible document into one Metal layer, using cells only for rows that are not text. The `Markdown` view cannot serve that host. Each view owns its surface and its selection, so a selection cannot cross from one message into the next, and many visible messages mean many layers. The library therefore offers a lower-level API beside the view. The `Markdown` view and its surface are built on the same API, so it is not a second renderer.

The API has three parts, sketched here in Swift.

### Documents

A document holds one Markdown text and its layout.

```swift
@MainActor
public final class MarkdownDocument {
    public init(theme: MarkdownTheme, width: CGFloat, text: String = "")
    public var text: String { get set }
    public var theme: MarkdownTheme { get set }
    public var width: CGFloat { get set }
    public var isFinished: Bool { get }
    public func append(_ text: String)
    public func finish()
    public func layout(for visibleRect: CGRect? = nil) async
    public func layoutIfNeeded(for visibleRect: CGRect)
    public var height: CGFloat { get }
    public var isHeightEstimated: Bool { get }
    public var attachments: [MarkdownAttachment] { get }
    public var layoutChangeHandler: ((MarkdownLayoutChange) -> Void)?
    public func discardContentIfPossible()
}

public struct MarkdownLayoutChange: Sendable {
    public var oldHeight: CGFloat
    public var newHeight: CGFloat
    public var unchangedHeight: CGFloat
    public var editedRange: NSRange
    public var changeInLength: Int
}
```

`MarkdownTheme` is the value that the library builds today from what the `Markdown` view's modifiers set through the environment. It becomes public, so a host written in UIKit can style its documents. Setting `theme` at any time, such as when Dynamic Type changes, lays out again only if a font or a metric changed. `finish()` settles the input that the parser holds back, as the view's `isComplete` does, and the document takes no more appends after it, which `isFinished` reports. Setting `text` starts a new text, which stays open until `finish()`.

Layout runs off the main thread. `layout(for:)` lays out the paragraphs in the visible rectangle first and the rest after them, and without a rectangle it lays out from the top. `layoutIfNeeded(for:)` lays out on the main actor what the visible rectangle still needs, under the limits in [Threading](#threading), so a document's first frame shows text. Its name follows `UIView.layoutIfNeeded()`, and its argument follows TextKit's `ensureLayout(for:)`. Before its first layout, a document's height is an estimate from the length of its text and the theme's line height, as it is today, and `isHeightEstimated` says so.

A result commits on the main actor, and `layoutChangeHandler` reports it in the same run-loop turn as the commit, before the next frame can draw the new lines. A host that applies the new height inside the callback therefore never shows a document at a height other than its content's. `unchangedHeight` is the height of the top part whose lines did not move, so a host can keep the reader's place inside a document many screens tall. `editedRange` and `changeInLength` describe the change to the rendered text the way `NSTextStorage` does, in UTF-16 code units. `editedRange` is the range of the new text, so the text it replaced was `NSRange(location: editedRange.location, length: editedRange.length - changeInLength)` of the old text. Replacing {1, 3} with one character reports an `editedRange` of {1, 1} and a `changeInLength` of `-2`, so the replaced range was {1, 3} (macOS 27.0.1, 2026-12-15). A host moves a position in the old text against that replaced range. A position before it, or at its start, stays where it is. A position after it, or at its end, moves by `changeInLength`. A position inside it moves into `editedRange` at the same distance from the start, no further than its end. When the replaced range is empty, as for an insertion, its start and end are one offset, and the position's affinity decides. An upstream position stays before the inserted text, and a downstream one moves after it. After that, every position that falls inside a cluster of the new text moves back to the cluster's start, insertions included, and every position inside a formula moves back to the formula's start, apart from the end of a selection that is not empty, which moves on to the formula's end. Appending U+1F1F5 to U+1F1EF reports an `editedRange` of {2, 2} and a `changeInLength` of 2, and the two characters become one flag from 0 to 4 (macOS 27.0.1, 2026-12-16). An upstream position at 2 stays at 2, which is inside the flag, so it moves back to 0. A result computed for an older input never commits over a newer one.

The part of this type that sizes rows exists now as SPI. `@_spi(TextEngine) import RorkMarkdown` gives `MarkdownDocument` with its initializer, `text`, `theme`, `width`, `isFinished`, `append(_:)`, `finish()`, `layoutIfNeeded(for:)`, `height`, `isHeightEstimated` and `layoutChangeHandler`. It also gives `MarkdownTheme` with `init(environment:)`, and `Markdown(_:)`, which shows a document. Until the geometry arrives, `MarkdownLayoutChange` holds only `oldHeight` and `newHeight`. `layout(for:)`, `attachments` and `discardContentIfPossible()` arrive with the renderer. The type lives in `ios/RorkMarkdown/Embedding/MarkdownDocument.swift`, and the geometry queries below extend it there.

`discardContentIfPossible()` drops the display lists of a document far from the visible area and keeps its height, so the host's positions stay stable, as `NSDiscardableContent` drops content that it can build again. The host calls `layout(for:)` before the document scrolls back, as a collection view prefetches its cells. A frame that reaches the document before that job finishes calls `layoutIfNeeded(for:)`.

`attachments` gives the frame of each code card, each view in which a formula scrolls and each of the app's own views, in the document's coordinates, so the host can place them. The library makes the view for a code card, which takes the card's sideways scroll and holds its controls, while the surface's layer draws the card, as [Code blocks](#code-blocks) describes. An attachment also reports the card's sideways offset, which the geometry queries apply to the card's text.

### Keeping the reader's place

A `Markdown` view in a scroll view keeps the reader's place when its reply changes. Every Markdown view in one scroll view shares one record of that place. The record holds an offset and whether the reader follows the end. A scroll by the reader or the app sets the record from the offset at that moment and from whether that offset is the end, the largest offset where the scroll view rests. An offset past the end, which the app can set and a bounce passes through, is not the end. UIKit moves the offset itself while the content size changes, such as when a reply is shorter for a moment, and those moves change neither the record nor the anchors. A scroll that a view makes moves the place with it and leaves the rest of the record as it is. If the app scrolls by setting the bounds of the scroll view, UIKit reports no offset change (iOS 27.2 simulator, 2026-12-20). So if a change of a reply, a change of the content size or a scroll by a view finds an offset that the views have not seen, it first sets the record from the scroll view. A touch-down or a selection start is the reader taking hold, so the record takes the offset the reader sees, as with their own scrolls. Every view then moves its anchor to that offset.

A scroll view that no Markdown view has joined yet has no record. The first change of a reply in it sets the record from the scroll view as it is before the host gives the view its new height. A reply above the place that starts over or that a view replaces moves the place by its change in height, as any other change does. If the reply that holds the place starts over, no text is left at the place. The place then becomes the offset at the moment the change arrives, and the reader no longer follows the end. The views scroll from that offset by the distance that the changes moved the text at their anchors, and the next change sets the record from the scroll view again.

After a change, a view waits until the host gives it the reply's new height. If the reader follows the end, the view then scrolls to the end, unless the reader drags the scroll view, it decelerates, or a selection is held in one of its Markdown views. In those cases, and whenever the reader does not follow the end, the view moves the place by the distance that the text at the anchor moved and scrolls there. A change that arrives while the reader holds the scroll view in one of these ways ends following, until the reader scrolls to the end again.

The offset stops at the top and at the end of the content while the place keeps its value. A reply that is shorter for a moment therefore returns the reader to the same text once it grows again. While the end keeps the offset above the place, a view keeps its anchor on the text at the place. A change of the text above it then moves the place with that text. While the reader drags the scroll view or it decelerates, the offset stops at neither edge, and UIKit bounces it back. The part of the reply that a view lays out is the part that this scroll will show, so a change during a drag lays out only that part.

### Sizing rows

A host sizes each row from its document's `height`, so no cell measures itself while it enters. A collection view of cells that size themselves ran 7 to 14 self-sizing passes in a frame where a cell entered, and the longest main-thread turn of such a frame took 9.4 ms, as [Strips](#strips) describes.

In UIKit, keep one document for each message in the data that outlives the cells. Create it with the row's width and a theme that `MarkdownTheme(environment:)` builds from an `EnvironmentValues()` with the trait collection's Dynamic Type size and Bold Text setting. A `UICollectionViewFlowLayout` asks its delegate for each row's size, so return the document's height there, rounded up to whole pixels as the surface rounds its own height. Each cell places its view by frame with an autoresizing mask, so Auto Layout adds no pass.

```swift
func collectionView(
    _ collectionView: UICollectionView,
    layout collectionViewLayout: UICollectionViewLayout,
    sizeForItemAt indexPath: IndexPath
) -> CGSize {
    let scale = collectionView.traitCollection.displayScale
    let height = documents[indexPath.item].height
    return CGSize(width: rowWidth, height: (height * scale).rounded(.up) / scale)
}
```

Set each document's `layoutChangeHandler` to invalidate the row sizes. The handler runs on the main actor in the run-loop turn that changes the height, and UIKit lays out the collection view in the same UI update that draws the new text, so the row never shows a height other than its text's. A change that leaves the height rounded up to whole pixels as it was needs no invalidation.

```swift
document.layoutChangeHandler = { [weak collectionView] _ in
    let context = UICollectionViewFlowLayoutInvalidationContext()
    context.invalidateFlowLayoutDelegateMetrics = true
    collectionView?.collectionViewLayout.invalidateLayout(with: context)
}
```

While `isHeightEstimated` is true, the height can still change without a change of the text, the theme or the width. Every such change reaches the handler too, so a host needs no other check. To give a row text and an exact height in its first frame, call `layoutIfNeeded(for:)` with the part of the document that the row shows before it appears, for example in `collectionView(_:prefetchItemsAt:)`. The first call also lays out units from the top of the document for up to 4 ms. A unit is a whole block, except that a list lays out by item, a table by row, and code, math and HTML by runs of 32 lines, so a quote of several paragraphs is one unit. If the Markdown of a unit is longer than 2,048 UTF-16 code units, the call stops at that unit. The unit and the rest of its block keep estimated heights until the layout off the main thread reaches them. When the traits change, set each document's `theme` to the theme of the new traits, and when the rows change width, set `width`. Both report the new heights through the handler.

In SwiftUI, keep the documents in the model, not in the rows, and show each one with `Markdown(_:)`. Build the theme with `MarkdownTheme(environment:)` from `@Environment(\.self)`, read below the modifiers that style the rows, and set it on the documents when it changes. A lazy stack or a `List` takes the row's height from the view, which reports the document's height and follows its changes. A row that scrolls back in then has its height at once and lays nothing out again.

The benchmark sizes its rows this way. Its counts of rows shown at a height other than their text's are in [Testing.md](Testing.md#benchmarks), and its runs on the phone are in [Rows sized from documents](TextEngineMeasurements.md#rows-sized-from-documents).

### Drawing

A renderer draws rectangles of many documents into the host's Metal layer. Its call follows SpriteKit's `SKRenderer`, which also renders into a command buffer and a render pass that the app owns.

```swift
@MainActor
public final class MarkdownRenderer {
    public init(
        device: any MTLDevice,
        colorPixelFormat: MTLPixelFormat,
        depthAttachmentPixelFormat: MTLPixelFormat,
        stencilAttachmentPixelFormat: MTLPixelFormat,
        sampleCount: Int
    ) async throws
    public func render(
        _ items: [MarkdownRenderItem],
        withViewport viewport: CGRect,
        commandBuffer: any MTLCommandBuffer,
        renderCommandEncoder: any MTLRenderCommandEncoder,
        traitCollection: UITraitCollection
    )
}

public struct MarkdownRenderItem {
    public var document: MarkdownDocument
    public var rect: CGRect
    public var origin: CGPoint
    public var clipRect: CGRect
    public init(document: MarkdownDocument, rect: CGRect, origin: CGPoint, clipRect: CGRect)
}

extension MarkdownDocument {
    public func draw(_ rect: CGRect, in context: CGContext, traitCollection: UITraitCollection)
}
```

The initializer loads the shaders and builds the pipelines for the pixel formats and sample count, as `MTKView` and `MTLRenderPipelineDescriptor` name them, and it returns once text can draw. It throws if the device cannot build them. Before it draws, `render` sets the viewport, the cull and fill modes, and the depth and stencil state, and it binds its own pipeline, buffers and texture. A host that draws more in the same pass sets its own state again. The depth and stencil state that `render` sets passes every fragment and changes neither attachment. The renderer keeps the encoder's scissor rectangle and depth test bounds. The scissor clips the text, and depth bounds that a host sets can discard it. `render` takes the command buffer that the encoder belongs to, so it can pin atlas pages and vertex buffers until that buffer completes. Every rectangle and point is in points, and the renderer converts them to pixels with the trait collection's display scale. `viewport` is the rectangle that the host's layer covers, and the renderer maps it onto the drawable. Each item draws the rectangle `rect` of a document, in the document's coordinates, at `origin` in the viewport, which the renderer snaps to the pixel grid. `clipRect`, in the viewport's coordinates, is separate from `rect`, so a host can clip a document to a bubble. The renderer batches the glyphs of every item into one draw call for each stretch of glyphs that samples up to four atlas pages. It keeps each document's vertices until that document's layout changes, a code card or a formula's scroll view in it scrolls sideways, or a page they sample is evicted, as [Atlas](#atlas) describes. Colors resolve from the trait collection. `draw(_:in:traitCollection:)` draws with Core Graphics, for context menu and drag previews and for snapshots.

The host owns the layer, the drawable, the command buffer and when it presents. The surface shows strips instead, and whether a host keeps a layer of its own or shows strips as the surface does stays open, as [Open decisions](#open-decisions) lists. With a layer of its own, only where documents sit differs from the surface. Each visible document draws at its position in the scroll content, into one layer that sits in the scroll content and covers the viewport and its margin, so a host's drawables do not grow with the number of documents. Each render draws every document slice that intersects the layer, margin included, because a new drawable keeps none of the last one's pixels. A document that draws into a layer of its own while it moves is left out of the shared layer until it rejoins it, and both layers redraw in the transaction that moves it between them. The host passes that layer's bounds as `viewport`. It converts the point in the scroll content where `rect` starts into the layer's coordinates with `convert(_:from:)` to get `origin`, and converts `clipRect` the same way. A slice that starts 1,000 points into a document at the top of the content, drawn into a layer whose frame starts at 1,000 points, has an `origin` of 0. A clip that stays fixed to the visible area, such as one under a sticky header, belongs on a mask or a clipping view that stays fixed there. Core Animation moves the layer between redraws, so a `clipRect` drawn into it moves with the text. A document that Core Animation moves inside the content, such as an inserted row or a swipe, draws into a layer of its own inside its row while it moves, so the layer moves with the row as strips do, which [Staying in step with UIKit](#staying-in-step-with-uikit) describes.

### Geometry

Geometry answers in the document's own coordinates, with the names that `UITextInput` uses.

```swift
extension MarkdownDocument {
    public func closestPosition(to point: CGPoint) -> MarkdownTextPosition
    public func caretRect(for position: MarkdownTextPosition) -> CGRect
    public func selectionRects(
        for range: Range<MarkdownTextPosition>,
        in visibleRect: CGRect,
        containsStart: Bool = true,
        containsEnd: Bool = true
    ) -> [MarkdownSelectionRect]
    public func text(in range: Range<MarkdownTextPosition>) -> String
    public func pasteboardString(in range: Range<MarkdownTextPosition>) -> String
    public func rangeOfFormulas(for range: Range<MarkdownTextPosition>) -> Range<MarkdownTextPosition>
    public func link(at point: CGPoint) -> URL?
    public func accessibilityElements(in container: Any, origin: CGPoint) -> [Any]
    public var beginningOfDocument: MarkdownTextPosition { get }
    public var endOfDocument: MarkdownTextPosition { get }
}
```

A `MarkdownTextPosition` is a UTF-16 offset in the document's rendered text with an affinity. It falls inside a grapheme cluster only at the start of a line that starts inside one, as [Geometry queries](#geometry-queries) describes. `selectionRects(for:in:containsStart:containsEnd:)` returns the rectangles near the visible rectangle and those that hold the range's start and end, as [Geometry queries](#geometry-queries) describes, so a selection across a long transcript costs only what is on screen. `containsStart` and `containsEnd` say whether the range's ends are the selection's ends, with the names of `UITextSelectionRect`. `pasteboardString(in:)` returns the text that a copy of the range writes, as `UIPasteboard`'s `string` holds it, which gives each formula as its TeX source with its delimiters. `rangeOfFormulas(for:)` widens a range to cover every formula it touches, as Foundation's `rangeOfComposedCharacterSequences(for:)` widens one to whole clusters, and returns a range that touches no formula unchanged. An empty range inside a formula comes back empty at the formula's start. `link(at:)` returns the URL of the link under the point, as `UITextView` reports a link, and nil when there is none. `accessibilityElements(in:origin:)` returns the same element objects on every call for as long as what they read exists. A call with a new origin moves their frames in place, and a scroll inside the container needs no call, because the frames are in the container's coordinates.

A selection that spans documents belongs to the host. The host's `UITextInput` orders positions first by document and then by offset. For rectangles, it asks only the visible documents and the two documents that hold the selection's ends. A visible document between the ends gets its whole range with `containsStart` and `containsEnd` set to false, so it returns no ends of its own, and a document off the screen that holds no end is not asked at all. The host asks for the selected text only when a caller needs it, with `pasteboardString(in:)` for a copy and `text(in:)` for services that read the rendered text, such as Look Up. It passes the ranges that its own caret movement and selection produce through `rangeOfFormulas(for:)`, so neither stops inside a formula. A caret that steps into a formula moves on to the far edge of the range that `rangeOfFormulas(for:)` gives for the step. Word and sentence boundaries come from the platform's tokenizer over the host's text, as they do for the surface today, apart from the words that [Math](#math) makes of formulas.

### Alternatives

Three alternatives were rejected. One `Markdown` view in each cell keeps the host simple, but each view owns a layer and a selection. A selection then cannot cross messages, and a screen of short messages costs a layer and a render pass for each.

Publishing the display list and letting the host draw it would hand the host the atlas, the pixel rules and the decorations. Every host would repeat that work, and the pixel tests in this repository would no longer cover what the reader sees.

The library could also implement `UITextInput` over an ordered list of documents. But the host's selection crosses rows that are not Markdown, such as tool steps, so the host owns the order and the text anyway. The library gives it positions and geometry that keep its own `UITextInput` small.

The risk is that a host's frame calls into many documents. [TextEngineMeasurements.md](TextEngineMeasurements.md#budgets) budgets the renderer's work in a frame with ten visible documents.

## Public API conventions

Each public API follows the guidelines of its platform, which the [Public API](Engineering.md#public-api) rules name, so that it reads like the platform's own APIs.

The sketches in this document follow them. In Swift, a document's text, theme and width are properties, as a view's frame is, and the calls take their names and labels from `UIView`, `UITextInput`, `UITextSelectionRect`, `SKRenderer` and `MTKView`. Text positions and the edited range count UTF-16 code units, because they index the rendered text, which a caller never holds whole as a `String`, and the host's `UITextInput` works with them. In Rust, the geometry queries take `&self` and fill a vector that the caller owns, so a frame reuses its buffers, and the shaper is an object-safe trait that any thread can call.

## Dependencies, size and safety

The layout crate gives the core its first dependencies. parley_engine brings ICU4X's segmenter and properties and HarfRust, and read-fonts reads font tables, about 50 crates in all with their own dependencies. Their licenses are Apache 2.0, MIT, the Unicode License and Zlib, which fit the library's. None needs a C compiler. Each arrives in a pull request of its own with its size and build time, as [Engineering.md](Engineering.md#dependencies) requires.

The core's size budget is 800 KB today. The layout crate and its dependencies get a budget of their own, which [TextEngineMeasurements.md](TextEngineMeasurements.md#budgets) sets before anything is measured. If the prototype measures more, the design changes, not the budget. The FFI crate links the layout crate from step 2 of the migration, so every release from then on carries it, unused until the switch.

The layout crate forbids unsafe code, like every crate except the FFI crate. If Core Text shapes on iOS, its calls live in the FFI crate or in a platform crate that the safety rule then names, and each `unsafe` block states its invariant.

## Testing text quality

Three kinds of tests check the text.

Rust tests check the invariants of layout on any machine, with test fonts that the repository ships. Lines cover the text without gaps or overlaps, no range splits a grapheme cluster, and an incremental layout equals a fresh one after every append. Caret positions are equivalent as [Geometry queries](#geometry-queries) defines, and layout time grows linearly with the text. The fuzz target streams random replies through layout as well as through the parser.

Golden tests compare with TextKit on the CI simulator. For each sample in a corpus that covers the scripts and styles of [Engineering.md](Engineering.md#text-correctness), the test lays the text out with both engines. It compares the range of every line across a sweep of widths and every Dynamic Type size, then each glyph's advance with Core Text's, then the pixels within the tolerances that [TextEngineMeasurements.md](TextEngineMeasurements.md#pixel-matrix) sets. Captures use `drawHierarchy(in:afterScreenUpdates:)` or the Core Graphics path, never `render(in:)`, which is blank for a Metal layer. A failing test uploads its images with the result bundle.

Atlas tests delay the GPU's completion, draw from more than one queue, scroll cold through emoji and CJK, and run with an atlas far too small. One revisits an unchanged document after another document has reused its pages. They check the glyphs in the captured pixels, because a frame meter cannot see a wrong glyph.

A run on an iPhone at 120 Hz, with `CADisableMinimumFrameDurationOnPhone` set, gates each step that changes drawing. It records frame counts and presented times as well as the matrix. The simulator cannot stand in for it. It runs at 60 Hz, which hid the starvation with 2 drawables, it reports no presented times (2026-12-15), and its sync results differ from the phone's, as the [measurements](TextEngineMeasurements.md#staying-in-step-with-uikit) record.

Once TextKit leaves the library, the comparison with TextKit becomes a report that runs on each new iOS release and no longer gates. The engine's own goldens gate from then on, with test fonts, so a change in Apple's text cannot fail CI with nothing to fix on the library's side.

## Migration

The new renderer arrives in seven steps. Each step can be verified on its own and leaves the library releasable.

1. Dependencies. Each dependency arrives in a pull request of its own with the part of the layout crate that uses it, so this step is several pull requests. Each is verified by its build, its size and its license. Nothing links the crate yet.
2. Layout. The display lists, the geometry queries, streaming, and the iOS font provider and break iterator land with their Rust tests. Engineering.md names the exception for the work of an append to an open paragraph, with its bound. The golden tests compare line ranges, advances and carets with TextKit, but no pixels, because nothing draws yet. The FFI crate links the crate, and the renderer does not call it.
3. Drawing. The decisions that block this step close first. The Metal renderer, the Core Graphics path and the shaders land behind a runtime switch in SPI, `Markdown.drawsTextWithMetal` in the `TextEngine` SPI, which is off by default, together with the pixel goldens and the drawing baseline test. Code cards keep their tiles through this step. The Metal arm also keeps TextKit's layouts, because selection, hit testing and VoiceOver still read them. Until step 5, a unit draws from the core's layout only where its lines break where TextKit's do, so that TextKit's geometry stays over the drawn glyphs. Any other unit keeps its tiles until then.
4. Code cards. Once the decision on how a card follows a sideways scroll closes, strips draw code cards behind the same switch, as [Code blocks](#code-blocks) describes. Every card that strips can draw loses its tile.
5. Interaction. Selection, hit testing and accessibility move to the core's geometry behind the same switch, and the embedding API lands as SPI. The TextKit layouts of the units that strips draw leave in this step, because nothing reads them after it. The selection tests run against both engines.
6. Metal only. Metal becomes the only renderer once four conditions hold.
   - Strips draw every block and view that [Blocks that keep their tiles](#blocks-that-keep-their-tiles) lists.
   - The work in [#101](https://github.com/rorkai/rork-markdown/issues/101) is done.
   - The phone run passes the matrix and the budgets of [TextEngineMeasurements.md](TextEngineMeasurements.md).
   - Each accessibility setting works with it.

   The runtime switch, TextKit and the tiles leave in one release, so no release ships Metal as a default that an app can switch back from. AGENTS.md and Engineering.md stop naming TextKit 2. The comparison with TextKit becomes a report, and the engine's own goldens gate. The Core Text shaper stays as a runtime fallback if HarfRust shapes on iOS.
7. Tables. Each cell lays out as a paragraph, with a measurement of how often a streamed row moves the columns.

## Alternatives to a new engine

Keeping TextKit 2 and working around its limits further leaves the memory floor of its objects, the workarounds above and a second engine for Android.

Laying out with Core Text in Swift, with `CTTypesetter` and our own line placement, gives exact parity with less memory than TextKit. It still runs only on Apple platforms, so Android would need its own engine, and both would need their own selection geometry and tests. This design keeps the parity in reach a different way, by letting Core Text shape behind the core's trait.

Using each platform's engine, TextKit on iOS and the text layout of Android's framework, gives each platform native text but two sets of line breaks and geometry to keep equal.

Engines written in C++, such as Skia's SkParagraph, would break the repository's rule against C and C++ and bring a large binary.

Parley's whole stack, with its font collection and its layout object, comes closest. This design uses its lower layers and replaces the two parts that conflict with the goals, the font collection for parity and the layout object for memory and streaming, as the sections above explain. cosmic-text was rejected for the same font reason. Its fallback walks fixed lists of font family names, and on iOS it uses the list written for Linux, which names fonts iOS does not ship (read 2026-12-15). It accepts a custom fallback, but its fonts and caches sit in one object that only one thread uses at a time.
