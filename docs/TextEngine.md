# Text engine

This document designs the text engine that replaces TextKit 2 in the iOS renderer. It is a proposal, and nothing in the repository implements it yet. [AGENTS.md](../AGENTS.md) and [Engineering.md](Engineering.md) still settle TextKit 2, and the steps in [Migration](#migration) change those lines as they go.

It is written for a reader who knows how text engines shape, break and draw text but does not know this repository. Each section states a decision and the alternatives it rejects. [TextEngineMeasurements.md](TextEngineMeasurements.md) owns the measurements. It lists each risk with the measurement that shows it and the bar it must meet, the budgets set before anything is measured, and the numbers measured so far. [Open decisions](#open-decisions) lists what those numbers still have to settle.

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

Four terms have a meaning of their own in this design, because no platform names them. A paragraph is any unit of text that lays out on its own, such as a heading, a list item's paragraph or a stretch of lines of a long code block. A paragraph's input is the copy of its records that layout reads. A paragraph is open while it is the last one of a document that has not finished, because appends can still change it, the way CommonMark calls a block open while it can still take lines. A line group is a part of a paragraph's display list that holds up to 32 of its lines, as [Display list](#display-list) describes.

### Layout input

The core lays out from its own block model, not from patches, so the patch format does not change. The parser is not thread-safe, so a layout job never reads the parser's model. When a change commits, the thread that owns the parser copies the records of each changed paragraph into its input, an immutable value, as the renderer's layout units copy their records today. Jobs read only these inputs.

A paragraph's input carries the paragraph's identity, its records and the revision of its text. The identity is the block's id together with the paragraph's index within the block. It survives appends and an Update that changes the block's kind, so the core can tell that a heading is the paragraph it laid out a moment ago. An Update that restructures a block, such as a list that becomes loose, lays the block's paragraphs out fresh.

The platform gives the core three more things.

The theme is a table of text styles and paragraph styles that the platform resolves from the app's theme, Dynamic Type and the accessibility settings. A text style names a font instance, decorations and a color role. A paragraph style gives the line height, the spacing before and after, the indents, the alignment and the tab stops. The platform sends a new theme when a setting changes, and the core lays out again only if a font or a metric changed. Colors stay on the platform as roles. A change of appearance or contrast therefore recolors without a new layout, as [Engineering.md](Engineering.md#text-layout) requires. Colors that change often without changing layout, such as those of a code highlighter, are ranges of the rendered text that the renderer applies when it draws.

The font provider gives the core font tables, fallback choices and the break opportunities of the scripts that need a dictionary, as [Fonts](#fonts) and [Line breaking and bidi](#line-breaking-and-bidi) describe.

The width is the width in points that the text lays out in. The sizes of the attachments come with it.

### Display list

The layout of each paragraph is a display list.

A display list is a sequence of line groups. A line group holds at most 32 lines and 4,096 glyphs in flat, typed arrays, which Swift and Kotlin read where they lie, and a longer line continues into the next line group. A line group never changes once it is built, and it is reference counted. A new display list for the same paragraph shares every line group before the first line that changed, so publishing a layout copies only the line groups from that line on. An append to a long paragraph, or to a long line of code, therefore copies its last line group or two, not the paragraph.

| Array | One entry for each | Fields | Bytes |
| --- | --- | --- | --- |
| Lines | line | Top, height, baseline, ink top and ink bottom, left and right edges, UTF-16 range, first run and run count, base direction | 48 |
| Runs | glyph run | Font instance, text style, bidi level, flags, x, advance, first glyph, glyph count, UTF-16 range | 32 |
| Glyphs | glyph | Glyph id in 16 bits, UTF-16 offset of its cluster from the run's start in 16 bits, x from the run's origin | 8 |
| Vertical offsets | glyph of a run whose flags say it has them | y offset from the baseline | 4 |
| Rectangles | decoration | Kind, color role, frame | 20 |

Positions are 32-bit floats in points. A line's position is relative to the paragraph's origin and a glyph's to its run's origin. A run holds at most 65,535 UTF-16 code units, so a cluster's offset fits in 16 bits. Most runs have no vertical offsets and store none. The runs of a line are in visual order, so drawing walks the arrays without reordering anything.

Rectangles cover decorations, such as underlines, the backgrounds of inline code and the rules of quotes and tables. Backgrounds draw before the glyphs, and underlines, strikethrough and rules draw after them. TextKit breaks an underline around the descenders that cross it. The display list keeps one rectangle for each underline, and the renderer cuts it around the ink of the glyphs it crosses, which it knows from rasterizing them.

Two platforms read the display list, so its format is versioned and specified in a document of its own with a reference reader in Rust, the way the patch format is.

Three alternatives were rejected. One set of arrays for each paragraph would copy the paragraph's whole prefix on every publish, which makes a stream of one long paragraph quadratic. An append-only buffer with a published length copies nothing for a plain append, but an earlier line that changes, through bidi or a closing emphasis, needs a copy anyway, and readers would hold memory that the writer still writes. Handing out the layout object of the shaping library, such as Parley's `Layout`, would keep clusters, style tables and line items that no renderer reads, and it would tie both renderers to that library's API.

### Geometry queries

Selection, hit testing and accessibility ask the core instead of TextKit. An offset counts UTF-16 code units of the rendered text, the unit that `UITextInput` and Android's text APIs use. A position is an offset with an affinity.

```rust
fn closest_position(&self, point: Point) -> Position;
fn caret_rect(&self, position: Position) -> Rect;
fn selection_rects(&self, range: Range<Offset>, visible: Rect, out: &mut Vec<SelectionRect>);
fn line_rects(&self, range: Range<Offset>, visible: Rect, out: &mut Vec<Rect>);
```

Every grapheme cluster boundary is a caret stop, and no query returns an offset inside a cluster. One glyph can cover several clusters, as a ligature such as "fi" or the Arabic lam-alef does. Inside such a glyph, the caret stops come from the font's ligature caret table when it has one, and otherwise divide the glyph's advance evenly among its clusters. Grapheme boundaries are not stored. A query segments the text of the lines it touches, which the core keeps for each paragraph, so caret data adds nothing to the memory of a display list.

At a boundary between directions, one offset has two caret positions. The affinity picks one of them. Upstream affinity puts the caret at the visual edge of the text before the offset, and downstream affinity at the edge of the text after it. `closest_position` returns the position whose caret lies nearest the point. Several offsets can also share one caret position, such as the offsets around a zero-width space, and `closest_position` then returns the smallest of them. Movement stays logical, as it is today. The next position is the next cluster boundary in the text, whatever its direction, and no query moves the caret visually.

A selection rectangle carries its writing direction and whether it holds the range's start or end, which `UITextSelectionRect` reports. The rectangle queries take the visible rectangle and return only the rectangles near it, plus those that hold the range's start and end, so a selection of a whole long reply costs no more than the lines on screen and its handles still work.

Each query costs a walk over the lines it touches, never a layout. The tests check equivalent positions, not a one-to-one mapping, because one offset can have two carets and several offsets can share one. For every cluster boundary and affinity, `closest_position` at the center of the caret returns a position with the same caret rectangle. For the right-to-left and mixed samples, every caret is compared with the one that TextKit's `enumerateCaretOffsetsInLineFragment(at:using:)` reports.

### The renderer on iOS

A thin Swift layer draws display lists with Metal, as [Drawing on iOS](#drawing-on-ios) describes. It implements `UITextInput` and the VoiceOver elements on the geometry queries. It keeps today's surface view, which does its work near the visible area and places the code block cards and the app's custom views.

### Android

Android uses the same layout crate with a font provider of its own and a native drawing layer, which this document does not design. The core keeps that layer possible. It calls Apple APIs only through the font provider and an optional Core Text shaper, and the display list and the geometry contain no Apple types.

## Fonts

The platform chooses fonts, and the core shapes with them. The core never lists the system's fonts and never picks a fallback font by rules of its own.

### Font instances

A font instance is the platform's font handle together with everything that shaping depends on. On iOS the handle is a `CTFont`, and the instance carries its point size, the value of each variation axis, its OpenType feature settings and its matrix. The core never sees a font file. A theme font can be the monospaced system font, which has no file URL, or a font that the app registered from data, which has no file at all. Most fallback fonts are faces inside collections, such as PingFang, and Core Text reports no face index for them (checked on iOS 26.5 and 27.2 simulators, 2026-12-15).

The provider serves the instance's tables by tag, which Core Text gives through `CTFontCopyTable`. read-fonts builds a font from a callback that returns tables, so the core needs neither a file nor a face index, and the glyph ids it shapes are the glyph ids of the `CTFont` that rasterizes them. The shared font state keeps the tables for as long as the instance lives, and every thread and every reply shares them. Whether Core Text maps a table from the font file or copies it decides how much of a font stays resident, and the prototype measures it.

Apple's system font is variable, and Core Text sets its optical size axis from the point size on its own. The provider therefore reads the axis values that Core Text applies, including that optical size, and the shaper applies the font's tracking table at the instance's point size. In a check on iOS simulators, HarfRust matched Core Text's advances within 0.001 pt for the system font from 11 to 28 pt only once it had those values (2026-12-15).

The feature settings and the matrix are part of the instance because the renderer relies on them. List markers use the monospaced-digit feature, and the theme keeps the features and matrix of a host's own font. In the system font, "1111111111" measures 74.5 pt without the feature and 102.8 pt with it (2026-12-15).

### Fallback

Fallback works on grapheme clusters, not on characters. Before shaping, the core splits the text into clusters and gives each cluster its presentation, text or emoji, from the emoji properties and any variation selector it holds. A cluster goes to fallback when the base font cannot show the whole cluster in its presentation. That covers sequences whose first character the body font covers. With a 17-point system font, Core Text keeps 1 in the system font but picks Apple Color Emoji for the keycap 1️⃣, and it keeps © but picks Apple Color Emoji for ©️. It picks Zapf Dingbats for ❤︎ and Apple Color Emoji for ❤️ (2026-12-15).

The core asks the provider with the base font, the language, and the text from the cluster to the end of the clusters that the base font also lacks. The iOS provider answers with `CTFontCreateForStringWithLanguage`, which resolves a range of text with the cascade list that TextKit uses and reports how much of the range the font covers. SkParagraph uses the same API on Apple platforms.

The core caches each answer by the base font instance, the language, the presentation and the cluster's whole text. So ❤︎ and ❤️ never share an answer, and a sequence with a zero-width joiner or a skin tone modifier is cached as one unit. Anything else that Core Text's answer depends on, such as the cascade list of the base font, is part of the instance and therefore of the key. SkParagraph's cache key also adds an emoji flag and the locale.

After shaping, the core checks each run for the missing glyph. A cluster that shaped to it asks the provider again on its own. If no font can show it, the cluster keeps the missing glyph, as it does in TextKit. A variation selector, modifier or joiner that arrives in a later append changes its cluster, so the invalidation rule in [Streaming](#streaming) lays that cluster's line out again. The parity tests stream these sequences one character at a time.

Parley's font collection, Fontique, was the alternative. On Apple platforms it scans every installed font file when it starts. It chooses a fallback font once for each script by asking Core Text with a sample text of that script, and it rejects fonts with `hvgl` outlines, so Chinese text falls back to Heiti instead of PingFang (fontique 0.14.0, read 2026-12-15). A choice for each script can miss a symbol that Core Text finds for the exact text. [linebender/parley#678](https://github.com/linebender/parley/issues/678) reports U+276F missing, and Core Text resolved it in a check on 2026-12-15. A report that Fontique's choice can differ from one process to the next ([linebender/parley#1032](https://github.com/linebender/parley/issues/1032)) is unconfirmed, filed on 2026-12-15 with no reply yet. Engines that do not ask the platform show the same kind of gap. Flutter's CJK fallback on iOS draws one weight lighter than native text ([flutter/flutter#198286](https://github.com/flutter/flutter/issues/198286), read 2026-12-15). Each of these breaks parity with TextKit or adds startup time, and the platform already knows the answers.

## Shaping

Shaping sits behind a trait, so a platform can bring its own shaper and still share line breaking, bidi and the display list.

```rust
trait Shaper: Send + Sync {
    fn shape(&self, paragraph: &Paragraph, range: Range<usize>, glyphs: &mut GlyphBuffer);
}
```

A `Paragraph` holds a paragraph's text and its runs, each with one font instance, one script, one bidi level, one language and one set of features. `shape` shapes the text in `range` and uses the text around it as context, the way a line is shaped within its paragraph. `GlyphBuffer`, named after HarfRust's, holds glyph ids, advances, offsets and each glyph's cluster, with two flags for each glyph. One flag marks that a line break before the glyph would shape the text on either side differently. The other marks that the glyphs before it cannot be kept when the text after it changes, which HarfRust calls unsafe to concatenate.

HarfRust's `Font` and `ShapePlan` are `Send` and `Sync`, and its `ShaperFont` is neither (harfrust 0.16.2, read 2026-12-15). The shared font state therefore keeps a `Font` and the shape plans of each instance, and each call builds the `ShaperFont` it needs on its own stack.

Two shapers are candidates on iOS, and the prototype's numbers choose between them. Android uses HarfRust either way. parley_engine depends on HarfRust, so HarfRust stays in the binary whichever shaper iOS uses.

HarfRust, the Rust port of HarfBuzz, shapes in the core on every platform. One shaper means one behavior to test, it runs on any thread without crossing into the platform, and the Rust tests see the glyphs that the phone draws. The risk is parity with Apple's own fonts, which rely on AAT tables, the tracking table and Apple's handling of emoji sequences. In a check on iOS simulators, HarfRust matched Core Text within 0.001 pt for the system font and its bold, SF Mono, PingFang, Kailasa, Arabic, Hebrew, Thai and Korean. It differed for emoji, for Devanagari, and at 34 pt by one font unit for each glyph (2026-12-15). Flutter's engine shapes with HarfBuzz on iOS, and an open report says its letter spacing differs from native text, though the cause is not confirmed ([flutter/flutter#150824](https://github.com/flutter/flutter/issues/150824), read 2026-12-15).

Core Text shapes on iOS behind the same trait. It builds one `CTTypesetter` for each paragraph and shapes a range as a `CTLine` of that typesetter, the way TextKit shapes a line, so the context across runs and directions is the context TextKit uses. It costs an attributed string for each paragraph, a second shaper whose behavior differs on Android, and unsafe code that calls Apple APIs from Rust. When Core Text falls back inside a line, the line reports the fonts that it used, so the display list stays exact. GPUI, a Rust UI framework, also builds a Core Text line from attributed text and reads its runs (read 2026-12-15).

The prototype decides with advances first and pixels second. For every sample of the text-correctness corpus at every Dynamic Type size, it compares the advance and position of each glyph from each shaper with Core Text's. It then compares pixels with TextKit, counts the samples whose fallback font differs, and measures layout time and binary size. If HarfRust matches on every sample and size, it shapes on iOS, because one shaper then serves every platform. If it fails only some fonts, the trait allows a split by font, and Core Text shapes those. If it fails broadly, Core Text shapes on iOS. Either way the Core Text shaper stays in the iOS build as a fallback that a runtime switch can select, so a font that a new iOS ships and HarfRust mishandles needs no library release.

### Line ends

The core shapes a paragraph and breaks it on the shaped advances, and it never cuts shaped text at a line end without checking. At each candidate end, the breaker reads the break flag of the glyph after the break. If the break is unsafe, it shapes the end of the line and the start of the next line again, with the paragraph around them as context. If the reshaped line no longer fits, it backs up to the previous opportunity and checks again. Parley 0.14 breaks lines the same way, reshaping only the edges marked unsafe and checking whether the reshaped line still fits (parley 0.14.0, read 2026-12-15).

Core Text reports no flag for an unsafe break, so the Core Text shaper marks every break unsafe. The breaker then shapes every line again as a `CTLine` of the paragraph's typesetter, checks its width and backs up if it overflows. The prototype measures what that costs before the shaper is chosen.

## Line breaking and bidi

The core breaks lines itself. ICU4X's segmenter finds break opportunities by UAX #14, and the core resolves bidi levels by UAX #9, both through the analysis in Parley's lower layer, parley_engine. ICU4X's stable constructors follow UAX #14 of Unicode 15.1 (icu_segmenter 2.4.0, read 2026-12-15). The core's own character tables follow Unicode 18.0, so a character assigned after 15.1 breaks with the default class until ICU4X moves on.

Breaking is greedy at the paragraph's width. A word wider than the line breaks between grapheme clusters. Tab stops come from the paragraph style, as list markers and code blocks need, and hyphenation stays off, as it is in the renderer today.

The renderer sets TextKit's `.standard` line break strategy, which applies the strategies Apple uses for labels. One of them, Hangul word priority, keeps Korean words whole. In TextKit 2 it changed where a Korean sample broke at 233 of 281 widths, and it changed an English sample at none (2026-12-15). The core matches it by dropping every opportunity between two Hangul characters. ICU4X's keep-all option would also drop the opportunities between Chinese and Japanese characters, so the core filters the opportunities itself.

Thai, Lao, Khmer and Burmese put no spaces between words, so their break opportunities need a dictionary. The core takes them from the platform through the font provider. The iOS provider segments those runs with `CFStringTokenizer` and its line break unit, and Android uses ICU's line break iterator. ICU4X's dictionaries for the four scripts take 1,036,109 bytes in icu_segmenter_data 2.4.0, more than the core's whole budget of 800 KB, and their breaks would not equal the platform's (counted 2026-12-15). parley_engine's `complex-scripts` feature stays off, so its analysis leaves those runs without opportunities for the provider to fill.

That greedy breaking on these opportunities reproduces TextKit's lines is a hypothesis, not a fact. Apple does not document how TextKit chooses among opportunities or what else its strategy changes, and the same holds for whether the tokenizer's breaks equal TextKit's. The line test therefore compares the range of every line with TextKit's across a sweep of widths, and each difference is fixed or listed with its reason.

The core reorders each line on its own by rule L2, after rule L1 gives trailing whitespace the paragraph's level. A paragraph takes its direction from its first strong character, as [Engineering.md](Engineering.md#text-correctness) requires, and code stays left to right.

Parley's own layout and line breaker was the alternative. It lays out every line of a paragraph again on each change, which a long paragraph that streams in cannot afford, and its layout object stays alive after the display list is built. It also shapes a tab like any other character and has no tab stops ([linebender/parley#302](https://github.com/linebender/parley/issues/302), [linebender/parley#934](https://github.com/linebender/parley/pull/934), read 2026-12-15), and code blocks need tab stops. The core uses the layers below it, which are the analysis and HarfRust.

## Streaming

An append is not local. Appending a character can change the bidi levels of text many lines back without changing the paragraph's direction, because UAX #9 resolves neutral characters and bracket pairs from the text after them. With ICU, appending ג to `A אב` followed by 60 copies of `! ` raised every `!` from level 0 to level 1 while the paragraph stayed left to right (2026-12-15). A dictionary break in Thai can move when a later character arrives. A closing `**` restyles the text before it and removes the asterisks from the rendered text. A paragraph that becomes a heading arrives as an Update of the same block. No line is safe only because it came before the append.

When a paragraph's input changes, the core finds where to start again in three steps.

1. It builds the paragraph's rendered text and style runs and finds the first offset where either differs from the previous version.
2. It analyzes the whole paragraph again, which gives break opportunities, grapheme boundaries and bidi levels, and finds the first offset where any of them differs.
3. It lays out again from the first line whose decision depends on anything at or after the earlier of the two offsets, and keeps every line before it.

A line's decision depends on the text from its start to the first break opportunity that did not fit, so the core keeps that offset for each line and compares with it. Shaping starts again at the last glyph before the change that is safe to concatenate, so the glyphs before it are kept.

A paragraph that holds no right-to-left text skips bidi altogether, because every level is 0. The core checks only the appended text for characters of the classes R, AL and AN and for the formatting characters that start right-to-left text. Most streamed paragraphs take this path. A line of code does not wrap, so it needs no break opportunities. Without right-to-left text, its analysis reads only the appended text and the cluster before it.

An open paragraph keeps its analysis, its shaped runs and, for each line, the offset that its decision depends on. When a later paragraph starts or the document finishes, the paragraph closes and keeps only its display list and its rendered text. A change to a closed paragraph lays it out fresh.

The work of an append therefore splits in two. Shaping, breaking and the bytes that publishing copies grow with the append and with the lines it changes. Analysis grows with the paragraph, because it reads the whole paragraph on every append, so a paragraph that streams in many appends costs quadratic analysis over the stream. That is an exception to the rule in [Engineering.md](Engineering.md#performance) that the work of an update grows with the update. [TextEngineMeasurements.md](TextEngineMeasurements.md#budgets) bounds it with a time per append for a long paragraph. If the prototype misses that bound, analysis resumes from a point before the change instead, which this design leaves out until the numbers ask for it. A change that genuinely reaches back, such as a level change many lines up, lays out from that line, and its cost grows with the lines it changes.

A width change lays out every paragraph again. The platform asks for the paragraphs near the visible area first and for the rest afterwards, spread over the cores. Shaped runs are kept only while a paragraph is open, because they cost more memory than the display lists they produce. Android's text stack keeps a shared cache of 5,000 layout pieces, so that a new width costs little more than line breaking (read 2026-12-15). This design leaves such a cache out until the prototype shows that laying out again over all cores is too slow. Shaping stays a separate step from breaking, so the cache can come later without changing the display list.

A property test streams each document of the corpus in random chunks and compares the incremental layout with a fresh layout of the same text after every append, not only after the last one. Its corpus adds streams built to break locality, such as brackets and neutrals that change earlier levels, Thai text whose breaks move, and emphasis that closes. In Rust, the provider's breaks for the Southeast Asian scripts come from ICU4X with its dictionaries, which only the tests use.

## Threading

The core owns no threads. A layout call is a pure function of the paragraph's input, the theme, the width and the shared font state, and it runs on any thread. The platform schedules the calls. iOS can then give the paragraphs on screen a higher quality of service than the rest, and Android can use its own executors.

A document has one layout generation, which every change of any layout input raises, such as new text, a new theme or a new width. A job records the generation it started from, and its result commits only if the document still has that generation. Raising the generation also cancels the running jobs, which check between paragraphs. A result commits on the main actor as one value, so heights, display lists and geometry change together, and no frame or query sees the height of one layout with the lines of another. Today's renderer already checks a layout generation, and this extends it to every input. A test completes jobs in the reverse order of their start and checks that only the newest commits.

The main thread reads display lists, encodes drawing and answers geometry queries, and it does not shape text, with one exception that today's renderer makes too. Before a document first appears, the paragraphs in the visible area lay out on the main thread, so the first frame shows text, and a job lays out the rest. That work is bounded by one screen of text, as it is today. A paragraph that scrolls into view before its job reaches it lays out the same way. The measurements include the time to the first text.

The shared font state holds the font instances with their tables, HarfRust's fonts and shape plans, and the fallback cache. Layout mostly reads it and takes a lock only to add an instance or a fallback answer. Scratch buffers for analysis and shaping come from a pool, and each thread holds one set at a time.

Workers also rasterize. After a job lays out, it rasterizes with Core Text the glyphs of its display lists that the atlas lacks, and the main thread only copies the bitmaps into the atlas. A glyph evicted after that is rasterized on the main thread when a frame needs it, which the eviction rate bounds. In the drawing prototype, rasterizing on first draw put 138 glyphs and 6.0 ms on the main thread during the first open of the long reply (2026-12-15).

A thread pool inside the core, such as Rayon, was the alternative. It would hide priorities from the platform's scheduler, add binary size and serve no purpose on the web.

## Memory

A closed paragraph keeps its display list and its rendered text as UTF-8. An open paragraph also keeps its analysis and shaped runs until it closes. Scratch buffers return to the pool after each layout.

With the sizes in the [display list](#display-list)'s table, Latin text costs about 8 bytes for each UTF-16 code unit in glyphs, 1 to 3 bytes in lines and runs, and 1 byte in rendered text, about 11 bytes in all. The target is at most 16 bytes for each code unit, a third of TextKit's 49, counted over everything that laid-out replies keep, with open paragraphs at their peak.

Drawing has costs of its own that do not grow with the text. A `CAMetalLayer` at 120 Hz needs 3 drawables, and drawables for the visible area of an iPhone 17 Pro at 3x hold about 34 MB. The atlas holds at most its bound, which [Drawing on iOS](#drawing-on-ios) sets. A surface drops its layer as soon as it leaves the screen, so drawables stay near three times the viewport however many documents are open. In the drawing prototype, 72 layers came and went during a scroll through a conversation of 200 messages, and 1 was alive at the end (2026-12-15). Font tables, the shaping state of each font and the fallback cache add to this, and the prototype measures each.

The measurements keep two numbers apart. Retained layout counts what laid-out replies keep. Process footprint counts everything while the long reply scrolls, including drawables, the atlas and fonts. [TextEngineMeasurements.md](TextEngineMeasurements.md#budgets) sets a bar for each, and the two bars together are what step 5 of the migration means by no larger than TextKit.

Freeing a reply drops its display lists, which are a few arrays for each paragraph, so it costs far less than releasing TextKit's objects. The platform still drops them off the main thread, as it does today.

## Drawing on iOS

Metal draws the text from a glyph atlas, and Core Text rasterizes each glyph, so a glyph looks the way TextKit draws it. The cost of scrolling moves from rasterizing tiles with Core Graphics to encoding a few thousand quads.

Drawing display lists into tiles with Core Graphics, as the renderer does today, was the alternative. It keeps rasterization exact, but it keeps the main-thread cost of drawing tiles during fast scrolling.

### Frames

A surface draws through one `CAMetalLayer`, and it draws only when its visible part or its content changed. It marks the layer as needing display and encodes in the layer's `display()`, so it draws at most once for each Core Animation transaction, and an idle surface draws nothing. Two presents in one transaction drop the first. In the drawing prototype, text stayed up to 50 pt behind until draws were combined this way (2026-12-15).

The layer has 3 drawables. With 2 on a 120 Hz iPhone 17 Pro, waiting for the next drawable blocked the main thread for a median of 14.9 ms, and scrolling ran at half rate. With 3, no frame of the long reply took longer than 8.3 ms (2026-12-15). The layer's height rounds up to the viewport's height or to fixed steps, so its drawable size does not change every frame at the ends of a reply. A new size likely reallocates the drawables, which the benchmark counts.

Outline glyphs are placed with their origins on whole device pixels, and color glyphs at quarter-pixel x positions, which is how TextKit's Core Graphics drawing places them on iOS. Gray bitmaps hold outline glyphs and color bitmaps hold emoji. A document's origin in the layer snaps to the pixel grid as well, so its glyphs do not shift between frames while it scrolls.

How far a glyph composited by the GPU can differ from one that Core Graphics draws in place is measured on its own. The drawing prototype drew the same Core Text runs with Core Graphics and with Metal and compared the pixels. [TextEngineMeasurements.md](TextEngineMeasurements.md#drawing-baseline) records the result, which is the baseline for every other pixel comparison.

### Atlas

Every surface and every renderer on a device shares one atlas for each screen scale, so no glyph is rasterized twice. The atlas has pages, and it evicts the pages used least recently, only at the start of a frame. A frame pins every page that it samples until the GPU completes the frame's command buffer, which the renderer learns from a completion handler. New glyphs go only into regions that no frame in flight reads, so writing them needs no other synchronization with the GPU. Vertex buffers rotate the same way and are reused only after their frame completes.

A frame that needs more than the bound grows the atlas past it, and a later frame start evicts back down once the frames that used the extra pages complete. Eviction is by page, never by resetting the atlas. In the drawing prototype, an atlas that reset when full reset 217 times in a 15-second scroll through the conversation and raised the main thread's median render from 0.15 to 2.6 ms (2026-12-15). The bound starts at 4 MB of gray pages and 8 MB of color pages. It rises to stay above the largest working set of a single frame at the largest text size, with CJK and emoji on screen, which the benchmark measures.

### Staying in step with UIKit

Text drawn by Metal has to move with the UIKit views beside it, such as code cards, images and a host's own rows. Core Animation does not guarantee that a `CAMetalLayer`'s content reaches the screen in the same frame as other layers unless the layer presents with the transaction ([presentsWithTransaction](https://developer.apple.com/documentation/quartzcore/cametallayer/presentswithtransaction), read 2026-12-15). Animations that the render server runs, such as a row that slides in, the keyboard or a rotation, move content without the app drawing each frame. On the phone, every Metal frame reached the screen 2 refreshes after the display link's target, with and without presenting with the transaction (2026-12-15). Whether the UIKit content around it took the same 2 refreshes is unknown, because the screen recording that would compare them failed.

Two mechanisms are candidates, and [Open decisions](#open-decisions) lists the choice. The first pins a layer to the visible area and presents with the transaction. In `display()`, the renderer commits its command buffer, waits until it is scheduled and presents, so the text commits with the views. The wait costs the main thread time, which the prototype measures. During an animation that the render server runs, the moving document draws from a display link, or it gets a layer of its own until the animation ends.

The second puts a layer with a margin around the visible area into the scroll content, where it moves with the content as today's tiles do. It redraws when the visible area nears the edge of its margin. Between redraws, Core Animation moves it together with its sibling views, which also covers animations that the app does not see. Its drawables are larger by the margin, and a fast fling redraws it more often.

The measurement is a screen capture on the phone that compares the text with a UIKit sibling during a fling, a deceleration, an animated row insert and a keyboard change, and the bar is 0 frames apart. The frame meter cannot show this failure. It measures gaps between display link callbacks and busy time on the main thread, not when a layer's content reached the screen.

### Code blocks

The text of a code card does not draw into the surface's layer. A card scrolls sideways in its own scroll view, clips its text to its rounded corners and draws its border over the text. One layer for the whole surface can neither sit between a card's background and its border nor scroll sideways with it. The card therefore draws its own text, either into a small Metal layer of its own from the shared atlas, or with the Core Graphics path into tiles inside its scroll view, as it does today. [Open decisions](#open-decisions) lists the choice, which frame times and memory settle.

### Shaders

The package has no Metal code today. Xcode builds `.metal` sources only with the Metal Toolchain, which has been a separate download since Xcode 26 ([Apple](https://developer.apple.com/documentation/xcode/downloading-and-installing-additional-xcode-components), read 2026-12-15). An app that adds the package must not need it. The renderer therefore compiles its shaders from source at run time, off the main thread, when the first renderer is created. Until the pipelines are ready, a surface draws with the Core Graphics path. The prototype measures the compile on a cold launch.

A precompiled Metal library was the alternative. It costs nothing at launch, but the repository would carry a binary that CI must rebuild and compare, and CI would need the toolchain.

Metal Shading Language is a dialect of C++, which [AGENTS.md](../AGENTS.md) does not allow. The step that adds the shaders also adds a named exception for the shader source of the iOS renderer. Before that step, a check confirms that the hosted CI runner's simulator has a Metal device that draws the same pixels as a local Mac.

### Drawing without Metal

The renderer also draws a display list with Core Graphics through `CTFontDrawGlyphs`. Previews for context menus and drag, snapshots and the surface's `render(in:)` use it, because `render(in:)` returns a blank image for a `CAMetalLayer` (2026-12-15). In the drawing prototype, a display list drawn this way matched TextKit except for 965 pixels of anti-aliasing at glyph edges (2026-12-15).

## Selection, hit testing and accessibility

The surface keeps its `UITextInput` conformance and the system's selection interaction, so the reader gets the same handles, loupe and edit menu. Only the source of geometry changes. Positions, caret rectangles and selection rectangles come from the core's queries instead of TextKit. Word, sentence and paragraph boundaries for the selection gestures still come from the platform's tokenizer over the rendered text. In the drawing prototype, the system's selection over Metal-drawn text kept its handles, handle drag, edit menu and link taps, and the loupe showed the same pixels as over TextKit (2026-12-15).

VoiceOver reads a document through elements that the document owns and keeps. An element's identity follows the block and the paragraph it reads, so it survives appends and new layouts. The document updates an element's text and frame in place, and VoiceOver keeps its place while text streams in. The elements follow the rules of [Engineering.md](Engineering.md#accessibility).

- Headings are headers, links can be activated, and code reads as text.
- Each list item is an element of its own, which today's surface does not provide yet.
- A table is a data table whose cells are elements, which is also new.
- Images read their alternative text, and the app's own views keep their own elements in reading order.

Element frames and caret rectangles cover the ink of their lines, which the display list records, so tall fallback scripts such as Burmese stay inside their frames.

The selection tests run against both engines during the migration and compare carets as [Geometry queries](#geometry-queries) describes. On the phone, a check covers VoiceOver focus while text streams, navigation to text off the screen, and each accessibility setting that Engineering.md lists at every Dynamic Type size.

## Blocks that are not plain text

A code block lays out without wrapping, as paragraphs that each hold a stretch of its lines, so a long block that streams lays out only its last stretch. A table row stays one paragraph with tab stops between its cells, as it is today, so the migration does not change how a table looks. Laying out each cell as a paragraph, with column widths from the narrowest and widest layout of each cell, is new behavior with a risk of its own, because each streamed row could move every column. It gets a step of its own. Images and math keep rendering as text, as they do today. Code cards and the app's own views for code blocks are attachments, as TextKit calls them, whose size the platform supplies. The core leaves room for them, and the platform places its views there.

## Embedding in a host

An app that shows many documents in one scroll view, such as a chat transcript, may want to own that scroll view and draw the text of every visible document into one Metal layer, using cells only for rows that are not text. The `Markdown` view cannot serve that host. Each view owns its surface and its selection, so a selection cannot cross from one message into the next, and many visible messages mean many layers. The library therefore offers a lower-level API beside the view. The `Markdown` view and its surface are built on the same API, so it is not a second renderer.

The API has three parts, sketched here in Swift.

### Documents

A document holds one Markdown text and its layout.

```swift
public final class MarkdownDocument: Sendable {
    public init(theme: MarkdownTheme, width: CGFloat)
    public func append(_ text: String)
    public func replace(with text: String)
    public func finish()
    public func setTheme(_ theme: MarkdownTheme)
    public func setWidth(_ width: CGFloat)
    public func layout(visible: Range<CGFloat>?) async
    @MainActor public func layoutIfNeeded(visible: Range<CGFloat>)
    @MainActor public var height: CGFloat { get }
    @MainActor public var isHeightEstimated: Bool { get }
    @MainActor public var attachments: [MarkdownAttachment] { get }
    @MainActor public var onLayoutChange: ((MarkdownLayoutChange) -> Void)?
    @MainActor public func discardContentIfPossible()
}

public struct MarkdownLayoutChange: Sendable {
    public var oldHeight: CGFloat
    public var newHeight: CGFloat
    public var unchangedHeight: CGFloat
    public var editedRange: NSRange
    public var changeInLength: Int
}
```

`MarkdownTheme` is the value that the library builds today from what the `Markdown` view's modifiers set through the environment. It becomes public, so a host written in UIKit can style its documents. `setTheme(_:)` changes it at any time, such as when Dynamic Type changes, and lays out again only if a font or a metric changed. `finish()` settles the input that the parser holds back, as the view's `isComplete` does, and the document takes no more appends after it. `replace(with:)` starts a new text, which stays open until `finish()`.

Layout runs off the main thread. `layout(visible:)` lays out the paragraphs in the visible range first and the rest after them. `layoutIfNeeded(visible:)` lays out on the main actor whatever the visible range still needs, which costs at most one screen of text, so a document's first frame shows text. Before its first layout, a document's height is an estimate from the length of its text and the theme's line height, as it is today, and `isHeightEstimated` says so.

A result commits on the main actor, and `onLayoutChange` reports it in the same run-loop turn as the commit, before the next frame can draw the new lines. A host that applies the new height inside the callback therefore never shows a document at a height other than its content's. `unchangedHeight` is the height of the top part whose lines did not move, so a host can keep the reader's place inside a document many screens tall. `editedRange` and `changeInLength` describe the change to the rendered text the way `NSTextStorage` does, in UTF-16 code units. A position before the edited range stays valid, a position after it moves by the change in length, and a position inside it moves to the nearest cluster boundary. A result computed for an older generation never commits over a newer one.

`discardContentIfPossible()` drops the display lists of a document far from the visible area and keeps its height, so the host's positions stay stable, as `NSDiscardableContent` drops content that it can build again. The host calls `layout(visible:)` before the document scrolls back, as a collection view prefetches its cells. A frame that reaches the document before that job finishes calls `layoutIfNeeded(visible:)`.

`attachments` gives the frame of each code card and each of the app's own views, in the document's coordinates, so the host can place them. The library makes the view for a code card, which scrolls sideways and draws its own text, as [Code blocks](#code-blocks) describes. An attachment also reports the card's sideways offset, which the geometry queries apply to the card's text.

### Drawing

A renderer draws rectangles of many documents into the host's Metal layer. Its call follows SpriteKit's `SKRenderer`, which also renders into a command buffer and a render pass that the app owns.

```swift
@MainActor
public final class MarkdownRenderer {
    public init(device: any MTLDevice)
    public func render(
        _ items: [MarkdownRenderItem],
        withViewport viewport: CGRect,
        commandBuffer: any MTLCommandBuffer,
        renderCommandEncoder: any MTLRenderCommandEncoder,
        renderPassDescriptor: MTLRenderPassDescriptor,
        traits: UITraitCollection
    )
}

public struct MarkdownRenderItem {
    public var document: MarkdownDocument
    public var rect: CGRect
    public var origin: CGPoint
    public var clipRect: CGRect
}

extension MarkdownDocument {
    @MainActor public func draw(_ rect: CGRect, in context: CGContext, traits: UITraitCollection)
}
```

The renderer reads the pixel format and sample count from the render pass descriptor and builds its pipelines for them. It takes the command buffer that the encoder belongs to, so it can pin atlas pages and vertex buffers until that buffer completes. Each item draws the rectangle `rect` of a document, in the document's coordinates, at `origin` in the viewport, which the renderer snaps to the pixel grid. `clipRect`, in the viewport's coordinates, is separate from `rect`, so a host can clip a document to a bubble or under a sticky header. The renderer batches the glyphs of every item into one draw call for each atlas page, and it keeps each document's vertices until that document's layout changes, so a streamed reply rebuilds only its own. Colors resolve from the traits. `draw(_:in:traits:)` draws with Core Graphics, for previews and snapshots.

The host owns the layer, the drawable, the command buffer and when it presents. It follows the rules that the surface follows in [Drawing on iOS](#drawing-on-ios). Together with them, the API gives a shared layer what it needs.

- Each visible document draws at its position minus the scroll view's content offset, into a layer of a fixed size near the viewport, which costs about 34 MB at 3x on an iPhone 17 Pro whatever the number of documents.
- One atlas serves every document and evicts the pages used least recently between renders.
- Each document has its own clip and its own cache, so a streamed reply redraws only itself.
- A document can draw with Core Graphics for context menu and drag previews.
- The layer has 3 drawables and draws in `display()` once for each transaction.
- A document that Core Animation moves, such as an inserted row, the keyboard inset or a swipe, draws from a display link or from a layer of its own while it moves.

### Geometry

Geometry answers in the document's own coordinates, with the names that `UITextInput` uses.

```swift
extension MarkdownDocument {
    @MainActor public func closestPosition(to point: CGPoint) -> MarkdownTextPosition
    @MainActor public func caretRect(for position: MarkdownTextPosition) -> CGRect
    @MainActor public func selectionRects(
        for range: Range<MarkdownTextPosition>,
        in visibleRect: CGRect
    ) -> [MarkdownSelectionRect]
    @MainActor public func text(in range: Range<MarkdownTextPosition>) -> String
    @MainActor public func link(at point: CGPoint) -> String?
    @MainActor public func accessibilityElements(in container: Any, origin: CGPoint) -> [Any]
    @MainActor public var beginningOfDocument: MarkdownTextPosition { get }
    @MainActor public var endOfDocument: MarkdownTextPosition { get }
}
```

A `MarkdownTextPosition` is a UTF-16 offset in the document's rendered text with an affinity, and it never falls inside a grapheme cluster. `selectionRects(for:in:)` returns the rectangles near the visible rectangle and those that hold the range's start and end, as [Geometry queries](#geometry-queries) describes, so a selection across a long transcript costs only what is on screen. `accessibilityElements(in:origin:)` returns the same element objects on every call for as long as what they read exists. A call with a new origin moves their frames in place, and a scroll inside the container needs no call, because the frames are in the container's coordinates.

A selection that spans documents belongs to the host. The host's `UITextInput` orders positions first by document and then by offset. It asks each document for the rectangles and the text of its part, from the selection's start to the document's end, from start to end, or from the start to the selection's end. Word and sentence boundaries come from the platform's tokenizer over the host's text, as they do for the surface today.

### Alternatives

Three alternatives were rejected. One `Markdown` view in each cell keeps the host simple, but each view owns a layer and a selection. A selection then cannot cross messages, and a screen of short messages costs a layer and a render pass for each.

Publishing the display list and letting the host draw it would hand the host the atlas, the pixel rules and the decorations. Every host would repeat that work, and the pixel tests in this repository would no longer cover what the reader sees.

The library could also implement `UITextInput` over an ordered list of documents. But the host's selection crosses rows that are not Markdown, such as tool steps, so the host owns the order and the text anyway. The library gives it positions and geometry that keep its own `UITextInput` small.

The risk is that a host's frame calls into many documents. [TextEngineMeasurements.md](TextEngineMeasurements.md#budgets) budgets the renderer's work in a frame with ten visible documents.

## Dependencies, size and safety

The layout crate gives the core its first dependencies. parley_engine brings ICU4X's segmenter and properties and HarfRust, and read-fonts reads font tables, about 50 crates in all with their own dependencies. Their licenses are Apache 2.0, MIT, the Unicode License and Zlib, which fit the library's. None needs a C compiler. Each arrives in a pull request of its own with its size and build time, as [Engineering.md](Engineering.md#dependencies) requires.

The core's size budget is 800 KB today. The layout crate and its dependencies get a budget of their own, which [TextEngineMeasurements.md](TextEngineMeasurements.md#budgets) sets before anything is measured. If the prototype measures more, the design changes, not the budget. The FFI crate links the layout crate from step 2 of the migration, so every release from then on carries it, unused until the switch.

The layout crate forbids unsafe code, like every crate except the FFI crate. If Core Text shapes on iOS, its calls live in the FFI crate or in a platform crate that the safety rule then names, and each `unsafe` block states its invariant.

## Testing text quality

Three kinds of tests check the text.

Rust tests check the invariants of layout on any machine, with test fonts that the repository ships. Lines cover the text without gaps or overlaps, no range splits a grapheme cluster, and an incremental layout equals a fresh one after every append. Caret positions are equivalent as [Geometry queries](#geometry-queries) defines, and layout time grows linearly with the text. The fuzz target streams random replies through layout as well as through the parser.

Golden tests compare with TextKit on the CI simulator. For each sample in a corpus that covers the scripts and styles of [Engineering.md](Engineering.md#text-correctness), the test lays the text out with both engines. It compares the range of every line across a sweep of widths and every Dynamic Type size, then each glyph's advance with Core Text's, then the pixels within the tolerances that [TextEngineMeasurements.md](TextEngineMeasurements.md#pixel-matrix) sets. Captures use `drawHierarchy(in:afterScreenUpdates:)` or the Core Graphics path, never `render(in:)`, which is blank for a Metal layer. A failing test uploads its images with the result bundle.

Atlas tests delay the GPU's completion, draw from more than one queue, scroll cold through emoji and CJK, and run with an atlas far too small. They check the glyphs in the captured pixels, because a frame meter cannot see a wrong glyph.

A run on an iPhone at 120 Hz, with `CADisableMinimumFrameDurationOnPhone` set, gates each step that changes drawing. It records frame counts and presented times as well as the matrix. The simulator cannot stand in for it. It runs at 60 Hz, which hid the starvation with 2 drawables, it reports no presented times, and screen recording there captured no frames (2026-12-15).

Once TextKit leaves the library, the comparison with TextKit becomes a report that runs on each new iOS release and no longer gates. The engine's own goldens gate from then on, with test fonts, so a change in Apple's text cannot fail CI with nothing to fix on the library's side.

## Migration

The new renderer arrives in seven steps. Each step can be verified on its own and leaves the library releasable.

1. Dependencies. Each dependency arrives in a pull request of its own with the part of the layout crate that uses it, so this step is several pull requests. Each is verified by its build, its size and its license. Nothing links the crate yet.
2. Layout. The display lists, the geometry queries, streaming and the iOS font provider land with their Rust tests. The golden tests compare line ranges, advances and carets with TextKit, but no pixels, because nothing draws yet. The FFI crate links the crate, and the renderer does not call it.
3. Drawing. The Metal renderer, the Core Graphics path and the shaders land behind a runtime switch in SPI, which is off by default, together with the pixel goldens and the drawing baseline test. AGENTS.md gains the exception for the shader source.
4. Interaction. Selection, hit testing and accessibility move to the core's geometry behind the same switch, and the embedding API lands as SPI. The selection tests run against both engines.
5. Default. The new renderer becomes the default when the phone run passes the matrix and the budgets of [TextEngineMeasurements.md](TextEngineMeasurements.md) and each accessibility setting works with it. AGENTS.md and Engineering.md stop naming TextKit 2. One release ships with the new renderer as the default and TextKit behind the runtime switch, so an app can switch back without waiting for a library release.
6. TextKit leaves. The comparison with TextKit becomes a report, and the engine's own goldens gate. The Core Text shaper stays as a runtime fallback if HarfRust shapes on iOS.
7. Tables. Each cell lays out as a paragraph, with a measurement of how often a streamed row moves the columns.

## Alternatives to a new engine

Keeping TextKit 2 and working around its limits further leaves the memory floor of its objects, the workarounds above and a second engine for Android.

Laying out with Core Text in Swift, with `CTTypesetter` and our own line placement, gives exact parity with less memory than TextKit. It still runs only on Apple platforms, so Android would need its own engine, and both would need their own selection geometry and tests. This design keeps the parity in reach a different way, by letting Core Text shape behind the core's trait.

Using each platform's engine, TextKit on iOS and the text layout of Android's framework, gives each platform native text but two sets of line breaks and geometry to keep equal.

Engines written in C++, such as Skia's SkParagraph, would break the repository's rule against C and C++ and bring a large binary.

Parley's whole stack, with its font collection and its layout object, comes closest. This design uses its lower layers and replaces the two parts that conflict with the goals, the font collection for parity and the layout object for memory and streaming, as the sections above explain. cosmic-text was rejected for the same font reason. Its fallback walks fixed lists of font family names, and on iOS it uses the list written for Linux, which names fonts iOS does not ship (read 2026-12-15). It accepts a custom fallback, but its fonts and caches sit in one object that only one thread uses at a time.

## Open decisions

| Decision | What settles it |
| --- | --- |
| Shaper on iOS, HarfRust or Core Text, or a split by font | Advances for every sample and size, pixel matrix, fallback differences, layout time and binary size for each |
| How the text stays in step with UIKit, by presenting with the transaction or with a layer that has a margin | Screen capture against a UIKit sibling, and the main-thread cost of each |
| Where a code card draws its text, in a Metal layer of its own or with Core Graphics in tiles | Frame times while a card scrolls sideways and while a reply full of cards scrolls, and the memory of each |
| Whether a new width needs a cache of shaped words | Layout time of the 318 KB reply on all cores |
